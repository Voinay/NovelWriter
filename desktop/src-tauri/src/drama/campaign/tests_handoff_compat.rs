//! 生产角色编号双端兼容、同名旧卡/手工字段保护与多文件审批原子回滚离线回归测试。

use super::brief::save_brief_revision;
use super::commit::CommitJournal;
use super::pitches::{approve_pitch, read_current_approval, revoke_approval, seed_working_draft_pitch, update_pitch_draft};
use super::*;
use crate::drama::ip_vault::{list_ip_profiles, save_ip_profile, IpMember, IpProfile};
use crate::drama::normalizer::normalize_styled_assets;
use crate::drama::plan_remap::estimate_blueprint_visual_refs;
use crate::drama::production_guards::{assess_task_overload, detect_multi_form_characters};
use crate::novel::selection_diff::exact_bytes_sha256;
use crate::novel::storage::{atomic_write_json, read_json_opt};
use serde_json::json;
use std::fs;
use std::path::PathBuf;

fn ws_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("nw_compat_{tag}_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(dir.join("projects")).unwrap();
    dir
}

fn seed_ip(ws: &std::path::Path) -> IpProfile {
    save_ip_profile(
        ws,
        IpProfile {
            id: "ip-compat".into(),
            name: "测试双人社".into(),
            members: vec![
                IpMember { id: "m-1".into(), name: "青纸鹤".into(), stage_name: "折纸一号".into(), is_non_human: true, ..Default::default() },
                IpMember { id: "m-2".into(), name: "木铃".into(), stage_name: "木铃 Milo".into(), is_non_human: true, ..Default::default() },
            ],
            ..Default::default()
        },
    )
    .unwrap();
    list_ip_profiles(ws).unwrap().into_iter().find(|p| p.id == "ip-compat").unwrap()
}

fn make_duo_brief(ip: &IpProfile) -> CampaignBrief {
    CampaignBrief {
        identity: BriefIdentity {
            title: "风车节拍".into(),
            project_mode: "ip_story".into(),
            story_type: "holiday_promo".into(),
            primary_ip_id: Some(ip.id.clone()),
            primary_ip_name: Some(ip.name.clone()),
            content_language: "zh-CN".into(),
            ..Default::default()
        },
        summary_prompt: "跨年无对白短片".into(),
        cast_and_rights: vec![
            CastRightEntry { actor_id: Some(ip.members[0].actor_id.clone()), member_id: Some(ip.members[0].id.clone()), role_name: "青纸鹤".into(), cast_mode: "self".into(), non_human: true, ..Default::default() },
            CastRightEntry { actor_id: Some(ip.members[1].actor_id.clone()), member_id: Some(ip.members[1].id.clone()), role_name: "小木马".into(), cast_mode: "role".into(), non_human: true, ..Default::default() },
            CastRightEntry { actor_id: None, member_id: None, role_name: "守夜人".into(), cast_mode: "new_character".into(), non_human: false, ..Default::default() },
        ],
        duration_budget: DurationBudget { duration_mode: None, delivery_target_sec: 45, story_budget_sec: 30, target_story_chars: 500, delivery_kind: "short_story_and_copy".into(), aspect_ratios: vec!["9:16".into()] },
        ..Default::default()
    }
}

#[test]
fn approved_character_ids_use_char_nnn_and_pass_downstream_guards_plus_legacy_compat() {
    let ws = ws_dir("ids");
    let ip = seed_ip(&ws);
    let mut brief = make_duo_brief(&ip);
    brief.adaptation_goal = Some(crate::novel::adaptation_goal::AdaptationGoal::Silent);
    save_brief_revision(&ws, "std_ids", brief, None).unwrap();
    let pack = seed_working_draft_pitch(&ws, "std_ids", Some(1), "风车节拍".into(), "青纸鹤与小木马在雪夜敲鼓。".into(), "文案".into(), String::new(), vec![], 30).unwrap();
    approve_pitch(&ws, "std_ids", 1, "draft-1", "ok", None, &PitchMatchGuard::from_candidate(&pack, &pack.candidates[0])).unwrap();

    let proj = ws.join("projects/std_ids");
    let profile = crate::novel::presets::load_creation_profile(&proj, &serde_json::Value::Null);
    assert_eq!(profile.adaptation_goal, Some(crate::novel::adaptation_goal::AdaptationGoal::Silent));
    let styled_raw = read_json_opt(&proj.join("drama/styled_assets.json")).unwrap();
    let bible = read_json_opt(&proj.join("story_bible.json")).unwrap();
    let styled = normalize_styled_assets(Some(styled_raw), &bible, None);
    let ids: Vec<String> = styled["character_sheets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["asset_id"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(ids, vec!["char-001", "char-002", "char-003"]);

    // 从批准产物取真实 ID 传给下游 plan_remap / production_guards 守卫
    let bp = json!({"expected_asset_ids": [ids[0], ids[1]]});
    let est = estimate_blueprint_visual_refs(&bp);
    assert_eq!(est.raw_image_count, 2);
    assert_eq!(est.char_bases.len(), 2);

    let blk = json!({
        "row_id": "ep1-b1",
        "referenced_assets": [format!("@drama{{{}:base}}", ids[0]), format!("@drama{{{}__outfit-01:alt}}", ids[0])],
        "prompt": format!("subject_definitions: <Subject 1> @drama{{{}}} ; <Subject 2> @drama{{{}__outfit-01}}\ndetailed_description: 两人站在一起。", ids[0], ids[0]),
    });
    let ov = assess_task_overload(&blk, 4, 2, 6);
    assert_eq!(ov["char_count"], 1);
    let mf = detect_multi_form_characters(&blk, 4);
    assert_eq!(mf.len(), 1);

    // 兼容历史已落盘的 char_cast_ 与 char_new_ 编号：下游同样正确识别且重批时不改写冻结引用
    let leg_bp = json!({"expected_asset_ids": ["char_cast_aabbccddeeff", "char_new_112233445566"]});
    let leg_est = estimate_blueprint_visual_refs(&leg_bp);
    assert_eq!(leg_est.char_bases.len(), 2);
    let leg_blk = json!({
        "row_id": "ep1-b2",
        "referenced_assets": ["@drama{char_cast_aabbccddeeff:base}", "@drama{char_cast_aabbccddeeff__outfit-01:alt}"],
        "prompt": "subject_definitions: <Subject 1> @drama{char_cast_aabbccddeeff} ; <Subject 2> @drama{char_cast_aabbccddeeff__outfit-01}\ndetailed_description: 无转形描写。",
    });
    assert_eq!(detect_multi_form_characters(&leg_blk, 4).len(), 1);
    let _ = fs::remove_dir_all(ws);
}

#[test]
fn protects_unbooked_same_name_card_and_preserves_manual_story_bible_fields() {
    let ws = ws_dir("preserve");
    let ip = seed_ip(&ws);
    save_brief_revision(&ws, "manual_keep", make_duo_brief(&ip), None).unwrap();
    let proj = ws.join("projects/manual_keep");
    fs::create_dir_all(proj.join("drama")).unwrap();

    // 1. 预置无选角记录的 char-001 小木马及总纲手工 history / aliases -> 批准必须拦截且零改动
    atomic_write_json(&proj.join("drama/styled_assets.json"), &json!({
        "character_sheets": [{"asset_id": "char-001", "name": "小木马", "role": "手工设定"}],
        "scene_sheets": [], "prop_sheets": []
    })).unwrap();
    atomic_write_json(&proj.join("story_bible.json"), &json!({
        "project_mode": "ip_story",
        "characters": [{"asset_id": "char-001", "name": "小木马", "history": "手工履历", "aliases": ["木马"]}]
    })).unwrap();
    let p1 = seed_working_draft_pitch(&ws, "manual_keep", Some(1), "风车节拍".into(), "正文".into(), "文案".into(), String::new(), vec![], 30).unwrap();
    assert!(approve_pitch(&ws, "manual_keep", 1, "draft-1", "ok", None, &PitchMatchGuard::from_candidate(&p1, &p1.candidates[0])).is_err());
    assert!(!proj.join("chapters/ch_001.md").exists());
    let bible_after = read_json_opt(&proj.join("story_bible.json")).unwrap();
    assert_eq!(bible_after["characters"][0]["history"], "手工履历");
    assert_eq!(bible_after["characters"][0]["aliases"], json!(["木马"]));

    // 2. 已正常绑定的角色在总纲补充手工 history / aliases 后，重复批准必须完整保留手工字段且不重复建卡
    save_brief_revision(&ws, "reapprove_keep", make_duo_brief(&ip), None).unwrap();
    let p2 = seed_working_draft_pitch(&ws, "reapprove_keep", Some(1), "风车节拍".into(), "初版正文。".into(), "文案".into(), String::new(), vec![], 30).unwrap();
    approve_pitch(&ws, "reapprove_keep", 1, "draft-1", "v1", None, &PitchMatchGuard::from_candidate(&p2, &p2.candidates[0])).unwrap();
    let proj2 = ws.join("projects/reapprove_keep");
    let mut b2 = read_json_opt(&proj2.join("story_bible.json")).unwrap();
    b2["characters"][1]["history"] = json!("人工补充背景");
    b2["characters"][1]["aliases"] = json!(["小团子"]);
    atomic_write_json(&proj2.join("story_bible.json"), &b2).unwrap();

    let p2b = update_pitch_draft(&ws, "reapprove_keep", 1, "draft-1", "二版正文。".into(), "文案".into(), &PitchMatchGuard::from_candidate(&p2, &p2.candidates[0])).unwrap();
    let old_ch = fs::read_to_string(proj2.join("chapters/ch_001.md")).unwrap();
    approve_pitch(&ws, "reapprove_keep", 1, "draft-1", "v2", Some(&exact_bytes_sha256(&old_ch)), &PitchMatchGuard::from_candidate(&p2b, &p2b.candidates[0])).unwrap();
    let b2_after = read_json_opt(&proj2.join("story_bible.json")).unwrap();
    assert_eq!(b2_after["characters"].as_array().unwrap().len(), 3);
    assert_eq!(b2_after["characters"][1]["history"], "人工补充背景");
    assert_eq!(b2_after["characters"][1]["aliases"], json!(["小团子"]));
    let _ = fs::remove_dir_all(ws);
}

#[test]
fn broken_styled_assets_or_mid_commit_failure_leaves_zero_partial_writes() {
    let ws = ws_dir("atomic");
    let ip = seed_ip(&ws);

    // Case 1: 零章草稿中 drama/styled_assets.json 损坏 -> 拒绝且不产生 ch_001.md、story_bible.json 或孤立快照
    save_brief_revision(&ws, "zero_broken", make_duo_brief(&ip), None).unwrap();
    let zdir = ws.join("projects/zero_broken");
    fs::create_dir_all(zdir.join("drama")).unwrap();
    atomic_write_json(&zdir.join("drama/styled_assets.json"), &json!({"character_sheets": "broken"})).unwrap();
    let zp = seed_working_draft_pitch(&ws, "zero_broken", Some(1), "T".into(), "正文".into(), "文案".into(), String::new(), vec![], 30).unwrap();
    assert!(approve_pitch(&ws, "zero_broken", 1, "draft-1", "ok", None, &PitchMatchGuard::from_candidate(&zp, &zp.candidates[0])).is_err());
    assert!(!zdir.join("chapters/ch_001.md").exists());
    assert!(!zdir.join("story_bible.json").exists());
    assert!(!zdir.join("state/pitches/approval_current.json").exists());
    assert!(!zdir.join("state/pitches/approvals").exists());

    // Case 2: 已有旧章与旧批准 -> 损坏 styled_assets 后再批二版失败，旧正文与旧批准均原封不动
    save_brief_revision(&ws, "prev_broken", make_duo_brief(&ip), None).unwrap();
    let pdir = ws.join("projects/prev_broken");
    let pp1 = seed_working_draft_pitch(&ws, "prev_broken", Some(1), "T".into(), "第一版旧正文".into(), "文案".into(), String::new(), vec![], 30).unwrap();
    let ap1 = approve_pitch(&ws, "prev_broken", 1, "draft-1", "v1", None, &PitchMatchGuard::from_candidate(&pp1, &pp1.candidates[0])).unwrap();
    let ch_v1 = fs::read_to_string(pdir.join("chapters/ch_001.md")).unwrap();
    let pp2 = update_pitch_draft(&ws, "prev_broken", 1, "draft-1", "第二版新正文".into(), "文案".into(), &PitchMatchGuard::from_candidate(&pp1, &pp1.candidates[0])).unwrap();
    atomic_write_json(&pdir.join("drama/styled_assets.json"), &json!({"character_sheets": "broken"})).unwrap();
    assert!(approve_pitch(&ws, "prev_broken", 1, "draft-1", "v2", Some(&exact_bytes_sha256(&ch_v1)), &PitchMatchGuard::from_candidate(&pp2, &pp2.candidates[0])).is_err());
    assert_eq!(fs::read_to_string(pdir.join("chapters/ch_001.md")).unwrap(), ch_v1);
    assert_eq!(read_current_approval(&pdir).unwrap().approval_id, ap1.approval_id);

    // Case 3: CommitJournal 写入中途失败精确逆序回滚（新建文件被删，已有文件恢复原字节）
    let jdir = ws.join("projects/journal_test");
    fs::create_dir_all(jdir.join("dir_as_file")).unwrap();
    let existing = jdir.join("existing.txt");
    let created = jdir.join("created.txt");
    fs::write(&existing, "ORIGINAL_BYTES").unwrap();
    let mut j = CommitJournal::new();
    j.write_text(&created, "NEW_FILE").unwrap();
    j.write_text(&existing, "OVERWRITTEN").unwrap();
    assert!(j.write_text(&jdir.join("dir_as_file"), "BOOM").is_err());
    assert!(!created.exists());
    assert_eq!(fs::read_to_string(&existing).unwrap(), "ORIGINAL_BYTES");
    let _ = fs::remove_dir_all(ws);
}

#[test]
fn approval_event_log_failure_rolls_back_first_replace_and_revoke() {
    let ws = ws_dir("ev_rollback");
    let ip = seed_ip(&ws);

    // 1. 首次批准时将 approval_events.jsonl 设为目录 -> 整次提交回滚，无正文/无快照/无 currentApproval/状态未变 approved
    save_brief_revision(&ws, "ev_first", make_duo_brief(&ip), None).unwrap();
    let d1 = ws.join("projects/ev_first");
    let p1 = seed_working_draft_pitch(&ws, "ev_first", Some(1), "T".into(), "首次正文".into(), "文案".into(), String::new(), vec![], 30).unwrap();
    fs::create_dir_all(d1.join("state/pitches/approval_events.jsonl")).unwrap();
    assert!(approve_pitch(&ws, "ev_first", 1, "draft-1", "v1", None, &PitchMatchGuard::from_candidate(&p1, &p1.candidates[0])).is_err());
    assert!(!d1.join("chapters/ch_001.md").exists());
    assert!(read_current_approval(&d1).is_none());
    assert_ne!(read_json_opt(&d1.join("project.json")).unwrap()["workflow_state"], "approved");
    let approvals_empty = fs::read_dir(d1.join("state/pitches/approvals")).ok().map(|it| it.count()).unwrap_or(0);
    assert_eq!(approvals_empty, 0);

    // 2. 替换批准（rev 1 -> rev 2）写事件日志失败 -> 完整回滚回 rev 1（正文摘要、批准指针、project.json 全保持 rev 1）
    save_brief_revision(&ws, "ev_replace", make_duo_brief(&ip), None).unwrap();
    let d2 = ws.join("projects/ev_replace");
    let p2a = seed_working_draft_pitch(&ws, "ev_replace", Some(1), "T".into(), "第一版原稿".into(), "文案".into(), String::new(), vec![], 30).unwrap();
    let ap1 = approve_pitch(&ws, "ev_replace", 1, "draft-1", "v1", None, &PitchMatchGuard::from_candidate(&p2a, &p2a.candidates[0])).unwrap();
    let ch_v1 = fs::read_to_string(d2.join("chapters/ch_001.md")).unwrap();
    let p2b = update_pitch_draft(&ws, "ev_replace", 1, "draft-1", "第二版修订稿".into(), "文案".into(), &PitchMatchGuard::from_candidate(&p2a, &p2a.candidates[0])).unwrap();
    fs::remove_file(d2.join("state/pitches/approval_events.jsonl")).unwrap();
    fs::create_dir_all(d2.join("state/pitches/approval_events.jsonl")).unwrap();
    assert!(approve_pitch(&ws, "ev_replace", 1, "draft-1", "v2", Some(&exact_bytes_sha256(&ch_v1)), &PitchMatchGuard::from_candidate(&p2b, &p2b.candidates[0])).is_err());
    assert_eq!(fs::read_to_string(d2.join("chapters/ch_001.md")).unwrap(), ch_v1);
    let cur2 = read_current_approval(&d2).unwrap();
    assert_eq!(cur2.approval_id, ap1.approval_id);
    assert_eq!(cur2.candidate_rev, 1);

    // 3. 撤回批准写事件日志失败 -> 完整回滚（approval_current 保持 revoked=false，project.json 保持 approved）
    assert!(revoke_approval(&ws, "ev_replace", "撤回测试").is_err());
    let cur_after_rev = read_current_approval(&d2).unwrap();
    assert!(!cur_after_rev.revoked);
    assert_eq!(read_json_opt(&d2.join("project.json")).unwrap()["workflow_state"], "approved");

    // 4. 撤回批准时 project.json 已损坏 -> 先读后写拦截，approval_current.json 与事件日志逐字节不变
    save_brief_revision(&ws, "ev_corrupt_meta", make_duo_brief(&ip), None).unwrap();
    let d3 = ws.join("projects/ev_corrupt_meta");
    let p3 = seed_working_draft_pitch(&ws, "ev_corrupt_meta", Some(1), "T".into(), "原稿".into(), "文案".into(), String::new(), vec![], 30).unwrap();
    approve_pitch(&ws, "ev_corrupt_meta", 1, "draft-1", "v1", None, &PitchMatchGuard::from_candidate(&p3, &p3.candidates[0])).unwrap();
    let before_ap_bytes = fs::read(d3.join("state/pitches/approval_current.json")).unwrap();
    let before_ev_bytes = fs::read(d3.join("state/pitches/approval_events.jsonl")).unwrap();
    fs::write(d3.join("project.json"), "{corrupted_json").unwrap();
    assert!(revoke_approval(&ws, "ev_corrupt_meta", "撤回").is_err());
    assert_eq!(fs::read(d3.join("state/pitches/approval_current.json")).unwrap(), before_ap_bytes);
    assert_eq!(fs::read(d3.join("state/pitches/approval_events.jsonl")).unwrap(), before_ev_bytes);
    let _ = fs::remove_dir_all(ws);
}
