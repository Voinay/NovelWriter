//! IP 双轨离线回归套件：覆盖旧 IP 兼容、混合选角、失败恢复、无对白节日片与联名竞品商单闭环。
use super::brief::{save_brief_revision, save_campaign_asset};
use super::delivery::{build_traceable_delivery, confirm_campaign_publish, list_ip_campaign_events};
use super::pitches::{approve_pitch, revoke_approval, store_pitch_pack_for_brief, update_pitch_draft};
use super::*;
use crate::drama::casting::project_cast_for_selection;
use crate::drama::ip_story::LaunchIpStoryInput;
use crate::drama::ip_story_assets::{build_seeded_assets, validate_ip_selection};
use crate::drama::ip_story_draft::prepare_ip_story_draft;
use crate::drama::ip_vault::{list_ip_profiles, save_ip_profile, IpHeroProduct, IpMember, IpProfile, IpSignatureProp, IpSignatureScene};
use crate::novel::detail::list_projects;
use crate::novel::storage::{atomic_write_json, atomic_write_text};
use crate::novel::workspace_descriptor::describe_workspace;
use base64::Engine;
use serde_json::json;
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

fn temp_ws(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("nw_campaign_{tag}_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(dir.join("projects")).unwrap();
    dir
}

fn seed_two_member_ip(root: &std::path::Path) -> IpProfile {
    let media_dir = root.join("projects").join(".ip_vault_media");
    fs::create_dir_all(&media_dir).unwrap();
    fs::write(media_dir.join("crane.png"), b"\x89PNG\r\n\x1a\nfake").unwrap();
    fs::write(media_dir.join("crane.wav"), b"RIFF\x24\x00\x00\x00WAVEfmt ").unwrap();
    let ip = IpProfile {
        id: "ip-crane".into(),
        name: "青纸鹤宇宙".into(),
        world_hook: "海港鼓楼与冬夜彩纸广场".into(),
        personality_contrast: "社恐但守约".into(),
        red_lines: "绝不讲大道理说教".into(),
        members: vec![
            IpMember {
                id: "m-blue".into(),
                name: "青纸鹤".into(),
                role: "主角".into(),
                appearance: "青色折纸鹤".into(),
                personality: "执着守约".into(),
                ref_image_rel: Some(".ip_vault_media/crane.png".into()),
                voice_audio_rel: Some(".ip_vault_media/crane.wav".into()),
                is_non_human: true,
                ..Default::default()
            },
            IpMember {
                id: "m-spark".into(),
                name: "小木马".into(),
                role: "搭档".into(),
                appearance: "橡木色木马".into(),
                personality: "爱抢先一步".into(),
                voice_audio_rel: Some(".ip_vault_media/missing_voice.wav".into()),
                is_non_human: true,
                ..Default::default()
            },
        ],
        signature_scenes: vec![IpSignatureScene {
            id: "sc-plaza".into(),
            name: "鼓楼石阶".into(),
            place_type: "室外".into(),
            time_of_day: "跨年夜".into(),
            spatial_notes: "石阶与皮鼓".into(),
            ref_image_rel: None,
        }],
        signature_props: vec![IpSignatureProp {
            id: "pr-bell".into(),
            name: "小皮鼓".into(),
            owner_name: "青纸鹤".into(),
            is_weapon: false,
            description: "敲三下会发光".into(),
            ref_image_rel: None,
        }],
        hero_products: vec![IpHeroProduct {
            id: "prod-cushion".into(),
            name: "彩纸彩旗".into(),
            kind: "merch_concept".into(),
            description: "双人份蓝色软垫".into(),
            emotional_hook: "留出一半空位".into(),
            visual_prompt: String::new(),
            ref_image_rel: None,
            source_note: String::new(),
        }],
        ..Default::default()
    };
    save_ip_profile(root, ip.clone()).unwrap();
    list_ip_profiles(root).unwrap().into_iter().find(|p| p.id == "ip-crane").unwrap()
}

fn three_pitches(body1: &str, body2: &str, body3: &str) -> Vec<PitchCandidate> {
    [("p1", "门外守候", body1), ("p2", "风车节拍", body2), ("p3", "彩纸余音", body3)]
        .into_iter()
        .enumerate()
        .map(|(i, (id, title, body))| PitchCandidate {
            pitch_id: id.into(),
            angle: format!("角度 {}", i + 1),
            working_title: title.into(),
            recommended: i == 1,
            preserved_facts: vec!["12月31日".into(), "青纸鹤的鼓点".into()],
            creative_changes: vec![format!("核心道具：{title}")],
            risk_notes: vec![],
            required_refs: vec!["青纸鹤定妆图".into()],
            estimated_sec: 28,
            story_draft: body.into(),
            promo_copy: format!("跨年倒数，{title}。"),
            check_findings: vec![],
            ..Default::default()
        })
        .collect()
}

#[test]
fn legacy_ip_serial_negative_control_and_conflict_readonly() {
    let ws = temp_ws("legacy");
    // 1. 负对照：老长篇无 project_mode，默认走 serial_novel 且不要求商业表单
    let serial_dir = ws.join("projects").join("old_serial");
    fs::create_dir_all(serial_dir.join("chapters")).unwrap();
    atomic_write_text(&serial_dir.join("chapters/ch_001.md"), "老长篇第一章正文。").unwrap();
    let ws_serial = describe_workspace(&serial_dir, &json!({"slug":"old_serial"}), &json!({"series_title":"旧长篇"}), 1);
    assert_eq!(ws_serial.project_mode, "serial_novel");
    assert!(!ws_serial.is_legacy_compat);
    assert!(ws_serial.allowed_actions.contains(&"continue_serial".to_string()));

    // 2. 旧版 ip_story（如 merch_soul，缺 Brief 与 episode_idea）进入兼容审读，不伪造证据
    let leg_dir = ws.join("projects").join("old_merch");
    fs::create_dir_all(leg_dir.join("chapters")).unwrap();
    atomic_write_text(&leg_dir.join("chapters/ch_001.md"), "旧周边故事正文。").unwrap();
    let ws_leg = describe_workspace(
        &leg_dir,
        &json!({"slug":"old_merch","project_mode":"ip_story","story_type":"merch_soul","ip_id":"ip-1"}),
        &json!({"series_title":"旧周边","project_mode":"ip_story","ip_id":"ip-1","target_duration_sec":60}),
        1,
    );
    assert!(ws_leg.is_legacy_compat);
    assert_eq!(ws_leg.workflow_status, "legacy_compat");
    assert_eq!(ws_leg.source_kind, "legacy_ip_compat");
    assert!(!ws_leg.missing_fields.is_empty());

    // 3. 元数据冲突进入只读拦截，禁止自动覆盖
    let conf_dir = ws.join("projects").join("conflict_proj");
    fs::create_dir_all(&conf_dir).unwrap();
    atomic_write_json(&conf_dir.join("project.json"), &json!({"slug":"conflict_proj","project_mode":"serial_novel"})).unwrap();
    atomic_write_json(&conf_dir.join("story_bible.json"), &json!({"project_mode":"ip_story"})).unwrap();
    let ws_conf = describe_workspace(
        &conf_dir,
        &json!({"slug":"conflict_proj","project_mode":"serial_novel"}),
        &json!({"project_mode":"ip_story"}),
        0,
    );
    assert!(ws_conf.metadata_conflict);
    assert_eq!(ws_conf.workflow_status, "conflict_readonly");
    let mut b = CampaignBrief::default();
    b.summary_prompt = "试图覆盖冲突项目".into();
    assert!(save_brief_revision(&ws, "conflict_proj", b, None).is_err());
    let _ = fs::remove_dir_all(ws);
}

#[test]
fn mixed_casting_preserves_original_world_and_catches_missing_media() {
    let ws = temp_ws("mixed_cast");
    let mut ip = seed_two_member_ip(&ws);
    let projects_root = ws.join("projects");
    // 过期 ID 必须报错，绝不静默丢弃
    assert!(validate_ip_selection(&projects_root, &ip, &["m-blue".into()], &["sc-deleted".into()], &[], &[]).is_err());
    // 缺失声纹文件必须被检出
    let missing = validate_ip_selection(&projects_root, &ip, &["m-blue".into(), "m-spark".into()], &["sc-plaza".into()], &[], &[]).unwrap();
    assert!(missing.iter().any(|w| w.contains("missing_voice.wav")));

    // 混合选角：青纸鹤本色出演 + 小木马改演新角「阿灰」，必须保留世界观与招牌场景
    let mut roles = BTreeMap::new();
    roles.insert("m-spark".into(), "阿灰".into());
    project_cast_for_selection(&mut ip, &["m-blue".into(), "m-spark".into()], &roles, true).unwrap();
    assert_eq!(ip.name, "青纸鹤宇宙");
    assert!(!ip.world_hook.is_empty());
    assert_eq!(ip.signature_scenes.len(), 1);
    assert_eq!(ip.members[0].name, "青纸鹤");
    assert_eq!(ip.members[1].name, "阿灰");
    assert!(ip.members[1].personality.is_empty());

    let proj = projects_root.join("mixed_show");
    fs::create_dir_all(proj.join("drama")).unwrap();
    let (_, voices) = build_seeded_assets(
        &projects_root, &proj, &ip, &[&ip.members[0], &ip.members[1]], &[], &[], &[], "primary", "", &roles,
    );
    assert_eq!(voices["characters"][0]["voice_lock_state"], "locked_audio");
    assert_eq!(voices["characters"][1]["voice_lock_state"], "missing_media");
    assert_eq!(voices["characters"][1]["ip_locked"], false);

    // 全员改演且不留原世界时，应清空包括 red_lines 在内的全部旧 IP 字段
    let mut ip2 = seed_two_member_ip(&ws);
    let mut all_roles = BTreeMap::new();
    all_roles.insert("m-blue".into(), "新甲".into());
    project_cast_for_selection(&mut ip2, &["m-blue".into()], &all_roles, false).unwrap();
    assert!(ip2.red_lines.is_empty() && ip2.world_hook.is_empty() && ip2.signature_scenes.is_empty());
    let _ = fs::remove_dir_all(ws);
}

#[test]
fn ip_draft_failure_recovery_allows_same_slug_retry_without_wiping_finished() {
    let ws = temp_ws("retry");
    let _ip = seed_two_member_ip(&ws);
    let inp = LaunchIpStoryInput { sound: None, creative_mode: None, duration_mode: None, adaptation_goal: None,
        slug: "ny_retry".into(),
        ip_id: "ip-crane".into(),
        story_type: "holiday_promo".into(),
        episode_idea: "12月31日青纸鹤找搭档转动风车".into(),
        selected_member_ids: vec!["m-blue".into()], role_names: BTreeMap::new(),
        selected_scene_ids: vec!["sc-plaza".into()], selected_prop_ids: vec!["pr-bell".into()],
        selected_product_ids: vec![], target_story_chars: 600, target_duration_sec: 45,
        enabled_skill_ids: vec![], content_language: "zh-CN".into(),
        visual_style_mode: "primary".into(), style_switch_trigger: String::new(),
    };
    let d1 = prepare_ip_story_draft(&ws, &inp).unwrap();
    assert!(d1.proj_dir.join("project.json").is_file() && d1.proj_dir.join("state/ip_run.json").is_file());
    // 模拟模型阶段中途失败后，相同输入的同名重试可安全恢复并保留 original_request_id
    let d2 = prepare_ip_story_draft(&ws, &inp).unwrap();
    assert_ne!(d1.attempt_request_id, d2.attempt_request_id);
    assert_eq!(d1.original_request_id, d2.original_request_id);
    // 一旦已有正文，禁止同名覆盖
    atomic_write_text(&d1.proj_dir.join("chapters/ch_001.md"), "# 已成稿\n\n正式正文").unwrap();
    assert!(prepare_ip_story_draft(&ws, &inp).is_err());
    let _ = fs::remove_dir_all(ws);
}

#[test]
fn holiday_no_dialogue_and_cobranded_campaign_end_to_end() {
    let ws = temp_ws("e2e");
    let ip = seed_two_member_ip(&ws);

    // A. 无对白跨年节日片：先验证声音冲突与时长冲突拦截
    let mut bad = CampaignBrief::default();
    bad.summary_prompt = "跨年无对白短片".into();
    bad.sound.no_dialogue = true;
    bad.sound.require_spoken_pitch = true;
    assert!(save_brief_revision(&ws, "ny_holiday", bad, None).is_err());

    let ny = CampaignBrief {
        identity: BriefIdentity {
            title: "新年风车节".into(),
            project_mode: "ip_story".into(),
            story_type: "holiday_promo".into(),
            primary_ip_id: Some("ip-crane".into()),
            primary_ip_name: Some("青纸鹤宇宙".into()),
            content_language: "zh-CN".into(),
            ..Default::default()
        },
        summary_prompt: "12月31日，青纸鹤敲起小鼓，新搭档主动转动风车，全片45秒故事30秒无对白。".into(),
        locked_story_facts: vec!["12月31日".into(), "青纸鹤先敲小鼓".into(), "搭档转动风车".into()],
        cast_and_rights: vec![CastRightEntry {
            actor_id: Some(ip.members[0].actor_id.clone()),
            member_id: Some("m-blue".into()),
            role_name: "青纸鹤".into(),
            cast_mode: "self".into(),
            non_human: true,
            portrait_authorized: true,
            voice_authorized: true,
            channel_authorized: true,
            ..Default::default()
        }],
        sound: SoundConstraint { no_dialogue: true, no_character_voice: true, ..Default::default() },
        duration_budget: DurationBudget { duration_mode: None, delivery_target_sec: 45, story_budget_sec: 30, target_story_chars: 500, delivery_kind: "short_story_and_copy".into(), aspect_ratios: vec!["16:9".into()] },
        ..Default::default()
    };
    let rev1 = save_brief_revision(&ws, "ny_holiday", ny.clone(), None).unwrap();
    let proj_dir = ws.join("projects/ny_holiday");
    let pitches = three_pitches(
        "青纸鹤轻声说：“来吧。”",
        "12月31日冬夜，广场的风车停了。青纸鹤用翅膀敲起鼓点，小木马踏着节拍让风车重新转动。",
        "青纸鹤敲起小鼓后，小木马跟着鼓点转动风车。",
    );
    let pack = store_pitch_pack_for_brief(&proj_dir, &rev1, pitches, "mock-model").unwrap();
    // 选前校验：未选两案不登书架，且尚未写 ch_001.md
    assert_eq!(list_projects(&ws).unwrap().len(), 1);
    assert!(!proj_dir.join("chapters/ch_001.md").exists());
    assert!(!pack.candidates[0].check_findings.is_empty());

    let appr = approve_pitch(&ws, "ny_holiday", 1, "p2", "画面聚焦同一张彩旗", None, &PitchMatchGuard::from_candidate(&pack, &pack.candidates[1])).unwrap();
    assert!(proj_dir.join("chapters/ch_001.md").is_file());
    let manifest = build_traceable_delivery(&ws, "ny_holiday", "release_export", "B站/小红书跨年首发").unwrap();
    assert_eq!(manifest.release_status, "exported");
    assert!(!manifest.ad_disclosure_required);
    assert!(manifest.ai_label_required);
    assert_eq!(list_ip_campaign_events(&ws, "ip-crane").unwrap().len(), 0);
    let published = confirm_campaign_publish(&ws, "ny_holiday", &manifest.delivery_id, None).unwrap();
    assert_eq!(published.release_status, "published");
    assert_eq!(list_ip_campaign_events(&ws, "ip-crane").unwrap().len(), 1);
    let _ = appr;

    // B. 含竞品限制与一次性 Logo 的联名短故事：验证素材隔离、竞品阻断、改 Brief 旧批准失效
    let mut co = ny;
    co.identity.title = "冬日热饮联名".into();
    co.identity.project_mode = "commercial_campaign".into();
    co.identity.story_type = "brand_creative".into();
    co.identity.co_ip_ids = vec!["ip-partner".into()];
    co.commercial = Some(CommercialTerms {
        campaign_name: "暖冬联名".into(),
        client_name: "星灯热可可".into(),
        product_sku: "星灯焦糖热可可".into(),
        mandatory_claims: vec![ClaimItem { requirement_id: "REQ-01".into(), text: "0反式脂肪酸".into(), verbatim: true, proof_note: "检验报告#2026".into() }],
        forbidden_claims: vec!["全网第一".into()],
        excluded_competitors: vec!["雪熊咖啡".into()],
        commercial_intensity: "soft_story".into(),
        cta_text: "冬夜暖手".into(),
        require_ad_disclosure: true,
        require_ai_label: true,
    });
    let co_r1 = save_brief_revision(&ws, "co_brand", co.clone(), None).unwrap();
    let logo_b64 = base64::engine::general_purpose::STANDARD.encode(b"\x89PNG\r\n\x1a\nlogo");
    let logo_ref = save_campaign_asset(&ws, "co_brand", "brand_logo", "星灯Logo", "logo.png", &logo_b64).unwrap();
    assert!(logo_ref.project_only && logo_ref.rel_path.starts_with("state/campaign_assets/"));
    // 全局 IP 库绝不含一次性品牌 Logo，另一项目也不可见
    assert!(!fs::read_to_string(ws.join("projects/.ip_vault.json")).unwrap().contains("星灯Logo"));
    assert!(!ws.join("projects/ny_holiday/state/campaign_assets").exists());

    let co_dir = ws.join("projects/co_brand");
    let co_pitches = three_pitches(
        "雪熊咖啡太苦了，不如喝热可可。",
        "青纸鹤捧起星灯焦糖热可可，配料写着0反式脂肪酸，暖气驱散霜雾。",
        "全网第一好喝的冬日热饮。",
    );
    let co_pack = store_pitch_pack_for_brief(&co_dir, &co_r1, co_pitches, "mock-model").unwrap();
    assert!(approve_pitch(&ws, "co_brand", 1, "p1", "", None, &PitchMatchGuard::from_candidate(&co_pack, &co_pack.candidates[0])).is_err()); // 命中竞品
    assert!(approve_pitch(&ws, "co_brand", 1, "p3", "", None, &PitchMatchGuard::from_candidate(&co_pack, &co_pack.candidates[2])).is_err()); // 命中禁词+缺卖点
    approve_pitch(&ws, "co_brand", 1, "p2", "通过", None, &PitchMatchGuard::from_candidate(&co_pack, &co_pack.candidates[1])).unwrap();
    // 修改 Brief 必露项生成 rev 2 后，旧批准自动失效不可再发布
    co.commercial.as_mut().unwrap().mandatory_claims[0].text = "低糖零负担".into();
    let _co_r2 = save_brief_revision(&ws, "co_brand", co, Some(1)).unwrap();
    assert!(build_traceable_delivery(&ws, "co_brand", "release_export", "抖音").is_err());
    let _ = update_pitch_draft(&ws, "co_brand", 1, "p2", "草稿修订".into(), "配文".into(), &PitchMatchGuard::from_candidate(&co_pack, &co_pack.candidates[1])).unwrap();
    let _ = revoke_approval(&ws, "co_brand", "客户改需求").unwrap();

    // C. 纯文案 copy_only 零章交付：不写假章节、隐藏有声书、不当作未立项
    let mut cp = CampaignBrief::default();
    cp.identity.title = "跨年纯图文海报案".into();
    cp.identity.project_mode = "commercial_campaign".into();
    cp.identity.story_type = "copy_only".into();
    cp.summary_prompt = "输出小红书跨年宣发文案".into();
    cp.duration_budget.delivery_kind = "copy_only".into();
    let cp_r1 = save_brief_revision(&ws, "promo_copy", cp, None).unwrap();
    let cp_dir = ws.join("projects/promo_copy");
    let cp_pack = store_pitch_pack_for_brief(&cp_dir, &cp_r1, three_pitches("A", "B", "C"), "mock").unwrap();
    approve_pitch(&ws, "promo_copy", 1, "p2", "定稿", None, &PitchMatchGuard::from_candidate(&cp_pack, &cp_pack.candidates[1])).unwrap();
    assert!(!cp_dir.join("chapters/ch_001.md").exists());
    let cp_ws = describe_workspace(&cp_dir, &crate::novel::storage::read_json_opt(&cp_dir.join("project.json")).unwrap(), &json!({}), 0);
    assert_eq!(cp_ws.source_kind, "approved_copy");
    assert!(!cp_ws.has_readable_script && cp_ws.blocked_reasons.contains_key("audiobook"));
    let _ = fs::remove_dir_all(ws);
}
