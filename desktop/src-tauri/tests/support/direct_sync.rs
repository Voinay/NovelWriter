//! 覆盖原生直接投递和共享已发布版本记录，用隔离目录代替真实用户数据。

use super::*;
#[cfg(windows)]
use novelwriter_studio_lib::files::project_archive::export_ai_canvas_bundle_for_desktop;
use novelwriter_studio_lib::files::project_archive::sync_delivery;

fn data_fixture() -> Workspace {
    #[cfg(windows)]
    {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let parent = fs::canonicalize(std::env::var_os("APPDATA").expect("profile data folder")).unwrap();
        let time = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let path = parent.join(format!("novelwriter-sync-fixture-{}-{time}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir(&path).unwrap();
        Workspace { parent, path }
    }
    #[cfg(not(windows))]
    Workspace::new()
}

fn private_json(path: &Path, value: &Value) {
    write_json(path, value);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
    }
}

fn bound_inbox(workspace: &Workspace, source: &Value) -> (PathBuf, Value) {
    let path = workspace.path.join("AI Canvas NovelWriter");
    fs::create_dir(&path).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let binding = json!({ "lineageId": source["lineageId"], "projectId": "local-ai-canvas-project", "projectName": "既有画布作品" });
    private_json(&path.join("bindings.json"), &json!([binding]));
    (path, binding)
}

fn queued_id(workspace: &Workspace, data: &Workspace, source: &Value) -> String {
    let ticket = sync_delivery::start(&workspace.path, &data.path, SLUG, source["lineageId"].as_str().unwrap(), "local-ai-canvas-project", None).unwrap();
    serde_json::to_value(ticket).unwrap()["requestId"].as_str().unwrap().to_owned()
}

#[test]
fn queues_a_native_revision_without_replacing_the_manual_export() {
    let workspace = Workspace::new();
    let data = data_fixture();
    let nonce = std::env::var("NOVELWRITER_INTEROP_NONCE").unwrap_or_else(|_| "直接同步".to_owned());
    let project = workspace.init_project(&format!("第一版剧本 {nonce}"));
    let archive = workspace.export();
    let first_revision = read_exchange(&archive);
    let (inbox, binding) = bound_inbox(&data, &first_revision);
    let target = sync_delivery::target(&workspace.path, &data.path, SLUG).unwrap().unwrap();
    assert_eq!(serde_json::to_value(target).unwrap(), binding);

    let script = format!("第二版剧本 {nonce}");
    let old_archive = fs::read(&archive).unwrap();
    let assets = archive.with_extension("aicassets");
    let old_assets = fs::read(&assets).unwrap();
    write_script(&project, &script);
    let id = queued_id(&workspace, &data, &first_revision);
    let delivery = inbox.join("deliveries").join(&id);
    let bundled = delivery.join("archive.aicanvas");
    let request: Value = serde_json::from_slice(&fs::read(delivery.join("request.json")).unwrap()).unwrap();
    let bundled_bytes = fs::read(&bundled).unwrap();
    assert_eq!(request, json!({
        "requestId": id, "lineageId": first_revision["lineageId"], "projectId": binding["projectId"],
        "sha256": format!("{:x}", Sha256::digest(&bundled_bytes)), "bytes": bundled_bytes.len()
    }));
    assert_eq!(fs::read_dir(&delivery).unwrap().count(), 2);
    assert_eq!(fs::read(&archive).unwrap(), old_archive);
    assert_eq!(fs::read(&assets).unwrap(), old_assets);
    assert!(sync_delivery::receipt(&data.path, &id).unwrap().is_none());
    let delivered = read_exchange(&bundled);
    assert_followup(&first_revision, &delivered);
    assert_eq!(published_script(&delivered), script);
    println!("AI_CANVAS_INBOX_SCRIPT={}", published_script(&delivered));
    if let Some(out) = std::env::var_os("NOVELWRITER_SYNC_OUT") {
        let out = PathBuf::from(out);
        fs::create_dir_all(&out).unwrap();
        publish_test_fixture(&archive, &out.join("before.aicanvas"));
        publish_test_fixture(&bundled, &out.join("after.aicanvas"));
    }

    for status in ["needsReview", "applied"] {
        let receipt = json!({ "requestId": id, "status": status });
        private_json(&delivery.join("receipt.json"), &receipt);
        assert_eq!(serde_json::to_value(sync_delivery::receipt(&data.path, &id).unwrap()).unwrap(), receipt);
    }
    write_script(&project, "直接投递之后的手动导出版");
    let subsequent = read_exchange(&workspace.export());
    assert_followup(&delivered, &subsequent);
}

#[test]
fn refuses_unbound_or_ambiguous_projects_and_rejects_invalid_ids() {
    let workspace = Workspace::new();
    let data = data_fixture();
    workspace.init_project("作品正文");
    let source = read_exchange(&workspace.export());
    assert!(sync_delivery::target(&workspace.path, &data.path, SLUG).unwrap().is_none());
    let (inbox, binding) = bound_inbox(&data, &source);
    let lineage = source["lineageId"].as_str().unwrap();
    let changed = sync_delivery::start(&workspace.path, &data.path, SLUG, lineage, "different-canvas-project", None).unwrap_err();
    assert!(changed.message.contains("关联已变更"));
    private_json(&inbox.join("bindings.json"), &json!([binding, binding]));
    assert!(sync_delivery::target(&workspace.path, &data.path, SLUG).unwrap().is_none());
    assert_eq!(sync_delivery::start(&workspace.path, &data.path, SLUG, lineage, "local-ai-canvas-project", None).unwrap_err().code, "not_found");
    assert!(!inbox.join("deliveries").exists());
    assert_eq!(sync_delivery::receipt(&data.path, "../outside").unwrap_err().code, "invalid_input");
}

#[test]
fn continues_after_the_unchanged_manual_export_ages_out_of_revision_history() {
    let workspace = Workspace::new();
    let data = data_fixture();
    let project = workspace.init_project("手动首版");
    let archive = workspace.export();
    let original = read_exchange(&archive);
    let (inbox, _) = bound_inbox(&data, &original);
    write_script(&project, "第一次直接投递");
    let id = queued_id(&workspace, &data, &original);
    let mut compacted = read_exchange(&inbox.join("deliveries").join(id).join("archive.aicanvas"));
    // 缩短合法历史，模拟已手动导出的 head 老到只能从裁剪边界引用。
    compacted["revisions"] = json!([head_revision(&compacted)]);
    compacted["ancestors"] = json!([]);
    compacted["historyBoundary"] = json!([original["head"]]);
    write_json(&project.join("state/ai_canvas_export_v4.json"), &compacted);

    let proof = project.join("state/ai_canvas_export_v4.last_manual.sha256.json");
    let known = fs::read(&proof).unwrap();
    fs::remove_file(&proof).unwrap();
    assert!(sync_delivery::target(&workspace.path, &data.path, SLUG).is_err());
    fs::write(&proof, known).unwrap();
    assert!(sync_delivery::target(&workspace.path, &data.path, SLUG).unwrap().is_some());

    let preserved = fs::read(&archive).unwrap();
    let other = Workspace::new();
    other.init_project("其他工作区的同名作品");
    fs::copy(other.export(), &archive).unwrap();
    assert!(sync_delivery::target(&workspace.path, &data.path, SLUG).is_err());
    fs::write(&archive, &preserved).unwrap();

    write_script(&project, "旧手动包过期后的新投递");
    let id = queued_id(&workspace, &data, &original);
    let delivered = read_exchange(&inbox.join("deliveries").join(id).join("archive.aicanvas"));
    assert_followup(&compacted, &delivered);
    assert_eq!(published_script(&delivered), "旧手动包过期后的新投递");
    assert_eq!(fs::read(&archive).unwrap(), preserved);
}

#[cfg(windows)]
#[test]
fn recovers_a_ready_delivery_while_the_previous_journal_could_not_be_replaced() {
    use std::os::windows::fs::OpenOptionsExt;

    let workspace = Workspace::new();
    let data = data_fixture();
    let project = workspace.init_project("准备直接投递的版本");
    let original = read_exchange(&workspace.export());
    let (inbox, _) = bound_inbox(&data, &original);
    let journal = project.join("state/ai_canvas_export_v4.json");
    let blocked_replace = OpenOptions::new().read(true).share_mode(0x01 | 0x02).open(&journal).unwrap();
    write_script(&project, "已投递但等待写入版本记录");
    let first = queued_id(&workspace, &data, &original);
    let first = read_exchange(&inbox.join("deliveries").join(&first).join("archive.aicanvas"));
    assert_followup(&original, &first);
    drop(blocked_replace);
    write_script(&project, "恢复后的后继版本");
    let receipt = export_ai_canvas_bundle_for_desktop(&workspace.path, SLUG, None, Some(&data.path)).unwrap();
    let second = read_exchange(Path::new(&receipt.aicanvas_path));
    assert_followup(&first, &second);
}

#[test]
fn unreadable_chapter_stops_all_exports_before_overwriting_files_or_queuing_delivery() {
    use novelwriter_studio_lib::files::general_export::{export_general_standard_pack, GeneralExportOptions};

    let workspace = Workspace::new();
    let project = workspace.init_project("可用的旧稿");
    let data = data_fixture();
    let archive = workspace.export();
    let source = read_exchange(&archive);
    let (inbox, binding) = bound_inbox(&data, &source);
    let assets = archive.with_extension("aicassets");
    let original = project.join("manuscripts/原文.txt");
    let meta = project.join("project.json");
    let previous = [&archive, &assets, &original, &meta].map(|path| fs::read(path).unwrap());
    fs::write(project.join("chapters/ch_002.md"), [0xff]).unwrap();

    let manual = export_ai_canvas_bundle(&workspace.path, SLUG, None);
    let standard = export_general_standard_pack(&workspace.path, SLUG, GeneralExportOptions::default());
    let sync = sync_delivery::start(
        &workspace.path, &data.path, SLUG, source["lineageId"].as_str().unwrap(),
        binding["projectId"].as_str().unwrap(), None,
    );
    for error in [manual.err(), standard.err(), sync.err()] {
        assert!(error.unwrap().message.contains("第 2 章"));
    }
    assert!(!inbox.join("deliveries").exists());
    assert!(!project.join("exports/standard_pack").exists());
    assert_eq!(previous, [&archive, &assets, &original, &meta].map(|path| fs::read(path).unwrap()));
}
