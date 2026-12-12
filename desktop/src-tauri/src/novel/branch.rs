//! 分支在同一项目根的隐藏目录中准备。校验完毕后独占改名，失败不留下可打开的半本书。
//! 未确认归属的暂存保留供检查，禁止按名称递归删除。
use super::{
    atomic_write_json, build_overview, manuscript, rebuild_manuscripts, utc_now_iso,
    ProjectOverview,
};
use crate::{
    file_job::{checkpoint, commit, Meter},
    response::{AppError, AppResult},
    security::path_policy::{resolve_project_dir, validate_project_slug},
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{hash_map::RandomState, BTreeMap},
    fs::{self, File},
    hash::{BuildHasher, Hasher},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

fn failure(e: io::Error) -> AppError {
    AppError::io(format!(
        "分支文件操作未完成，请检查存储状态（{}）",
        e.kind()
    ))
}
fn changed() -> AppError {
    AppError::io("分支准备期间目录或正文发生变化，请核对源项目后重试")
}

#[derive(PartialEq)]
struct Folder {
    canonical: PathBuf,
    #[cfg(unix)]
    id: (u64, u64),
    #[cfg(not(unix))]
    created: std::time::SystemTime,
}
fn folder(path: &Path) -> AppResult<Folder> {
    let m = fs::symlink_metadata(path).map_err(failure)?;
    if !m.is_dir() {
        return Err(changed());
    }
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return Err(changed());
        }
    }
    Ok(Folder {
        canonical: fs::canonicalize(path).map_err(failure)?,
        #[cfg(unix)]
        id: (m.dev(), m.ino()),
        #[cfg(not(unix))]
        created: m.created().map_err(failure)?,
    })
}

fn digest(path: &Path, mut out: impl Write) -> AppResult<[u8; 32]> {
    if !super::text_publication::plain_file(path)? {
        return Err(changed());
    }
    let mut file = Meter(File::open(path).map_err(failure)?);
    let mut buffer = vec![0; 128 * 1024];
    let mut hash = Sha256::new();
    loop {
        let n = file.read(&mut buffer).map_err(failure)?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
        out.write_all(&buffer[..n]).map_err(failure)?;
    }
    Ok(hash.finalize().into())
}

fn collect(dir: &Path, limit: u32, target: Option<&Path>) -> AppResult<BTreeMap<String, [u8; 32]>> {
    let chapters = dir.join("chapters");
    folder(&chapters)?;
    let mut files = BTreeMap::new();
    for (n, path) in manuscript::branch_chapters(dir, limit)? {
        checkpoint(0, 1).map_err(AppError::io)?;
        let mut parts = vec![(format!("ch_{n:03}.md"), path)];
        let eval = format!("ch_{n:03}_eval.json");
        if super::text_publication::plain_file(&chapters.join(&eval))? {
            parts.push((eval.clone(), chapters.join(eval)));
        }
        for (name, source) in parts {
            let proof = if let Some(dest) = target {
                let path = dest.join("chapters").join(&name);
                let mut file = File::create_new(&path).map_err(failure)?;
                let hash = digest(&source, &mut file)?;
                file.sync_all().map_err(failure)?;
                hash
            } else {
                digest(&source, io::sink())?
            };
            files.insert(name, proof);
        }
    }
    Ok(files)
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn publish(from: &Path, to: &Path) -> io::Result<()> {
    use std::{
        ffi::CString,
        os::{
            raw::{c_char, c_int, c_uint},
            unix::ffi::OsStrExt,
        },
    };
    let src = CString::new(from.as_os_str().as_bytes())?;
    let dst = CString::new(to.as_os_str().as_bytes())?;
    #[cfg(target_os = "macos")]
    let status = {
        extern "C" {
            fn renamex_np(a: *const c_char, b: *const c_char, flags: c_uint) -> c_int;
        }
        // RENAME_EXCL. Both pointers refer to live NUL-terminated paths.
        unsafe { renamex_np(src.as_ptr(), dst.as_ptr(), 4) }
    };
    #[cfg(target_os = "linux")]
    let status = {
        extern "C" {
            fn renameat2(
                fd: c_int,
                a: *const c_char,
                fd2: c_int,
                b: *const c_char,
                flags: c_uint,
            ) -> c_int;
        }
        // AT_FDCWD and RENAME_NOREPLACE. No fallback to an overwriting rename.
        unsafe { renameat2(-100, src.as_ptr(), -100, dst.as_ptr(), 1) }
    };
    if status == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(windows)]
fn publish(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    extern "system" {
        fn MoveFileW(from: *const u16, to: *const u16) -> i32;
    }
    let wide = |p: &Path| {
        p.as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>()
    };
    let (src, dst) = (wide(from), wide(to));
    // MoveFileW requires a nonexistent destination. Both arrays include a terminator.
    if unsafe { MoveFileW(src.as_ptr(), dst.as_ptr()) } == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
fn publish(_: &Path, _: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

fn bible_bytes(src: &Path) -> AppResult<Option<Vec<u8>>> {
    let path = src.join("story_bible.json");
    if !super::text_publication::plain_file(&path)? {
        return Ok(None);
    }
    fs::read(path).map(Some).map_err(failure)
}

pub fn fork_project_branch(
    workspace_root: &Path,
    source_slug: &str,
    up_to_chapter: u32,
    new_slug: &str,
    branch_note: &str,
) -> AppResult<ProjectOverview> {
    let source = validate_project_slug(source_slug)?;
    let slug = validate_project_slug(new_slug)?;
    let src = resolve_project_dir(workspace_root, &source, true)?;
    let root = src.parent().ok_or_else(changed)?;
    let target = root.join(&slug);
    let origin = folder(&src)?;
    let base = folder(root)?;
    if target.try_exists().map_err(failure)? {
        return Err(AppError::exists("分支项目已存在，请换一个名称"));
    }
    let original = bible_bytes(&src)?;
    let stage_id = crate::file_job::stage("branch").map_err(AppError::io)?
        .unwrap_or_else(|| format!("{:016x}", RandomState::new().build_hasher().finish()));
    let parent = root.join(format!(".nw-fork-{stage_id}"));
    fs::create_dir(&parent).map_err(failure)?;
    let stage = parent.join(&slug);
    fs::create_dir(&stage).map_err(failure)?;
    let identity = folder(&stage)?;
    for sub in [
        "chapters",
        "manuscripts",
        "state",
        "logs",
        "drama",
        "exports",
    ] {
        fs::create_dir(stage.join(sub)).map_err(failure)?;
    }
    if let Some(raw) = &original {
        let mut bible: Value =
            serde_json::from_slice(raw).map_err(|_| AppError::io("原书设定损坏，未发布分支"))?;
        let title = bible
            .get("series_title")
            .and_then(Value::as_str)
            .unwrap_or(&source)
            .to_owned();
        let note: String = branch_note.trim().chars().take(12).collect();
        let suffix = if note.is_empty() {
            format!("平行分支·第{up_to_chapter}章起")
        } else {
            format!("分支·{note}")
        };
        bible
            .as_object_mut()
            .ok_or_else(changed)?
            .insert("series_title".into(), json!(format!("{title}（{suffix}）")));
        atomic_write_json(&stage.join("story_bible.json"), &bible)?;
    }
    let copied = collect(&src, up_to_chapter, Some(&stage))?;
    let now = utc_now_iso();
    atomic_write_json(
        &stage.join("project.json"),
        &json!({
            "slug":slug, "parent_project":source, "branched_at_chapter":up_to_chapter,
            "branch_note":branch_note.trim(),"created_at":now,"updated_at":now,"schema_version":"2.0"
        }),
    )?;
    rebuild_manuscripts(&stage)?;
    let overview = build_overview(&stage).ok_or_else(changed)?;
    if collect(&stage, u32::MAX, None)? != copied
        || collect(&src, up_to_chapter, None)? != copied
        || bible_bytes(&src)? != original
    {
        return Err(changed());
    }
    checkpoint(0, 0).map_err(AppError::io)?;
    commit().map_err(AppError::io)?;
    if resolve_project_dir(workspace_root, &source, true)? != src
        || folder(root)? != base
        || folder(&src)? != origin
        || folder(&stage)? != identity
    {
        return Err(changed());
    }
    publish(&stage, &target).map_err(failure)?;
    #[cfg(unix)]
    File::open(root)
        .and_then(|dir| dir.sync_all())
        .map_err(|_| AppError::io("分支已发布但目录同步未确认，请先核对书架"))?;
    let _ = fs::remove_dir(&parent);
    Ok(overview)
}
