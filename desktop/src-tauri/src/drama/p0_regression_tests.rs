//! P0 阶段离线回归验收测试（覆盖 0.1 父集与入口、0.2 锁稿防补写与实际 `.aicanvas` 包解析、0.3 时长上限与后期状态、0.4 写盘/定妆不吞错）。

use flate2::read::GzDecoder;
use serde_json::{json, Value};
use std::fs;
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use tar::Archive;

use crate::drama::episode_context::{resolve_effective_clip_ceiling, resolve_parent_context};
use crate::drama::episode_verifier::finalize_episode_compile_status;
use crate::drama::shotlist_compiler::ScriptCompileConfig;
use crate::drama::video_prompt_adapter::resolve_video_model_spec;
use crate::files::archive_nodes::AiCanvasExportOptions;
use crate::files::archive_video_refs::enrich_video_block_prompt;
use crate::files::project_archive::export_ai_canvas_bundle;

fn tmp_root(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("nw_p0_{tag}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn p0_1_parent_episode_never_jumps_across_skipped_chapters_or_leaks_next() {
    let root = tmp_root("parent");
    let proj = root.join("projects/demo");
    fs::create_dir_all(proj.join("chapters")).unwrap();
    fs::write(proj.join("chapters/ch_001.md"), "第1章：主角在车站买票。").unwrap();
    fs::write(proj.join("chapters/ch_002.md"), "第2章尾段：雨停后他走进旧修理厂。").unwrap();
    fs::write(proj.join("chapters/ch_003.md"), "第3章：修理厂内发现暗门。").unwrap();
    fs::write(proj.join("chapters/ch_004.md"), "第4章绝密剧透：真正幕后黑手是馆长。").unwrap();

    let ep1 = json!({
        "episode_num": 1,
        "video_15s_blocks": [{
            "prompt": "subject_definitions: <Subject 1> is @drama{char-001:甲}.\ndetailed_description: [Shot 1] Train station.",
            "exit_state": {"characters": ["甲仍在车站候车厅"]},
            "camera_shots": [{"frame": "车站候车厅检票口"}]
        }]
    });
    // 选集 1, 3：编译第 3 集时当前批只有 ep1，绝对不能把 ep1 当成 ep3 的父集
    let ctx_1_3 = resolve_parent_context(&proj, 3, std::slice::from_ref(&ep1), &[]);
    assert!(ctx_1_3.contains("旧修理厂"), "应读取第 2 章只读原文: {ctx_1_3}");
    assert!(!ctx_1_3.contains("车站候车厅"), "跳集 1,3 绝不可串入第 1 集末态");
    assert!(!ctx_1_3.contains("幕后黑手"), "默认绝不泄露下一章秘密");

    // 选集 3, 1：同样只查第 2 章，与顺序无关
    let ctx_3_1 = resolve_parent_context(&proj, 3, &[], &[]);
    assert_eq!(ctx_1_3, ctx_3_1);

    // 若 EP2 已存在，则使用 EP2 的 exit_state 与末镜，而非 H3 头部 subject_definitions
    let ep2 = json!({
        "episode_num": 2,
        "video_15s_blocks": [{
            "prompt": "subject_definitions: <Subject 1> is @drama{char-001:甲}.\ndetailed_description: [Shot 1] Garage.",
            "exit_state": {"characters": ["甲站在旧修理厂铁门前"]},
            "camera_shots": [{"frame": "铁门半掩露出扳手"}]
        }]
    });
    let ctx_with_ep2 = resolve_parent_context(&proj, 3, &[], &[ep1, ep2]);
    assert!(ctx_with_ep2.contains("旧修理厂铁门前") && ctx_with_ep2.contains("铁门半掩露出扳手"));
    assert!(!ctx_with_ep2.contains("subject_definitions"));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn p0_2_locked_export_never_injects_refs_and_marks_unadapted_dialect_in_real_archive() {
    let root = tmp_root("export");
    let proj = root.join("projects/demo");
    fs::create_dir_all(proj.join("chapters")).unwrap();
    fs::create_dir_all(proj.join("drama")).unwrap();
    fs::write(proj.join("chapters/ch_001.md"), "# 第1章\n甲站在雨巷里说话。").unwrap();
    fs::write(proj.join("story_bible.json"), json!({"series_title": "锁稿导出测试"}).to_string()).unwrap();

    let styled = json!({
        "character_sheets": [
            {"asset_id": "char-001", "name": "甲"},
            {"asset_id": "char-002", "name": "禁入人"}
        ],
        "scene_sheets": [
            {"asset_id": "scene-001", "name": "雨巷"},
            {"asset_id": "scene-002", "name": "错景客厅"}
        ],
        "prop_sheets": [{"asset_id": "prop-001", "name": "铁钥匙"}]
    });
    fs::write(proj.join("drama/styled_assets.json"), styled.to_string()).unwrap();
    let locked_prompt = "subject_definitions: <Subject 1> is @drama{char-001:甲}; <Subject 2> is @drama{scene-001:雨巷}.\nsummary: [reference generation] 甲 walks.\nretention_analysis: <Subject 1> keep face.\ndetailed_description:\n[Shot 1] <Subject 1> mentions 禁入人 and 铁钥匙 inside 错景客厅.\noverall_soundscape: rain.\nnon_diegetic_music: N/A";
    let pack = json!({
        "schema_version": "nw-drama-pack/2.0",
        "episodes": [{
            "episode_num": 1,
            "episode_id": "ep-001",
            "title": "第1集",
            "compile_status": "completed",
            "director_version": "screenplay/1",
            "target_video_model": "minimax_h3",
            "episode_script": "甲：走吧。",
            "video_15s_blocks": [{
                "block_index": 1,
                "row_id": "shot-ep01-01",
                "director_version": "screenplay/1",
                "prompt_dialect": "minimax_h3",
                "generation_duration_sec": 6,
                "target_duration_sec": 6.0,
                "continuity_mode": "continue_tail",
                "forbid_entities": ["char-002", "禁入人"],
                "entry_scene_ids": ["scene-001"],
                "referenced_assets": ["@drama{char-001:甲}", "@drama{scene-001:雨巷}"],
                "camera_shots": [{"shot_id": 1, "start_ms": 0, "duration_ms": 6000, "visible": ["甲"]}],
                "dialogue_lines": [{"speaker": "甲", "line": "走吧。"}],
                "prompt": locked_prompt,
                "prompt_variants": {"minimax_h3": locked_prompt}
            }]
        }]
    });
    fs::write(proj.join("drama/drama_pack.json"), pack.to_string()).unwrap();

    // 1. 直接验证 enrich 对锁稿零改写
    let untouched = enrich_video_block_prompt(
        locked_prompt,
        &pack["episodes"][0]["video_15s_blocks"][0],
        &json!({
            "characters": [{"id": "char-001", "name": "甲", "voiceClips": [{"id": "clip-1", "relativePath": "a.mp3"}]},
                           {"id": "char-002", "name": "禁入人"}],
            "scenes": [{"id": "scene-002", "name": "错景客厅"}],
            "props": [{"id": "prop-001", "name": "铁钥匙"}]
        }),
        &styled,
        resolve_video_model_spec("minimax_h3"),
    );
    assert_eq!(untouched, locked_prompt);

    // 2. 导出真实 `.aicanvas`（匹配方言 minimax_h3）确认锁稿保留 ai-video 且零补写
    let ok_receipt = export_ai_canvas_bundle(&root, "demo", None).unwrap();
    let mut matched_vid = None;
    for entry in Archive::new(GzDecoder::new(fs::File::open(&ok_receipt.aicanvas_path).unwrap())).entries().unwrap() {
        let mut e = entry.unwrap();
        if e.path().unwrap().to_string_lossy().ends_with(".json") {
            let mut s = String::new();
            let _ = e.read_to_string(&mut s);
            if let Ok(v) = serde_json::from_str::<Value>(&s) {
                for ent in v.pointer("/revisions/0/snapshot/entities").and_then(Value::as_array).into_iter().flatten() {
                    if ent["kind"] == "node" && ent.pointer("/data/type") == Some(&json!("ai-video")) { matched_vid = Some(ent["data"].clone()); }
                }
            }
        }
    }
    let mvid = matched_vid.expect("匹配方言应导出 ai-video 节点");
    assert_eq!(mvid.get("data").unwrap_or(&mvid).get("prompt").and_then(Value::as_str), Some(locked_prompt));

    // 3. 导出真实 `.aicanvas`（请求缺失的 seedance_2_0 方言）确认绝不导出 ai-video，仅导出非生成 source-text 编辑稿与分镜行标注
    let opts = AiCanvasExportOptions { target_video_prompt_dialect: "seedance_2_0".into(), ..Default::default() };
    let receipt = export_ai_canvas_bundle(&root, "demo", Some(opts)).unwrap();
    let gz = fs::File::open(&receipt.aicanvas_path).unwrap();
    let mut ar = Archive::new(GzDecoder::new(gz));
    let mut found_vid = None;
    let mut found_draft_text = None;
    let mut found_row = None;
    for entry in ar.entries().unwrap() {
        let mut e = entry.unwrap();
        if e.path().unwrap().to_string_lossy().ends_with(".json") {
            let mut s = String::new();
            let _ = e.read_to_string(&mut s);
            if let Ok(v) = serde_json::from_str::<Value>(&s) {
                for ent in v.pointer("/revisions/0/snapshot/entities").and_then(Value::as_array).into_iter().flatten() {
                    if ent["kind"] == "node" && ent.pointer("/data/type") == Some(&json!("ai-video")) { found_vid = Some(ent["data"].clone()); }
                    if ent["kind"] == "node" && ent.pointer("/data/type") == Some(&json!("source-text"))
                        && ent.pointer("/data/data/label").and_then(Value::as_str).is_some_and(|l| l.contains("待适配:seedance_2_0")) {
                        found_draft_text = Some(ent["data"].clone());
                    }
                    if ent["kind"] == "shot" { found_row = Some(ent["data"].clone()); }
                }
            }
        }
    }
    assert!(found_vid.is_none(), "缺失目标方言绝不可导出 ai-video 生成节点");
    let draft_txt = found_draft_text.expect("缺失目标方言应导出非生成 source-text 编辑稿节点");
    let out_text = draft_txt.pointer("/data/output").and_then(Value::as_str).unwrap_or("");
    assert!(out_text.contains(locked_prompt) && !out_text.contains("Additional visual references"));
    let row = found_row.expect("包内应包含 shot 实体");
    let note = row.get("note").and_then(Value::as_str).unwrap_or_else(|| panic!("shot 缺少 note: {row}"));
    assert!(note.contains("待适配目标方言:seedance_2_0"));
    assert!(!row.get("content").and_then(Value::as_str).unwrap_or("").contains("Additional visual references"));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn p0_3_and_p0_4_effective_clip_ceiling_and_readonly_draft_write_failure() {
    let cfg = ScriptCompileConfig { block_duration_sec: 45, target_video_model: "happywan".into(), ..Default::default() };
    let (eff, note) = resolve_effective_clip_ceiling(&cfg, resolve_video_model_spec("happywan"));
    assert_eq!(eff, 15);
    assert!(note.unwrap().contains("45s"));

    // 0.3 后期接管口径：needs_review / technical_render_ready=false 仅允许消费已有素材，不授予生成权限；blocked 拒绝
    let post_root = tmp_root("post_gate");
    let post_proj = post_root.join("projects/post_demo");
    fs::create_dir_all(post_proj.join("chapters")).unwrap();
    fs::create_dir_all(post_proj.join("drama")).unwrap();
    fs::write(post_proj.join("chapters/ch_001.md"), "# 第1章\n甲走进房间。").unwrap();
    fs::write(post_proj.join("story_bible.json"), json!({"series_title": "后期状态测试"}).to_string()).unwrap();
    fs::write(post_proj.join("drama/styled_assets.json"), json!({"character_sheets":[],"scene_sheets":[],"prop_sheets":[]}).to_string()).unwrap();
    let make_pack = |gate: &str, tech_ready: bool| json!({
        "schema_version": "nw-drama-pack/2.0",
        "episodes": [{
            "episode_num": 1, "episode_id": "ep-001", "title": "第1集",
            "compile_status": "completed", "quality_gate_status": gate,
            "technical_render_ready": tech_ready,
            "video_15s_blocks": [{"block_index": 1, "generation_duration_sec": 6, "prompt": "test"}]
        }]
    });
    fs::write(post_proj.join("drama/drama_pack.json"), make_pack("needs_review", false).to_string()).unwrap();
    let post_opts = AiCanvasExportOptions {
        post_mode: crate::files::post::Mode::Director,
        post_episode: 1,
        ..Default::default()
    };
    let rec = export_ai_canvas_bundle(&post_root, "post_demo", Some(post_opts.clone())).unwrap();
    let post_val = serde_json::to_value(rec.post.expect("应返回后期摘要")).unwrap();
    assert_eq!(post_val["mediaConsumptionOnly"], json!(true));
    assert_eq!(post_val["generationPermitted"], json!(false));

    fs::write(post_proj.join("drama/drama_pack.json"), make_pack("blocked", false).to_string()).unwrap();
    assert!(export_ai_canvas_bundle(&post_root, "post_demo", Some(post_opts)).is_err(), "历史 blocked 稿件应拒绝自动后期");
    let _ = fs::remove_dir_all(&post_root);

    // 0.4 模拟目录不可写，确认不假报“已保存草稿”且不破坏原稳定稿
    let root = tmp_root("ro");
    let proj = root.join("projects/ro_demo");
    let drama = proj.join("drama");
    fs::create_dir_all(&drama).unwrap();
    let stable = drama.join("drama_pack.json");
    fs::write(&stable, r#"{"stable":true}"#).unwrap();
    fs::set_permissions(&drama, fs::Permissions::from_mode(0o555)).unwrap();

    let mut ep = json!({"episode_num": 1});
    let err = finalize_episode_compile_status(
        &mut ep, &proj, 1, false, true, &["终审未完成".into()], &json!({})
    ).unwrap_err();
    fs::set_permissions(&drama, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(err.message.contains("草稿写盘失败") && !err.message.contains("已保存草稿至"), "不应假报成功: {}", err.message);
    assert_eq!(fs::read_to_string(&stable).unwrap(), r#"{"stable":true}"#);
    let _ = fs::remove_dir_all(&root);
}
