//! 项目音乐版本。旧项目沿用原文件，每轨候选不覆盖首版，显式选用后校验内容再交付。
use super::music_gen::GeneratedMusicTrack;
use crate::novel::storage::{atomic_write_json, utc_now_iso};
use crate::response::{AppError, AppResult};
use crate::security::path_policy::resolve_project_dir;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::Mutex,
};

static WRITES: Mutex<()> = Mutex::new(());
const MAX: u64 = 50 * 1024 * 1024;
const CATALOG: &str = "drama/music_versions.json";
const TAKE: &str = "__nw_take_";

#[derive(Default, Serialize, Deserialize)]
struct Catalog {
    versions: BTreeMap<String, Info>,
    choices: BTreeMap<String, Choice>,
}
#[derive(Serialize, Deserialize)]
struct Info {
    track: String,
    title: String,
    source: String,
    created: String,
    sha256: String,
}
#[derive(Serialize, Deserialize)]
struct Choice {
    file: String,
    sha256: String,
}

/// 前端显示每个候选的交付状态，区别于试听选择。
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Version {
    #[serde(flatten)]
    pub track: GeneratedMusicTrack,
    pub active: bool,
    pub pinned: bool,
    pub missing: bool,
    #[serde(skip)]
    pub expected: Option<String>,
}

fn io(e: std::io::Error) -> AppError {
    AppError::io(e.to_string())
}
fn checked(dir: &Path) -> AppResult<PathBuf> {
    for p in [
        dir.to_owned(),
        dir.join("drama"),
        dir.join("drama/music"),
        dir.join(CATALOG),
    ] {
        match p.symlink_metadata() {
            Ok(m) if m.is_symlink() => {
                return Err(AppError::invalid("音乐目录或版本记录不能为符号链接"))
            }
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(io(e)),
            _ => {}
        }
    }
    Ok(dir.join("drama/music"))
}

fn catalog(proj: &Path) -> AppResult<Catalog> {
    match fs::read(proj.join(CATALOG)) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map_err(|_| AppError::invalid("音乐版本记录损坏，请恢复后重试")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Catalog::default()),
        Err(e) => Err(io(e)),
    }
}

fn commit(proj: &Path, c: &Catalog) -> AppResult<()> {
    let v = serde_json::to_value(c).map_err(|e| AppError::io(e.to_string()))?;
    atomic_write_json(&proj.join(CATALOG), &v)
}

fn audio(name: &str) -> bool {
    let ext = name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    matches!(ext.as_str(), "mp3" | "wav" | "m4a" | "aac" | "flac" | "ogg")
}

/// 只允许项目内的普通音乐文件，不接受目录、链接或路径片段。
pub(crate) fn audio_path(proj: &Path, name: &str) -> AppResult<PathBuf> {
    if !audio(name) || name.contains(['/', '\\', ':']) || name.starts_with('.') {
        return Err(AppError::invalid("非法音乐文件名"));
    }
    let path = checked(proj)?.join(name);
    if !path.symlink_metadata().map_err(io)?.is_file() {
        return Err(AppError::invalid("请选择项目中的普通音频文件"));
    }
    Ok(path)
}

/// 所有引擎和外部导入共用。先完成临时文件，再无覆盖发布。
pub(crate) fn save(
    proj: &Path,
    stem: &str,
    ext: &str,
    data: &[u8],
    title: &str,
    source: &str,
) -> AppResult<String> {
    let _guard = WRITES
        .lock()
        .map_err(|_| AppError::io("音乐版本暂不可写"))?;
    let dir = checked(proj)?;
    if stem.is_empty()
        || !stem
            .chars()
            .all(|x| x.is_ascii_alphanumeric() || matches!(x, '_' | '-'))
        || !(audio(&format!("x.{ext}")) && ext.chars().all(|x| x.is_ascii_alphanumeric())
            || ext == "lrc")
        || data.is_empty()
    {
        return Err(AppError::invalid("音乐轨道名或内容无效"));
    }
    let mut c = catalog(proj)?;
    fs::create_dir_all(&dir).map_err(io)?;
    let mut name = format!("{stem}.{ext}");
    let existing = c.choices.contains_key(stem)
        || c.versions.values().any(|i| i.track == stem)
        || fs::read_dir(&dir).map_err(io)?.any(|f| {
            f.map_or(true, |f| {
                let n = f.file_name().to_string_lossy().into_owned();
                n.eq_ignore_ascii_case(&name)
                    || (ext != "lrc"
                        && audio(&n)
                        && n.rsplit_once('.')
                            .is_some_and(|(s, _)| s.eq_ignore_ascii_case(stem)))
            })
        });
    if existing && ext != "lrc" || dir.join(&name).symlink_metadata().is_ok() {
        name = format!("{stem}{TAKE}{}.{ext}", uuid::Uuid::new_v4().simple());
    }
    let mut tmp = tempfile::NamedTempFile::new_in(&dir).map_err(io)?;
    tmp.write_all(data).map_err(io)?;
    tmp.as_file().sync_all().map_err(io)?;
    let path = dir.join(&name);
    tmp.persist_noclobber(&path).map_err(|e| io(e.error))?;
    if ext != "lrc" {
        c.versions.insert(
            name.clone(),
            Info {
                track: stem.into(),
                title: title.trim().into(),
                source: source.into(),
                created: utc_now_iso(),
                sha256: format!("{:x}", Sha256::digest(data)),
            },
        );
        if let Err(e) = commit(proj, &c) {
            let _ = fs::remove_file(&path);
            return Err(e);
        }
    }
    Ok(name)
}

/// 无记录的历史文件保留原有导出语义。锁定版本缺失时保留提示，绝不自动换曲。
pub(crate) fn versions(proj: &Path) -> AppResult<Vec<Version>> {
    let _guard = WRITES
        .lock()
        .map_err(|_| AppError::io("音乐版本暂不可读"))?;
    read_versions(proj)
}

fn read_versions(proj: &Path) -> AppResult<Vec<Version>> {
    let dir = checked(proj)?;
    let c = catalog(proj)?;
    let mut result = vec![];
    let entries = match fs::read_dir(dir) {
        Ok(e) => Some(e),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(io(e)),
    };
    for item in entries.into_iter().flatten() {
        let item = item.map_err(io)?;
        let Some(name) = item.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if !audio(&name) || name.starts_with('.') || !item.file_type().map_err(io)?.is_file() {
            continue;
        }
        let stem = name.rsplit_once('.').unwrap().0;
        let info = c.versions.get(&name);
        let fallback = stem
            .rsplit_once(TAKE)
            .filter(|(_, suffix)| {
                suffix.len() == 32 && suffix.chars().all(|c| c.is_ascii_hexdigit())
            })
            .map_or(stem, |(base, _)| base);
        let key = info.map_or(fallback, |i| i.track.as_str());
        let choice = c.choices.get(key);
        let pinned = choice.is_some_and(|p| p.file == name);
        let active = pinned || choice.is_none() && stem == key;
        let expected = choice.map(|p| p.sha256.clone());
        let track = GeneratedMusicTrack {
            track_id: key.into(),
            title: info
                .map(|i| i.title.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or(key)
                .into(),
            rel_path: format!("drama/music/{name}"),
            file_name: name,
            engine_label: info.map_or("本地文件", |i| &i.source).into(),
            family: "saved".into(),
            size_bytes: item.metadata().map_err(io)?.len(),
            compiled_prompt: None,
            audio_data_url: None,
            created_at: info.map_or("", |i| &i.created).into(),
        };
        result.push(Version {
            track,
            active,
            pinned,
            missing: false,
            expected,
        });
    }
    for (key, choice) in &c.choices {
        if !result.iter().any(|r| r.pinned && r.track.track_id == *key) {
            result.push(Version {
                active: true,
                pinned: true,
                missing: true,
                expected: Some(choice.sha256.clone()),
                track: GeneratedMusicTrack {
                    track_id: key.clone(),
                    file_name: choice.file.clone(),
                    title: key.clone(),
                    rel_path: String::new(),
                    engine_label: String::new(),
                    family: "missing".into(),
                    size_bytes: 0,
                    audio_data_url: None,
                    compiled_prompt: None,
                    created_at: String::new(),
                },
            });
        }
    }
    result.sort_by(|a, b| {
        (&a.track.created_at, &a.track.file_name).cmp(&(&b.track.created_at, &b.track.file_name))
    });
    Ok(result)
}

/// 按轨锁定交付版本。取消锁定需明确指定原文件，避免误删另一会话的选择。
pub fn choose(root: &Path, slug: &str, name: &str, pin: bool) -> AppResult<()> {
    let proj = resolve_project_dir(root, slug, true)?;
    let _guard = WRITES
        .lock()
        .map_err(|_| AppError::io("音乐版本暂不可写"))?;
    let v = read_versions(&proj)?
        .into_iter()
        .find(|v| v.track.file_name == name)
        .ok_or_else(|| AppError::invalid("找不到该版本"))?;
    let mut c = catalog(&proj)?;
    if pin {
        let path = audio_path(&proj, name)?;
        if v.missing || v.track.size_bytes == 0 || v.track.size_bytes > MAX {
            return Err(AppError::invalid("请选择存在且不超过 50 MB 的音频"));
        }
        let sha256 = format!(
            "{:x}",
            Sha256::digest(crate::file_job::read_audio(path).map_err(io)?)
        );
        if c.versions.get(name).is_some_and(|i| i.sha256 != sha256) {
            return Err(AppError::invalid(
                "候选内容已被外部替换，请作为新版本重新导入",
            ));
        }
        c.choices.insert(
            v.track.track_id,
            Choice {
                file: name.into(),
                sha256,
            },
        );
    } else if v.pinned {
        c.choices.remove(&v.track.track_id);
    } else {
        return Err(AppError::invalid("该版本尚未锁定"));
    }
    commit(&proj, &c)
}

#[cfg(test)]
#[path = "music_versions_tests.rs"]
mod tests;
