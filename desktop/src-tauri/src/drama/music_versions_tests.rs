//! 只用临时目录和不可播放的标记字节验证音乐版本与交付契约。
use super::*;
use crate::files::project_archive::export_ai_canvas_bundle;
use std::io::Read;

fn sample() -> (tempfile::TempDir, String, PathBuf) {
    let root = tempfile::tempdir().unwrap();
    let slug = "mv_legacy".to_owned();
    let proj = crate::novel::storage::init_project_dir(root.path(), &slug).unwrap();
    atomic_write_json(&proj.join("story_bible.json"), &serde_json::json!({
        "series_title":"春","genre_and_tone":"MV","music_first":true
    })).unwrap();
    let track = crate::drama::music_lyria_pack::import_project_music_file(
        root.path(), &slug, "mv_master", "春", "春.m4a", "Zmlyc3Q="
    ).unwrap();
    choose(root.path(), &slug, &track.file_name, true).unwrap();
    (root, slug, proj)
}

#[test]
fn legacy_song_project_reopens_and_delivers_only_selected_versions() {
    let (root, slug, p) = sample();
    let detail = crate::novel::detail::get_project_detail(root.path(), &slug).unwrap();
    assert!(detail.chapter_index.is_empty());
    assert_eq!(detail.story_bible["music_first"], true);
    assert_eq!(detail.overview.series_title, "春");
    let wave = save(&p, "mv_master", "wav", b"second", "new", "HappyShrimp").unwrap();
    let alt = save(&p, "mv_master", "wav", b"third", "other", "Local").unwrap();
    assert_ne!(wave, alt);
    assert_eq!(
        fs::read(p.join("drama/music/mv_master.m4a")).unwrap(),
        b"first"
    );
    assert_eq!(
        versions(&p)
            .unwrap()
            .iter()
            .filter(|v| v.active && v.pinned)
            .count(),
        1
    );
    let export = |selected: &str, bytes: &[u8]| {
        let receipt = export_ai_canvas_bundle(root.path(), &slug, None).unwrap();
        let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(
            fs::File::open(receipt.aicanvas_path).unwrap(),
        ));
        let mut seen = 0;
        let mut canvas = String::new();
        for e in tar.entries().unwrap() {
            let mut e = e.unwrap();
            let path = e.path().unwrap().into_owned();
            if path.starts_with("assets/music") {
                assert_eq!(path.file_name().unwrap(), selected);
                let mut data = vec![];
                e.read_to_end(&mut data).unwrap();
                assert_eq!(data, bytes);
                seen += 1;
            } else if path.ends_with("canvases.json") {
                e.read_to_string(&mut canvas).unwrap();
            }
        }
        assert_eq!(seen, 1);
        assert!(
            canvas.contains(selected) && canvas.contains("source-audio") && !canvas.contains(&alt)
        );
    };
    export("mv_master.m4a", b"first");
    choose(root.path(), &slug, &wave, true).unwrap();
    export(&wave, b"second");
    choose(root.path(), &slug, &wave, false).unwrap();
    export("mv_master.m4a", b"first");
}

#[test]
fn changed_or_missing_selection_never_falls_back() {
    let (root, slug, p) = sample();
    let second = save(&p, "mv_master", "wav", b"other", "alt", "cloud").unwrap();
    let path = p.join("drama/music/mv_master.m4a");
    fs::write(&path, b"stale").unwrap();
    assert!(export_ai_canvas_bundle(root.path(), &slug, None).is_err());
    assert!(choose(root.path(), &slug, "mv_master.m4a", true).is_err());
    fs::remove_file(path).unwrap();
    assert!(versions(&p).unwrap().iter().any(|v| v.missing));
    assert!(export_ai_canvas_bundle(root.path(), &slug, None).is_err());
    choose(root.path(), &slug, &second, true).unwrap();
    export_ai_canvas_bundle(root.path(), &slug, None).unwrap();
}

#[test]
fn legacy_versions_and_failed_import_do_not_overwrite_music() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let p = crate::novel::storage::init_project_dir(root, "test").unwrap();
    assert!(crate::drama::music_lyria_pack::import_project_music_file(
        root, "test", "mv_master", "bad", "a.mp3", "not-a-base64"
    ).is_err());
    assert!(!p.join(CATALOG).exists());
    let dir = p.join("drama/music");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("A.mp3"), b"old").unwrap();
    let name = save(&p, "A", "wav", b"new", "song", "flow").unwrap();
    assert_ne!(name, "A.wav");
    let tracks = super::super::music_gen::list_project_generated_music(root, "test").unwrap();
    assert_eq!(tracks[0].file_name, "A.mp3");
    assert_eq!(tracks.len(), 1);
    fs::write(p.join(CATALOG), "oops").unwrap();
    assert!(save(&p, "A", "mp3", b"data", "x", "local").is_err());
    assert_eq!(fs::read(dir.join("A.mp3")).unwrap(), b"old");
    assert_eq!(fs::read_dir(dir).unwrap().count(), 2);
}

#[test]
fn parallel_downloads_get_distinct_versions() {
    let (_root, _, p) = sample();
    std::thread::scope(|s| {
        for i in 0..6 {
            let p = &p;
            s.spawn(move || save(p, "parallel", "mp3", &[i], "x", "engine").unwrap());
        }
    });
    let all = versions(&p).unwrap();
    assert_eq!(all.len(), 7);
    assert_eq!(all.iter().filter(|v| v.active).count(), 2);
}

#[cfg(unix)]
#[test]
fn no_links_or_escape() {
    let (_root, _, p) = sample();
    assert!(save(&p, "../x", "wav", b"a", "a", "x").is_err());
    let outside = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(p.join("project.json"), p.join("drama/music/s.mp3")).unwrap();
    assert!(audio_path(&p, "s.mp3").is_err());
    fs::rename(p.join("drama/music"), p.join("drama/orig")).unwrap();
    std::os::unix::fs::symlink(outside.path(), p.join("drama/music")).unwrap();
    assert!(save(&p, "x", "wav", b"a", "a", "x").is_err());
    assert!(versions(&p).is_err());
    assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
}

#[test]
fn native_project_and_standard_pack_use_selected_take_without_drama() {
    let (root, slug, p) = sample();
    let next = save(&p, "mv_master", "mp3", b"replacement", "x", "local").unwrap();
    choose(root.path(), &slug, &next, true).unwrap();
    let opts = crate::files::archive_nodes::AiCanvasExportOptions {
        native_project: true,
        ..Default::default()
    };
    let receipt = export_ai_canvas_bundle(root.path(), &slug, Some(opts)).unwrap();
    let entry = PathBuf::from(receipt.native_project_path.unwrap());
    assert!(entry.is_file());
    fn music(dir: &Path, result: &mut Vec<Vec<u8>>) {
        for item in fs::read_dir(dir).unwrap() {
            let path = item.unwrap().path();
            if path.is_dir() {
                music(&path, result);
            } else if matches!(
                path.extension().and_then(|s| s.to_str()),
                Some("mp3" | "m4a")
            ) {
                result.push(fs::read(path).unwrap());
            }
        }
    }
    let mut files = vec![];
    music(entry.parent().unwrap(), &mut files);
    assert_eq!(files, vec![b"replacement".to_vec()]);
    let receipt = crate::files::general_export::export_general_standard_pack(
        root.path(),
        &slug,
        Default::default(),
    )
    .unwrap();
    files.clear();
    music(Path::new(&receipt.output_dir), &mut files);
    assert_eq!(files, vec![b"replacement".to_vec()]);
}
