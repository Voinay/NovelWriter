//! 手动同步的桌面导出回归。通过正常导出入口生成项目包，不调用模型。

use flate2::{read::GzDecoder, write::GzEncoder, Compression};
use novelwriter_studio_lib::files::archive_assets::append_tar_bytes;
use novelwriter_studio_lib::files::archive_v4_canonical::hash_exchange_value;
use novelwriter_studio_lib::files::project_archive::export_ai_canvas_bundle;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
#[cfg(windows)]
use std::fs::OpenOptions;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use tar::{Archive, Builder};

#[path = "support/export_fixture.rs"]
mod export_fixture;
use export_fixture::publish_test_fixture;
#[path = "support/direct_sync.rs"]
mod direct_sync;

const SLUG: &str = "desktop-interop";

struct Workspace {
    parent: PathBuf,
    path: PathBuf,
}

impl Workspace {
    fn new() -> Self {
        static NEXT_WORKSPACE: AtomicUsize = AtomicUsize::new(0);
        let parent = fs::canonicalize(std::env::temp_dir()).expect("temporary directory");
        let time = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let sequence = NEXT_WORKSPACE.fetch_add(1, Ordering::Relaxed);
        let path = parent.join(format!("novelwriter-desktop-interop-{}-{time}-{sequence}", std::process::id()));
        fs::create_dir(&path).expect("create isolated test workspace");
        Self { parent, path }
    }

    fn init_project(&self, script: &str) -> PathBuf {
        let project = self.path.join("projects").join(SLUG);
        fs::create_dir_all(project.join("chapters")).unwrap();
        fs::create_dir_all(project.join("drama")).unwrap();
        write_json(&project.join("story_bible.json"), &json!({ "series_title": "连续导出联调" }));
        fs::write(project.join("chapters/ch_001.md"), "第一章原文。\n").unwrap();
        write_script(&project, script);
        project
    }

    fn export(&self) -> PathBuf {
        let receipt = export_ai_canvas_bundle(&self.path, SLUG, None).expect("desktop exporter");
        PathBuf::from(receipt.aicanvas_path)
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let Ok(path) = fs::canonicalize(&self.path) else { return };
        if path == self.path && path.parent() == Some(self.parent.as_path()) {
            let _ = fs::remove_dir_all(path);
        }
    }
}

fn write_json(path: &Path, value: &Value) {
    fs::write(path, serde_json::to_vec(value).unwrap()).unwrap();
}

fn write_script(project: &Path, script: &str) {
    write_json(&project.join("drama/drama_pack.json"), &json!({
        "episodes": [{
            "episode_num": 1,
            "title": "第一集",
            "episode_outline": "第一集大纲",
            "episode_script": script,
            "video_15s_blocks": []
        }]
    }));
}

fn read_exchange(path: &Path) -> Value {
    let file = File::open(path).expect("open project archive");
    let mut archive = Archive::new(GzDecoder::new(file));
    for entry in archive.entries().expect("archive entries") {
        let entry = entry.expect("archive entry");
        if entry.path().expect("archive path").as_ref() == Path::new("exchange.json") {
            return serde_json::from_reader(entry).expect("parse published exchange");
        }
    }
    panic!("missing exchange.json");
}

fn archive_members(path: &Path) -> Vec<PathBuf> {
    let file = File::open(path).expect("open project archive");
    Archive::new(GzDecoder::new(file)).entries().expect("archive entries")
        .map(|entry| entry.unwrap().path().unwrap().into_owned()).collect()
}

fn head_revision(exchange: &Value) -> &Value {
    exchange["revisions"].as_array().unwrap().iter().find(|revision| {
        revision["revisionId"] == exchange["head"]["revisionId"]
    }).expect("published head must have a full snapshot")
}

fn published_script(exchange: &Value) -> &str {
    head_revision(exchange)["snapshot"]["entities"].as_array().unwrap().iter()
        .find(|entity| entity["kind"] == "episode" && entity["id"] == "ep-001").unwrap()
        ["data"]["content"]["script"].as_str().unwrap()
}

fn assert_followup(previous: &Value, next: &Value) {
    assert_ne!(next["head"], previous["head"]);
    assert_eq!(next["lineageId"], previous["lineageId"]);
    assert_eq!(head_revision(next)["snapshot"]["rootProjectId"], head_revision(previous)["snapshot"]["rootProjectId"]);
    assert_eq!(head_revision(next)["parents"], json!([previous["head"]]));
    assert!(next["revisions"].as_array().unwrap().contains(head_revision(previous)));
}

#[test]
fn test_aicanvas_v4_new_structure_archive_contract() {
    // 导出会重建原文并更新项目记录，只能使用隔离的合成工作区。
    let workspace = Workspace::new();
    workspace.init_project("原生归档契约");
    let receipt = export_ai_canvas_bundle(&workspace.path, SLUG, None).unwrap();
    let path = Path::new(&receipt.aicanvas_path);
    let mut archive = Archive::new(GzDecoder::new(File::open(path).unwrap()));
    let mut entries = archive.entries().unwrap();
    let names = ["manifest.json", "project.json", "episodes.json", "canvases.json", "contents.json", "exchange.json"];
    let [manifest, project, _, _, contents, exchange] = names.map(|name| {
        let entry = entries.next().expect("missing v4 record").unwrap();
        assert!(entry.header().entry_type().is_file());
        assert_eq!(entry.path().unwrap().as_ref(), Path::new(name));
        serde_json::from_reader::<_, Value>(entry).unwrap()
    });
    assert_eq!(manifest["formatVersion"], 4);
    assert_eq!(manifest["projectKind"], "series");
    assert!(manifest["projectId"].is_string());
    assert_eq!(manifest["projectId"], project["id"]);
    assert_eq!(exchange["version"], 2);
    assert!(contents["project"]["data"]["storyGraph"].get("revision").is_none());
    assert_eq!(published_script(&exchange), "原生归档契约");
    assert_eq!(receipt.aicanvas_bytes, fs::metadata(path).unwrap().len());
    assert_eq!(receipt.aicassets_bytes, fs::metadata(&receipt.aicassets_path).unwrap().len());
    assert_eq!(receipt.archive_sha256, format!("{:x}", Sha256::digest(fs::read(path).unwrap())));
}

#[test]
fn aicanvas_desktop_export_reuses_revision_and_keeps_chain_after_delivery_moves() {
    let workspace = Workspace::new();
    let suffix = std::env::var("NOVELWRITER_INTEROP_NONCE").map(|nonce| format!(" {nonce}")).unwrap_or_default();
    let first_script = format!("第一版剧本{suffix}");
    let second_script = format!("第二版剧本{suffix}");
    let project = workspace.init_project(&first_script);

    let archive = workspace.export();
    assert_eq!(archive, project.join(format!("exports/ai_canvas/{SLUG}.aicanvas")));
    let before = read_exchange(&archive);
    assert_eq!(published_script(&before), first_script);
    assert!(head_revision(&before)["parents"].as_array().unwrap().is_empty());

    assert_eq!(workspace.export(), archive);
    assert_eq!(read_exchange(&archive)["head"], before["head"], "unchanged work must reuse its head");

    let moved = workspace.path.join("original-delivery.aicanvas");
    fs::rename(&archive, &moved).expect("move away the first delivered archive");
    write_script(&project, &second_script);
    let update = workspace.export();
    assert_eq!(update, archive);
    let after = read_exchange(&update);
    assert_followup(&before, &after);
    assert_eq!(published_script(&after), second_script);
    assert_eq!(read_exchange(&moved)["head"], before["head"]);

    if let Some(output_dir) = std::env::var_os("NOVELWRITER_INTEROP_OUT") {
        let output_dir = PathBuf::from(output_dir);
        fs::create_dir_all(&output_dir).unwrap();
        publish_test_fixture(&moved, &output_dir.join("before.aicanvas"));
        publish_test_fixture(&update, &output_dir.join("after.aicanvas"));
    }
}

#[test]
fn aicanvas_desktop_export_failed_publication_does_not_advance_parent() {
    let workspace = Workspace::new();
    let project = workspace.init_project("已发布的剧本");
    let archive = workspace.export();
    let before = read_exchange(&archive);
    fs::rename(&archive, workspace.path.join("saved-before.aicanvas")).unwrap();

    fs::create_dir(&archive).expect("block publication with a directory");
    write_script(&project, "未能发布的剧本");
    assert!(export_ai_canvas_bundle(&workspace.path, SLUG, None).is_err());
    fs::remove_dir(&archive).expect("remove empty publication blocker");

    write_script(&project, "最终发布的剧本");
    let after = read_exchange(&workspace.export());
    assert_followup(&before, &after);
    assert_eq!(published_script(&after), "最终发布的剧本");
}

#[cfg(windows)]
#[test]
fn aicanvas_desktop_export_recovers_a_delivered_revision_after_journal_commit_fails() {
    use std::os::windows::fs::OpenOptionsExt;

    let workspace = Workspace::new();
    let project = workspace.init_project("第一个已发布版本");
    let archive = workspace.export();
    let before = read_exchange(&archive);
    let journal = project.join("state/ai_canvas_export_v4.json");
    // 允许读写打开记录，唯独禁止将现有记录移除或替换。
    let blocked_replace = OpenOptions::new().read(true).share_mode(0x01 | 0x02).open(&journal).unwrap();
    write_script(&project, "已交付但记录提交被阻拦的版本");
    let failure = export_ai_canvas_bundle(&workspace.path, SLUG, None).unwrap_err();
    assert!(failure.message.contains("项目包已发布，版本记录保存失败"));
    let delivered = read_exchange(&archive);
    assert_followup(&before, &delivered);
    let persisted: Value = serde_json::from_slice(&fs::read(&journal).unwrap()).unwrap();
    assert_eq!(persisted["head"], before["head"]);
    drop(blocked_replace);

    write_script(&project, "恢复成功后的新版本");
    let after = read_exchange(&workspace.export());
    assert_followup(&delivered, &after);
    assert_eq!(published_script(&after), "恢复成功后的新版本");
}

#[test]
fn aicanvas_desktop_export_retains_older_ancestry_when_full_snapshots_are_compacted() {
    let workspace = Workspace::new();
    let project = workspace.init_project("已关联的初版");
    let before = read_exchange(&workspace.export());
    let mut previous = before.clone();
    for sequence in 1..=9 {
        write_script(&project, &format!("第 {sequence} 次更新"));
        let next = read_exchange(&workspace.export());
        assert_followup(&previous, &next);
        previous = next;
    }
    assert_eq!(previous["revisions"].as_array().unwrap().len(), 8);
    assert!(previous["ancestors"].as_array().unwrap().iter().any(|entry| {
        entry["revisionId"] == before["head"]["revisionId"] && entry.get("snapshot").is_none()
    }));
}

fn replace_identity(value: &mut Value, current: &str, previous: &str) {
    match value {
        Value::String(text) => *text = text.replace(current, previous),
        Value::Array(items) => items.iter_mut().for_each(|item| replace_identity(item, current, previous)),
        Value::Object(object) => object.values_mut().for_each(|item| replace_identity(item, current, previous)),
        _ => (),
    }
}

fn write_pre_chain_delivery(source: &Path, dest: &Path, current: &Value) {
    let old_project = format!("series-{SLUG}");
    let old_lineage = format!("lineage-{SLUG}");
    let project_id = head_revision(current)["snapshot"]["rootProjectId"].as_str().unwrap();
    let lineage_id = current["lineageId"].as_str().unwrap();
    let mut archive = Archive::new(GzDecoder::new(File::open(source).unwrap()));
    let mut entries = archive.entries().unwrap();
    let mut manifest: Value = serde_json::from_reader(entries.next().unwrap().unwrap()).unwrap();
    manifest["projectId"] = json!(old_project);
    let mut body = Vec::new();
    for entry in entries {
        let mut entry = entry.unwrap();
        let path = entry.path().unwrap().to_str().unwrap().to_owned();
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        if !path.starts_with("assets/") {
            let mut value: Value = serde_json::from_slice(&bytes).unwrap();
            replace_identity(&mut value, project_id, &old_project);
            replace_identity(&mut value, lineage_id, &old_lineage);
            if path == "exchange.json" {
                let revision = &mut value["revisions"][0];
                let header = json!({
                    "canonicalVersion": 2,
                    "adapterVersion": revision["adapterVersion"],
                    "lineageId": old_lineage,
                    "contentDigest": hash_exchange_value(&revision["snapshot"]),
                    "parents": []
                });
                revision["contentDigest"] = header["contentDigest"].clone();
                revision["revisionId"] = json!(hash_exchange_value(&header));
                value["head"]["revisionId"] = revision["revisionId"].clone();
            }
            bytes = serde_json::to_vec(&value).unwrap();
            let listed = manifest["entries"].as_array_mut().unwrap().iter_mut()
                .find(|item| item["path"] == path).unwrap();
            listed["bytes"] = json!(bytes.len());
            listed["sha256"] = json!(format!("{:x}", Sha256::digest(&bytes)));
        }
        body.push((path, bytes));
    }
    let mut output = Builder::new(GzEncoder::new(File::create(dest).unwrap(), Compression::default()));
    append_tar_bytes(&mut output, "manifest.json", &serde_json::to_vec(&manifest).unwrap()).unwrap();
    for (path, bytes) in body {
        append_tar_bytes(&mut output, &path, &bytes).unwrap();
    }
    output.into_inner().unwrap().finish().unwrap();
}

#[test]
fn aicanvas_desktop_export_recovers_pre_chain_delivery_only_for_its_project() {
    let original_workspace = Workspace::new();
    original_workspace.init_project("已交付的剧本");
    let original_archive = original_workspace.export();
    let modern = read_exchange(&original_archive);

    let restored_workspace = Workspace::new();
    let project = restored_workspace.init_project("承接已交付版本");
    let archive = project.join(format!("exports/ai_canvas/{SLUG}.aicanvas"));
    fs::create_dir_all(archive.parent().unwrap()).unwrap();
    // 现代包即使文件同名，也不能在另一部作品中充当初始版本。
    fs::copy(&original_archive, &archive).unwrap();
    assert!(export_ai_canvas_bundle(&restored_workspace.path, SLUG, None).is_err());
    assert_eq!(read_exchange(&archive), modern);

    // 旧桌面版按作品 slug 生成根和谱系 ID，保留已关联画布的共同版本。
    write_pre_chain_delivery(&original_archive, &archive, &modern);
    let before = read_exchange(&archive);
    assert_eq!(before["lineageId"], format!("lineage-{SLUG}"));
    assert_eq!(head_revision(&before)["snapshot"]["rootProjectId"], format!("series-{SLUG}"));

    assert_eq!(restored_workspace.export(), archive);
    let after = read_exchange(&archive);
    assert_followup(&before, &after);
    assert_eq!(published_script(&after), "承接已交付版本");
}

#[test]
fn aicanvas_desktop_export_deduplicates_identical_media_without_losing_logical_files() {
    let workspace = Workspace::new();
    let project = workspace.init_project("两集共用的剧本文字");
    let drama_path = project.join("drama/drama_pack.json");
    let mut drama: Value = serde_json::from_slice(&fs::read(&drama_path).unwrap()).unwrap();
    let mut second = drama["episodes"][0].clone();
    second["episode_num"] = json!(2);
    second["title"] = json!("第二集");
    drama["episodes"].as_array_mut().unwrap().push(second);
    write_json(&drama_path, &drama);

    let archive = workspace.export();
    let exchange = read_exchange(&archive);
    let entities = head_revision(&exchange)["snapshot"]["entities"].as_array().unwrap();
    let locate_file = |name: &str| {
        entities.iter().find(|entity| entity["kind"] == "file" && entity["data"]["name"] == name).unwrap()
    };
    let first = locate_file("EP001.txt");
    let second = locate_file("EP002.txt");
    assert_ne!(first["id"], second["id"]);
    assert_eq!(first["data"]["mediaId"], second["data"]["mediaId"]);

    let registered = exchange["files"].as_array().unwrap();
    assert_eq!(registered.iter().filter(|entry| entry["mediaId"] == first["data"]["mediaId"]).count(), 1);
    assert_eq!(archive_members(&archive).iter().filter(|path| path.starts_with("assets")).count(), registered.len());
}
