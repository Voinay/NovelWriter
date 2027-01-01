//! 固定演员进入作品（选角目录 + 定妆室 + 冲突拦截 + 幂等重批）与溯源/摘要分离离线回归测试。

use super::brief::save_brief_revision;
use super::pitches::{approve_pitch, seed_working_draft_pitch, update_pitch_draft};
use super::*;
use crate::drama::actor_launch;
use crate::drama::fitting::{self, Action};
use crate::drama::ip_vault::{list_ip_profiles, save_ip_profile, IpMember, IpProfile};
use crate::novel::selection_diff::exact_bytes_sha256;
use crate::novel::storage::read_json_opt;
use std::fs;
use std::path::PathBuf;

fn temp_ws(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("nw_cast_ho_{tag}_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(dir.join("projects")).unwrap();
    dir
}

fn seed_duo_ip(ws: &std::path::Path) -> IpProfile {
    let media_dir = ws.join("projects/.ip_vault_media");
    fs::create_dir_all(&media_dir).unwrap();
    // 模拟 E 版同框视觉参考图（绝不能自动当作单人锁图或授权证明）
    fs::write(media_dir.join("group_e_ref.png"), b"\x89PNG\r\n\x1a\nfake").unwrap();
    save_ip_profile(
        ws,
        IpProfile {
            id: "ip-ny-duo".into(),
            name: "冬夜手作社".into(),
            visual_style: "定格毛绒微缩夜景".into(),
            members: vec![
                IpMember {
                    id: "mem-blue".into(),
                    name: "青纸鹤".into(),
                    stage_name: "折纸一号".into(),
                    role: "常驻主角".into(),
                    appearance: "青色折纸鹤".into(),
                    is_non_human: true,
                    ref_image_rel: Some(".ip_vault_media/group_e_ref.png".into()),
                    ..Default::default()
                },
                IpMember {
                    id: "mem-milo".into(),
                    name: "木铃".into(),
                    stage_name: "木铃 Milo".into(),
                    role: "新搭档".into(),
                    appearance: "橡木色小木马".into(),
                    is_non_human: true,
                    ref_image_rel: Some(".ip_vault_media/group_e_ref.png".into()),
                    ..Default::default()
                },
            ],
            ..Default::default()
        },
    )
    .unwrap();
    list_ip_profiles(ws).unwrap().into_iter().find(|p| p.id == "ip-ny-duo").unwrap()
}

#[test]
fn fixed_cast_handoff_populates_directory_and_fitting_idempotently_and_separates_provenance() {
    let ws = temp_ws("duo_ok");
    let ip = seed_duo_ip(&ws);
    let m_blue = &ip.members[0];
    let m_milo = &ip.members[1];

    let brief = CampaignBrief {
        identity: BriefIdentity {
            title: "风车节拍".into(),
            project_mode: "ip_story".into(),
            story_type: "holiday_promo".into(),
            primary_ip_id: Some(ip.id.clone()),
            primary_ip_name: Some(ip.name.clone()),
            content_language: "zh-CN".into(),
            ..Default::default()
        },
        summary_prompt: "12月31日，青纸鹤敲起小鼓，小木马跟着节拍转动风车，无对白保留鼓声。".into(),
        locked_story_facts: vec!["12月31日".into(), "广场上响起风车节拍".into()],
        cast_and_rights: vec![
            CastRightEntry {
                actor_id: Some(m_blue.actor_id.clone()),
                member_id: Some(m_blue.id.clone()),
                role_name: "青纸鹤".into(),
                cast_mode: "self".into(),
                non_human: true,
                portrait_authorized: false,
                voice_authorized: false,
                channel_authorized: false,
                ..Default::default()
            },
            CastRightEntry {
                actor_id: Some(m_milo.actor_id.clone()),
                member_id: Some(m_milo.id.clone()),
                role_name: "小木马".into(),
                cast_mode: "role".into(),
                non_human: true,
                portrait_authorized: false,
                voice_authorized: false,
                channel_authorized: false,
                ..Default::default()
            },
        ],
        sound: SoundConstraint { no_dialogue: true, no_narration: true, ..Default::default() },
        duration_budget: DurationBudget { duration_mode: Some(crate::novel::cut_length::DurationMode::Exact),
            delivery_target_sec: 45,
            story_budget_sec: 30,
            target_story_chars: 500,
            delivery_kind: "short_story_and_copy".into(),
            aspect_ratios: vec!["9:16".into()],
        },
        ..Default::default()
    };
    save_brief_revision(&ws, "drum_festival", brief, None).unwrap();

    // 1. 导入外部选稿：溯源单列，绝不污染 chapter_outline[0].summary
    let pack = seed_working_draft_pitch(
        &ws,
        "drum_festival",
        Some(1),
        "风车节拍".into(),
        "冬夜广场上，青纸鹤展开翅膀，敲起小鼓。小木马跟着鼓声转动风车，广场上响起风车节拍。".into(),
        "新年搭档，风车节拍。".into(),
        "历史试读卡 GPT · 短片组 A".into(),
        vec!["保留三段原场景".into()],
        30,
    )
    .unwrap();
    let cand = &pack.candidates[0];
    assert_eq!(cand.source_note.as_deref(), Some("历史试读卡 GPT · 短片组 A"));

    let ap1 = approve_pitch(
        &ws,
        "drum_festival",
        1,
        "draft-1",
        "隔离验证批准",
        None,
        &PitchMatchGuard::from_candidate(&pack, cand),
    )
    .unwrap();
    assert_eq!(ap1.source_note.as_deref(), Some("历史试读卡 GPT · 短片组 A"));

    let proj = ws.join("projects/drum_festival");
    let bible = read_json_opt(&proj.join("story_bible.json")).unwrap();
    let meta = read_json_opt(&proj.join("project.json")).unwrap();
    assert_eq!(meta["creation_profile"]["episodeLength"], serde_json::json!({"mode":"ceiling","seconds":30}));
    assert_eq!(bible["target_duration_sec"], 45);
    assert!(!bible["creative_intent"].as_str().unwrap().contains("时长预算"));
    let summary = bible["chapter_outline"][0]["summary"].as_str().unwrap_or("");
    assert!(!summary.contains("历史试读卡") && summary.contains("青纸鹤展开翅膀"));

    // 2. cast_directory_cmd：两位演员均可见可核对，艺名与本剧角色名分离，授权保持 false
    let dir = actor_launch::directory(&ws, &["drum_festival".into()]);
    let roles = dir[0]["roles"].as_array().unwrap();
    assert_eq!(roles.len(), 2);
    let r_milo = roles.iter().find(|r| r["name"] == "小木马").unwrap();
    assert_eq!(r_milo["actorId"], m_milo.actor_id);
    assert_eq!(r_milo["memberId"], m_milo.id);
    assert_eq!(r_milo["stageName"], "木铃 Milo");
    assert_eq!(r_milo["nonHuman"], true);
    assert_eq!(r_milo["portraitAuthorized"], false);
    assert_eq!(r_milo["voiceAuthorized"], false);
    assert_eq!(r_milo["channelAuthorized"], false);

    // 3. 作品 fitting_cmd(view)：可见两张角色卡且不把 E 版同框参考图自动锁成单人图
    let view = fitting::operate(&ws, Action { slug: "drum_festival".into(), op: "view".into(), ..Default::default() }).unwrap();
    assert_eq!(view["cards"].as_array().unwrap().len(), 2);
    assert_eq!(view["images"].as_array().unwrap().len(), 0);
    assert!(view["booking"]["portrait"].is_null());
    assert_eq!(view["booking"]["portraitAuthorized"], false);

    // 4. 修订后重复批准：严格幂等，不重复建卡
    let pack2 = update_pitch_draft(
        &ws,
        "drum_festival",
        1,
        "draft-1",
        "冬夜广场上，青纸鹤慢慢展开翅膀，敲起小鼓。小木马挥动彩旗，广场上响起风车节拍。".into(),
        "新年搭档，风车节拍。".into(),
        &PitchMatchGuard::from_candidate(&pack, cand),
    )
    .unwrap();
    let old_ch = fs::read_to_string(proj.join("chapters/ch_001.md")).unwrap();
    approve_pitch(
        &ws,
        "drum_festival",
        1,
        "draft-1",
        "二版复批",
        Some(&exact_bytes_sha256(&old_ch)),
        &PitchMatchGuard::from_candidate(&pack2, &pack2.candidates[0]),
    )
    .unwrap();
    let dir2 = actor_launch::directory(&ws, &["drum_festival".into()]);
    assert_eq!(dir2[0]["roles"].as_array().unwrap().len(), 2);
    let view2 = fitting::operate(&ws, Action { slug: "drum_festival".into(), op: "view".into(), ..Default::default() }).unwrap();
    assert_eq!(view2["cards"].as_array().unwrap().len(), 2);
    let _ = fs::remove_dir_all(ws);
}

#[test]
fn fixed_cast_handoff_rejects_name_only_silent_match_and_id_conflict_without_writing_chapter() {
    let ws = temp_ws("duo_conflict");
    let ip = seed_duo_ip(&ws);

    // Case 1: 缺少 actorId 与 memberId，试图按姓名静默匹配 -> 拒绝且不写 chapters/ch_001.md
    let mut b1 = CampaignBrief::default();
    b1.identity = BriefIdentity {
        title: "缺ID冲突".into(),
        project_mode: "ip_story".into(),
        story_type: "holiday_promo".into(),
        primary_ip_id: Some(ip.id.clone()),
        ..Default::default()
    };
    b1.summary_prompt = "测试缺ID拦截".into();
    b1.cast_and_rights = vec![CastRightEntry {
        actor_id: None,
        member_id: None,
        role_name: "青纸鹤".into(),
        cast_mode: "self".into(),
        ..Default::default()
    }];
    save_brief_revision(&ws, "no_id_proj", b1, None).unwrap();
    let p1 = seed_working_draft_pitch(&ws, "no_id_proj", Some(1), "T".into(), "正文".into(), "文案".into(), String::new(), vec![], 30).unwrap();
    assert!(approve_pitch(&ws, "no_id_proj", 1, "draft-1", "", None, &PitchMatchGuard::from_candidate(&p1, &p1.candidates[0])).is_err());
    assert!(!ws.join("projects/no_id_proj/chapters/ch_001.md").exists());

    // Case 2: memberId 指向青纸鹤，但 actorId 指向木铃 -> 冲突拒绝且不写章节
    let mut b2 = CampaignBrief::default();
    b2.identity = BriefIdentity {
        title: "ID冲突".into(),
        project_mode: "ip_story".into(),
        story_type: "holiday_promo".into(),
        primary_ip_id: Some(ip.id.clone()),
        ..Default::default()
    };
    b2.summary_prompt = "测试ID冲突拦截".into();
    b2.cast_and_rights = vec![CastRightEntry {
        actor_id: Some(ip.members[1].actor_id.clone()),
        member_id: Some(ip.members[0].id.clone()),
        role_name: "青纸鹤".into(),
        cast_mode: "self".into(),
        ..Default::default()
    }];
    save_brief_revision(&ws, "mismatch_id", b2, None).unwrap();
    let p2 = seed_working_draft_pitch(&ws, "mismatch_id", Some(1), "T".into(), "正文".into(), "文案".into(), String::new(), vec![], 30).unwrap();
    assert!(approve_pitch(&ws, "mismatch_id", 1, "draft-1", "", None, &PitchMatchGuard::from_candidate(&p2, &p2.candidates[0])).is_err());
    assert!(!ws.join("projects/mismatch_id/chapters/ch_001.md").exists());
    let _ = fs::remove_dir_all(ws);
}
