//! 用隔离的合成文件验证媒体计划的范围、容量和写包时的变更检测。
use super::*;
use std::hash::{BuildHasher, Hasher, RandomState};

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "media-test-{:x}",
            RandomState::new().build_hasher().finish()
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn source(&self) -> MediaSource {
        let path = self.0.join("a.wav");
        fs::write(&path, b"abc").unwrap();
        MediaSource::plan(&self.0, &path, 3).unwrap().unwrap()
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn skips_empty_missing_outside_and_oversize_files() {
    let dir = Temp::new();
    let path = dir.0.join("a.wav");
    assert!(MediaSource::plan(&dir.0, &path, 3).unwrap().is_none());
    File::create(&path).unwrap().set_len(0).unwrap();
    assert!(MediaSource::plan(&dir.0, &path, 3).unwrap().is_none());
    File::create(&path)
        .unwrap()
        .set_len(25 * 1024 * 1024 + 1)
        .unwrap();
    assert!(MediaSource::plan(&dir.0, &path, 25 * 1024 * 1024)
        .unwrap()
        .is_none());
    let other = Temp::new();
    assert!(MediaSource::plan(&other.0, &path, u64::MAX)
        .unwrap()
        .is_none());
    #[cfg(unix)]
    {
        let link = other.0.join("escape");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        assert!(MediaSource::plan(&other.0, &link, u64::MAX)
            .unwrap()
            .is_none());
    }
}

#[test]
fn second_package_rejects_same_length_edit_even_with_original_mtime() {
    let dir = Temp::new();
    let source = dir.source();
    let mut first = tar::Builder::new(Vec::new());
    source.append(&mut first, "assets/media/a.wav").unwrap();
    let bytes = first.into_inner().unwrap();
    let mut archive = tar::Archive::new(&bytes[..]);
    let mut contents = Vec::new();
    archive
        .entries()
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .read_to_end(&mut contents)
        .unwrap();
    assert_eq!(contents, b"abc");
    let path = &source.candidate.path;
    let modified = fs::metadata(path).unwrap().modified().unwrap();
    fs::write(path, b"xyz").unwrap();
    File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(modified)
        .unwrap();
    assert!(source
        .append(&mut tar::Builder::new(Vec::new()), "assets/media/a.wav")
        .is_err());
}

#[test]
fn truncated_or_extended_file_after_open_fails() {
    for new in ["a", "abcd"] {
        let dir = Temp::new();
        let source = dir.source();
        let mut input = source.candidate.open().unwrap();
        let mut buf = [0u8; 8];
        input.read_exact(&mut buf[..1]).unwrap();
        fs::write(&source.candidate.path, new).unwrap();
        if new.len() < 3 {
            assert!(input.read(&mut buf).is_err());
        } else {
            assert_eq!(input.read(&mut buf).unwrap(), 2);
            assert!(input.finish(&source.candidate).is_err());
        }
    }
}

#[test]
fn desktop_export_preserves_chapter_priority_and_skips_oversized_latest() {
    let dir = Temp::new();
    let project = crate::novel::storage::init_project_dir(&dir.0, "chapters").unwrap();
    fs::write(project.join("chapters/ch_001.md"), "合成示例。").unwrap();
    for chapter in 1..=2 {
        let folder = project.join(format!("audiobooks/ch_{chapter:03}"));
        fs::create_dir_all(&folder).unwrap();
        fs::write(
            folder.join("script.json"),
            r#"{"lines":[{"text":"合成示例。"}]}"#,
        )
        .unwrap();
        fs::write(
            folder.join(format!("ch_{chapter:03}_breeze.mp3")),
            b"fallback",
        )
        .unwrap();
        if chapter == 1 {
            fs::write(folder.join("latest.mp3"), b"latest").unwrap();
        } else {
            File::create(folder.join("latest.mp3"))
                .unwrap()
                .set_len(24 * 1024 * 1024 + 1)
                .unwrap();
        }
    }
    let receipt =
        super::super::project_archive::export_ai_canvas_bundle(&dir.0, "chapters", None).unwrap();
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(
        File::open(receipt.aicanvas_path).unwrap(),
    ));
    let mut seen = Vec::new();
    for e in tar.entries().unwrap() {
        let mut e = e.unwrap();
        let path = e.path().unwrap().into_owned();
        if path.starts_with("assets/audiobooks") {
            let mut contents = String::new();
            e.read_to_string(&mut contents).unwrap();
            seen.push((path, contents));
        }
    }
    assert_eq!(
        seen,
        vec![
            (
                PathBuf::from("assets/audiobooks/ch_001.mp3"),
                "latest".to_owned()
            ),
            (
                PathBuf::from("assets/audiobooks/ch_002.mp3"),
                "fallback".to_owned()
            ),
        ]
    );
}
