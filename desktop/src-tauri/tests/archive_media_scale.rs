//! 仅手动运行。固定文本与条目数，用独立进程比较两种媒体规模的导出峰值。

use flate2::read::GzDecoder;
use novelwriter_studio_lib::files::project_archive::export_ai_canvas_bundle;
use novelwriter_studio_lib::novel::storage::init_project_dir;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

struct Temporary(PathBuf);
impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
#[ignore = "Synthetic 100 or 1000 MiB export, run separately under a memory profiler"]
fn export_media_scale() {
    let mib: usize = match std::env::var("NW_SCALE_MIB").unwrap().as_str() {
        "100" => 100,
        "1000" => 1000,
        _ => panic!("expected 100 or 1000"),
    };
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("nw-scale-{}-{stamp}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let dir = Temporary(root);
    let project = init_project_dir(&dir.0, "scale").unwrap();
    fs::write(project.join("chapters/ch_001.md"), "固定文本。").unwrap();
    let music = project.join("drama/music");
    fs::create_dir(&music).unwrap();
    for i in 0..50u8 {
        let mut f = File::create(music.join(format!("track-{i:02}.wav"))).unwrap();
        let block = vec![i; 64 * 1024];
        for _ in 0..(mib / 50 * 16) {
            f.write_all(&block).unwrap();
        }
    }
    let start = Instant::now();
    let receipt = export_ai_canvas_bundle(&dir.0, "scale", None).unwrap();
    println!(
        "scale_mib={mib} export_ms={} archive_bytes={}",
        start.elapsed().as_millis(),
        receipt.aicanvas_bytes
    );
    let mut tar = tar::Archive::new(GzDecoder::new(File::open(receipt.aicanvas_path).unwrap()));
    let mut found = std::collections::BTreeSet::new();
    let mut buf = [0; 64 * 1024];
    for entry in tar.entries().unwrap() {
        let mut entry = entry.unwrap();
        let path = entry.path().unwrap().into_owned();
        if !path.starts_with("assets/music") {
            continue;
        }
        let i: u8 = path
            .file_stem()
            .unwrap()
            .to_str()
            .unwrap()
            .strip_prefix("track-")
            .unwrap()
            .parse()
            .unwrap();
        assert!(i < 50 && found.insert(i));
        assert_eq!(entry.size(), (mib / 50 * 1024 * 1024) as u64);
        for _ in 0..(mib / 50 * 16) {
            entry.read_exact(&mut buf).unwrap();
            assert!(buf.iter().all(|&b| b == i));
        }
    }
    assert_eq!(found.len(), 50);
}
