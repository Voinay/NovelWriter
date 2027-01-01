//! Codex 一二轮独立复验全量回归套件：所见即所批、冻结交付、手改/删批准门禁、实时授权与选稿工作流。

use super::brief::save_brief_revision;
use super::delivery::{build_traceable_delivery_at, confirm_campaign_publish_at, list_ip_campaign_events};
use super::pitches::{
    approve_pitch, revoke_approval, seed_working_draft_pitch, store_pitch_pack_for_brief, update_pitch_draft,
};
use super::prompt::{build_sanitized_creative_prompt, build_structured_creative_intent};
use super::*;
use crate::drama::ip_story::LaunchIpStoryInput;
use crate::drama::ip_story_draft::{prepare_ip_story_draft, write_ip_run_state};
use crate::drama::ip_vault::{save_ip_profile, IpMember, IpProfile};
use crate::novel::rewriter::list_chapter_revisions;
use crate::novel::selection_diff::exact_bytes_sha256;
use crate::novel::storage::{atomic_write_json, atomic_write_text, read_json_opt};
use crate::novel::workspace_descriptor::{describe_workspace, ensure_workspace_action};
use serde_json::json;
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

fn ws_tmp(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("nw_guard_{tag}_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(dir.join("projects")).unwrap();
    save_ip_profile(&dir, IpProfile {
        id: "ip-1".into(),
        name: "青纸鹤宇宙".into(),
        members: vec![IpMember {
            id: "m-blue".into(),
            name: "青纸鹤".into(),
            appearance: "青色折纸鹤".into(),
            is_non_human: true,
            ..Default::default()
        }],
        ..Default::default()
    }).unwrap();
    dir
}

fn make_brief(mode: &str, delivery_kind: &str) -> CampaignBrief {
    CampaignBrief {
        identity: BriefIdentity {
            title: "测试活动".into(),
            project_mode: mode.into(),
            story_type: if delivery_kind == "copy_only" { "copy_only".into() } else { "holiday_promo".into() },
            primary_ip_id: Some("ip-1".into()),
            primary_ip_name: Some("青纸鹤宇宙".into()),
            owner_reviewer: "内部审核员-张三-13800001111".into(),
            content_language: "zh-CN".into(),
            ..Default::default()
        },
        summary_prompt: "12月31日青纸鹤敲起小鼓，新搭档转动风车。".into(),
        locked_story_facts: vec!["12月31日".into(), "两位非人角色".into()],
        lasting_requirements: vec!["暖冬夜光".into(), "保留自然铜铃声".into()],
        cast_and_rights: vec![CastRightEntry {
            actor_id: None,
            member_id: Some("m-blue".into()),
            role_name: "青纸鹤".into(),
            cast_mode: "self".into(),
            non_human: true,
            portrait_authorized: true,
            voice_authorized: true,
            channel_authorized: true,
            exclusivity_note: "私密排他条款".into(),
            valid_until: Some("2027-12-31".into()),
            revoked: false,
        }],
        sound: SoundConstraint { no_dialogue: true, no_character_voice: true, ..Default::default() },
        duration_budget: DurationBudget { duration_mode: None,
            delivery_target_sec: 45,
            story_budget_sec: 30,
            target_story_chars: 500,
            delivery_kind: delivery_kind.into(),
            aspect_ratios: vec!["9:16".into()],
        },
        ..Default::default()
    }
}

fn cands(s2: &str, c2: &str) -> Vec<PitchCandidate> {
    [("p1", "案一", "正文一", "文案一"), ("p2", "案二", s2, c2), ("p3", "案三", "正文三", "文案三")]
        .into_iter()
        .map(|(id, t, s, c)| PitchCandidate {
            pitch_id: id.into(), angle: id.into(), working_title: t.into(),
            story_draft: s.into(), promo_copy: c.into(), estimated_sec: 28, ..Default::default()
        })
        .collect()
}

fn guard_of(pack: &PitchPack, id: &str) -> PitchMatchGuard {
    let c = pack.candidates.iter().find(|x| x.pitch_id == id).unwrap();
    PitchMatchGuard::from_candidate(pack, c)
}

#[test]
fn stale_window_cannot_approve_new_batch_or_edited_candidate() {
    let ws = ws_tmp("stale_win");
    let rev1 = save_brief_revision(&ws, "multi_win", make_brief("ip_story", "short_story_and_copy"), None).unwrap();
    let proj = ws.join("projects/multi_win");

    // 1. 窗口 A 看到批次 A 的 p2；窗口 B 生成新批次 B 并复用 p2 -> 窗口 A 点批准/改稿必须全部拦截
    let pack_a = store_pitch_pack_for_brief(&proj, &rev1, cands("BATCH_A", "COPY_A"), "mock").unwrap();
    let stale_guard_a = guard_of(&pack_a, "p2");
    let pack_b = store_pitch_pack_for_brief(&proj, &rev1, cands("BATCH_B", "COPY_B"), "mock").unwrap();
    assert_ne!(pack_a.batch_id, pack_b.batch_id);
    assert!(approve_pitch(&ws, "multi_win", 1, "p2", "旧窗口误点", None, &stale_guard_a).is_err());
    assert!(update_pitch_draft(&ws, "multi_win", 1, "p2", "覆盖B".into(), "C".into(), &stale_guard_a).is_err());

    // 2. 同批次 B 同 pitch_id，但已被另一窗口修稿 -> 持旧 rev/sha 的窗口点批准或改稿必须拦截
    let stale_guard_b = guard_of(&pack_b, "p2");
    let pack_b2 = update_pitch_draft(&ws, "multi_win", 1, "p2", "BATCH_B_EDITED".into(), "COPY_B".into(), &stale_guard_b).unwrap();
    assert!(approve_pitch(&ws, "multi_win", 1, "p2", "旧修订误点", None, &stale_guard_b).is_err());
    assert!(update_pitch_draft(&ws, "multi_win", 1, "p2", "旧修订覆写".into(), "C".into(), &stale_guard_b).is_err());
    // 刷新持有最新 guard 后单步正常批准
    let ap = approve_pitch(&ws, "multi_win", 1, "p2", "最新核对通过", None, &guard_of(&pack_b2, "p2")).unwrap();
    assert_eq!(ap.batch_id, pack_b2.batch_id);
    assert_eq!(ap.candidate_rev, 2);
    let _ = fs::remove_dir_all(ws);
}

#[test]
fn post_approval_edit_or_missing_approval_blocks_compile_audiobook_export_while_keeping_edit() {
    let ws = ws_tmp("source_gate");
    let rev1 = save_brief_revision(&ws, "gate_live", make_brief("ip_story", "short_story_and_copy"), None).unwrap();
    let proj = ws.join("projects/gate_live");
    let pack = store_pitch_pack_for_brief(&proj, &rev1, cands("已批准正文", "已批准文案"), "mock").unwrap();
    approve_pitch(&ws, "gate_live", 1, "p2", "ok", None, &guard_of(&pack, "p2")).unwrap();
    assert!(ensure_workspace_action(&proj, "compile_drama").is_ok());
    assert!(ensure_workspace_action(&proj, "audiobook").is_ok());
    assert!(ensure_workspace_action(&proj, "export").is_ok());

    // 1. 批准后手改 chapters/ch_001.md -> 保留编辑权限，但阻断 compile_drama / audiobook / export / deliver
    atomic_write_text(&proj.join("chapters/ch_001.md"), "# 案二\n\n手改未重新批准的正文\n").unwrap();
    let wd_edit = describe_workspace(&proj, &read_json_opt(&proj.join("project.json")).unwrap(), &read_json_opt(&proj.join("story_bible.json")).unwrap(), 1);
    assert_eq!(wd_edit.workflow_status, "source_edited_unapproved");
    assert_eq!(wd_edit.source_kind, "edited_unapproved");
    assert!(wd_edit.approval_stale);
    assert!(ensure_workspace_action(&proj, "edit_chapters").is_ok());
    assert!(ensure_workspace_action(&proj, "polish_selection").is_ok());
    assert!(ensure_workspace_action(&proj, "compile_drama").is_err());
    assert!(ensure_workspace_action(&proj, "audiobook").is_err());
    assert!(ensure_workspace_action(&proj, "export").is_err());
    assert!(ensure_workspace_action(&proj, "deliver").is_err());

    // 2. 移走 approval_current.json（project.json 残留旧元数据）-> 同样阻断三项生产入口
    fs::remove_file(proj.join("state/pitches/approval_current.json")).unwrap();
    let wd_miss = describe_workspace(&proj, &read_json_opt(&proj.join("project.json")).unwrap(), &read_json_opt(&proj.join("story_bible.json")).unwrap(), 1);
    assert_eq!(wd_miss.workflow_status, "approval_missing");
    assert!(ensure_workspace_action(&proj, "compile_drama").is_err());
    assert!(ensure_workspace_action(&proj, "audiobook").is_err());
    assert!(ensure_workspace_action(&proj, "export").is_err());

    // 3. 负对照：普通连载小说与无 Brief 的旧 IP 仍可正常走下游门禁
    let serial = ws.join("projects/plain_serial");
    fs::create_dir_all(serial.join("chapters")).unwrap();
    atomic_write_json(&serial.join("project.json"), &json!({"slug":"plain_serial"})).unwrap();
    atomic_write_text(&serial.join("chapters/ch_001.md"), "连载第一章").unwrap();
    assert!(ensure_workspace_action(&serial, "compile_drama").is_ok());
    let legacy_ip = ws.join("projects/legacy_no_brief");
    fs::create_dir_all(legacy_ip.join("chapters")).unwrap();
    atomic_write_json(&legacy_ip.join("project.json"), &json!({"slug":"legacy_no_brief","project_mode":"ip_story","ip_id":"ip-1"})).unwrap();
    atomic_write_json(&legacy_ip.join("story_bible.json"), &json!({"project_mode":"ip_story","ip_id":"ip-1"})).unwrap();
    atomic_write_text(&legacy_ip.join("chapters/ch_001.md"), "旧IP正文").unwrap();
    assert!(ensure_workspace_action(&legacy_ip, "compile_drama").is_ok());
    let _ = fs::remove_dir_all(ws);
}

#[test]
fn frozen_approval_blocks_unapproved_edit_batch_reuse_empty_and_preserves_history() {
    let ws = ws_tmp("frozen");
    let rev1 = save_brief_revision(&ws, "case_a", make_brief("ip_story", "short_story_and_copy"), None).unwrap();
    let proj = ws.join("projects/case_a");
    let pack1 = store_pitch_pack_for_brief(&proj, &rev1, cands("ORIGINAL", "COPY_ORIG"), "mock").unwrap();

    // 1. 批准 p2 后再修改 p2 草稿 -> 导出仍严格为 ORIGINAL，绝非 UNAPPROVED
    let ap1 = approve_pitch(&ws, "case_a", 1, "p2", "首版拍板", None, &guard_of(&pack1, "p2")).unwrap();
    let _ = update_pitch_draft(&ws, "case_a", 1, "p2", "UNAPPROVED".into(), "UNAPPROVED_COPY".into(), &guard_of(&pack1, "p2")).unwrap();
    let m1 = build_traceable_delivery_at(&ws, "case_a", "release_export", "渠道A", "2026-12-26").unwrap();
    let story_text = fs::read_to_string(proj.join(&m1.files.iter().find(|f| f.role == "story").unwrap().rel_path)).unwrap();
    assert!(story_text.contains("ORIGINAL") && !story_text.contains("UNAPPROVED") && m1.release_status == "exported");
    assert_eq!(list_ip_campaign_events(&ws, "ip-1").unwrap().len(), 0);

    // 2. 重跑批次复用 p2 -> 仍严格交付原冻结快照 ORIGINAL，绝非 CHANGED_BATCH
    let pack2 = store_pitch_pack_for_brief(&proj, &rev1, cands("CHANGED_BATCH", "CHANGED_COPY"), "mock").unwrap();
    let m2 = build_traceable_delivery_at(&ws, "case_a", "release_export", "渠道A", "2026-12-26").unwrap();
    let story_text2 = fs::read_to_string(proj.join(&m2.files.iter().find(|f| f.role == "story").unwrap().rel_path)).unwrap();
    assert!(story_text2.contains("ORIGINAL") && !story_text2.contains("CHANGED_BATCH"));

    // 3. 改批 p3 时必须显式传入旧 ch_001.md 摘要确认，且保留 ap1 不可变文件与备份
    assert!(approve_pitch(&ws, "case_a", 1, "p3", "改选p3", None, &guard_of(&pack2, "p3")).is_err());
    let old_ch = fs::read_to_string(proj.join("chapters/ch_001.md")).unwrap();
    let ap2 = approve_pitch(&ws, "case_a", 1, "p3", "改选p3", Some(&exact_bytes_sha256(&old_ch)), &guard_of(&pack2, "p3")).unwrap();
    assert_ne!(ap1.approval_id, ap2.approval_id);
    assert!(proj.join(format!("state/pitches/approvals/{}.json", ap1.approval_id)).is_file());
    assert!(proj.join(format!("state/pitches/approvals/{}.json", ap2.approval_id)).is_file());
    assert_eq!(list_chapter_revisions(&ws, "case_a", 1).unwrap().len(), 1);
    assert_eq!(fs::read_to_string(proj.join("state/pitches/approval_events.jsonl")).unwrap().lines().count(), 2);

    // 4. 清空正文与文案后禁止批准
    let pack3 = update_pitch_draft(&ws, "case_a", 1, "p1", String::new(), String::new(), &guard_of(&pack2, "p1")).unwrap();
    assert!(approve_pitch(&ws, "case_a", 1, "p1", "空稿", None, &guard_of(&pack3, "p1")).is_err());

    // 5. copy_only：批准后改 promo_copy 不污染交付，且必露卖点不能由 story_draft 冒充
    let mut cp = make_brief("commercial_campaign", "copy_only");
    cp.commercial = Some(CommercialTerms {
        mandatory_claims: vec![ClaimItem { requirement_id: "R1".into(), text: "0糖配方".into(), verbatim: true, proof_note: "检验#1".into() }],
        ..Default::default()
    });
    let cp_r1 = save_brief_revision(&ws, "case_copy", cp, None).unwrap();
    let cp_dir = ws.join("projects/case_copy");
    let cp_pack1 = store_pitch_pack_for_brief(&cp_dir, &cp_r1, cands("故事里写了0糖配方", "文案缺卖点"), "mock").unwrap();
    assert!(approve_pitch(&ws, "case_copy", 1, "p2", "", None, &guard_of(&cp_pack1, "p2")).is_err());
    let cp_pack2 = update_pitch_draft(&ws, "case_copy", 1, "p2", String::new(), "APPROVED COPY 0糖配方".into(), &guard_of(&cp_pack1, "p2")).unwrap();
    approve_pitch(&ws, "case_copy", 1, "p2", "定稿", None, &guard_of(&cp_pack2, "p2")).unwrap();
    let _ = update_pitch_draft(&ws, "case_copy", 1, "p2", String::new(), "UNAPPROVED COPY 0糖配方".into(), &guard_of(&cp_pack2, "p2")).unwrap();
    let cm = build_traceable_delivery_at(&ws, "case_copy", "release_export", "小红书", "2026-12-26").unwrap();
    let copy_txt = fs::read_to_string(cp_dir.join(&cm.files.iter().find(|f| f.role == "promo_copy").unwrap().rel_path)).unwrap();
    assert!(copy_txt.contains("APPROVED COPY") && !copy_txt.contains("UNAPPROVED COPY"));
    let _ = fs::remove_dir_all(ws);
}

#[test]
fn rights_working_draft_import_publish_separation_and_sanitization() {
    let ws = ws_tmp("rights_draft");
    // A. 零费用导入已有选稿（未授权状态仅允内审，禁止正式外发，无需重抽三案）
    let mut b_draft = make_brief("ip_story", "short_story_and_copy");
    b_draft.cast_and_rights[0].channel_authorized = false;
    b_draft.cast_and_rights[0].portrait_authorized = false;
    b_draft.cast_and_rights[0].voice_authorized = false;
    save_brief_revision(&ws, "drum_festival", b_draft, None).unwrap();
    let wp = seed_working_draft_pitch(
        &ws, "drum_festival", Some(1), "风车节拍".into(),
        "场景1：冬夜风车停转。场景2：青纸鹤敲响小鼓。场景3：新搭档主动转动风车。".into(),
        "新年搭档，风车节拍。".into(), "历史试读卡选稿".into(), vec!["三段原场景".into()], 30,
    ).unwrap();
    assert_eq!(wp.candidates.len(), 1);
    assert!(!ws.join("projects/drum_festival/chapters/ch_001.md").exists());
    approve_pitch(&ws, "drum_festival", 1, "draft-1", "确认沿用已有选稿", None, &guard_of(&wp, "draft-1")).unwrap();
    assert!(build_traceable_delivery_at(&ws, "drum_festival", "release_export", "抖音", "2026-12-26").is_err());
    let rev_m = build_traceable_delivery_at(&ws, "drum_festival", "internal_review", "内审", "2026-12-26").unwrap();
    assert_eq!(rev_m.release_status, "internal_review");
    assert!(confirm_campaign_publish_at(&ws, "drum_festival", &rev_m.delivery_id, None, "2026-12-26").is_err());

    // B. 过期授权拦阻 + 有效授权 exported/published 幂等分离
    let mut b_exp = make_brief("commercial_campaign", "short_story_and_copy");
    b_exp.cast_and_rights[0].valid_until = Some("2001-01-01".into());
    let r_exp = save_brief_revision(&ws, "expired", b_exp, None).unwrap();
    let p_exp = store_pitch_pack_for_brief(&ws.join("projects/expired"), &r_exp, cands("正文", "文案"), "mock").unwrap();
    approve_pitch(&ws, "expired", 1, "p2", "ok", None, &guard_of(&p_exp, "p2")).unwrap();
    assert!(build_traceable_delivery_at(&ws, "expired", "release_export", "抖音", "2026-12-26").is_err());

    let r_ok = save_brief_revision(&ws, "valid_pub", make_brief("ip_story", "short_story_and_copy"), None).unwrap();
    let p_ok = store_pitch_pack_for_brief(&ws.join("projects/valid_pub"), &r_ok, cands("跨年正文", "跨年文案"), "mock").unwrap();
    approve_pitch(&ws, "valid_pub", 1, "p2", "ok", None, &guard_of(&p_ok, "p2")).unwrap();
    let d_a = build_traceable_delivery_at(&ws, "valid_pub", "release_export", "抖音", "2026-12-26").unwrap();
    let d_b = build_traceable_delivery_at(&ws, "valid_pub", "release_export", "小红书", "2026-12-26").unwrap();
    assert_ne!(d_a.delivery_id, d_b.delivery_id);
    assert_eq!(list_ip_campaign_events(&ws, "ip-1").unwrap().len(), 0);
    confirm_campaign_publish_at(&ws, "valid_pub", &d_a.delivery_id, None, "2026-12-26").unwrap();
    confirm_campaign_publish_at(&ws, "valid_pub", &d_a.delivery_id, None, "2026-12-26").unwrap();
    assert_eq!(list_ip_campaign_events(&ws, "ip-1").unwrap().len(), 1);
    revoke_approval(&ws, "valid_pub", "撤回").unwrap();
    assert!(ensure_workspace_action(&ws.join("projects/valid_pub"), "compile_drama").is_err());

    // C. 脱敏投影、旧长篇保护、损坏 JSON 拦截与重试输入不一致拦截
    let sdir = ws.join("projects/old_serial");
    fs::create_dir_all(sdir.join("chapters")).unwrap();
    atomic_write_json(&sdir.join("project.json"), &json!({"slug": "old_serial"})).unwrap();
    atomic_write_text(&sdir.join("chapters/ch_001.md"), "长篇第一章").unwrap();
    assert!(save_brief_revision(&ws, "old_serial", make_brief("ip_story", "short_story_and_copy"), None).is_err());
    fs::create_dir_all(ws.join("projects/corrupt")).unwrap();
    fs::write(ws.join("projects/corrupt/project.json"), "{broken").unwrap();
    assert!(save_brief_revision(&ws, "corrupt", make_brief("ip_story", "short_story_and_copy"), None).is_err());
    save_ip_profile(&ws, IpProfile { id: "ip-1".into(), name: "青纸鹤宇宙".into(), members: vec![IpMember { id: "m-blue".into(), name: "青纸鹤".into(), appearance: "青色折纸鹤".into(), is_non_human: true, ..Default::default() }], ..Default::default() }).unwrap();
    let mut b_san = make_brief("commercial_campaign", "short_story_and_copy");
    b_san.campaign_assets.push(CampaignAssetRef { asset_id: "a1".into(), kind: "legal_proof".into(), label: "合同".into(), rel_path: "state/campaign_assets/secret.pdf".into(), sha256: "abc".into(), project_only: true });
    b_san.identity.story_type = "brand_creative".into();
    assert_eq!(build_sanitized_creative_prompt(&ws,&b_san)["adaptationGoal"], "ad");
    b_san.adaptation_goal=Some(crate::novel::adaptation_goal::AdaptationGoal::Tutorial);
    let safe = build_sanitized_creative_prompt(&ws, &b_san);
    assert_eq!(safe["adaptationGoal"], "tutorial");
    let ptxt = serde_json::to_string(&safe).unwrap();
    assert!(!ptxt.contains("13800001111") && !ptxt.contains("secret.pdf") && ptxt.contains("青色折纸鹤") && ptxt.contains("摇铃声"));
    assert!(build_structured_creative_intent(&b_san).contains("30 秒"));
    let inp1 = LaunchIpStoryInput { sound: None, creative_mode: None, duration_mode: None, adaptation_goal: None, slug: "retry_g".into(), ip_id: "ip-1".into(), story_type: "unit_story".into(), episode_idea: "灵感甲".into(), selected_member_ids: vec!["m-blue".into()], role_names: BTreeMap::new(), selected_scene_ids: vec![], selected_prop_ids: vec![], selected_product_ids: vec![], target_story_chars: 600, target_duration_sec: 45, enabled_skill_ids: vec![], content_language: "zh-CN".into(), visual_style_mode: "primary".into(), style_switch_trigger: String::new() };
    let d = prepare_ip_story_draft(&ws, &inp1).unwrap();
    let mut inp2 = inp1.clone(); inp2.episode_idea = "灵感乙".into();
    assert!(prepare_ip_story_draft(&ws, &inp2).is_err());
    write_ip_run_state(&d.proj_dir, &d.original_request_id, &d.attempt_request_id, &d.input_hash, "failed_prose", &["draft_prepared".into(), "plan".into()], Some("超时"), true).unwrap();
    assert!(prepare_ip_story_draft(&ws, &inp1).is_err());
    let _ = fs::remove_dir_all(ws);
}
