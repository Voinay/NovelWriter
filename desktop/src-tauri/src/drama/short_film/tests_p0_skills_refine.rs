//! P0 离线回归：R74 0ms 技能规范排序与冲突护栏、单稿定向微调与换方向提示词边界。

use crate::drama::campaign::SoundConstraint;
use crate::novel::adaptation_goal::AdaptationGoal;

use super::creative_context::{apply_skills_for_role, evaluate_skills_for_commission};
use super::prompts::{
    build_commission_payload, build_refine_payload, build_refine_system_prompt,
    build_switch_direction_payload, build_switch_direction_system_prompt,
};
use super::service_refine::preview_short_film_skills;
use super::tests::{clean_ws, init_basic, temp_ws};
use super::{PreviewShortFilmSkillsInput, ShortFilmAuthScope, ShortFilmSkillRole};

#[test]
fn canonical_skill_order_is_invariant_to_selection_order() {
    let ws = temp_ws("p0-skill-order");
    let st = init_basic(&ws, "sf_order", None);
    let mut c_ab = st.latest_commission.clone().unwrap();
    c_ab.enabled_skill_ids = vec![
        "dialogue-subtext".into(),
        "anti-dialogue-bloat".into(),
        "dialogue-subtext".into(),
    ];
    let mut c_ba = c_ab.clone();
    c_ba.enabled_skill_ids = vec!["anti-dialogue-bloat".into(), "dialogue-subtext".into()];

    let base = build_commission_payload(&ws, &c_ab, None, None);
    let (user_ab, m_ab) = apply_skills_for_role(&ws, &c_ab, ShortFilmSkillRole::Idea, base.clone(), false);
    let (user_ba, m_ba) = apply_skills_for_role(&ws, &c_ba, ShortFilmSkillRole::Idea, base, false);

    assert_eq!(m_ab.injected_ids, m_ba.injected_ids);
    assert_eq!(user_ab, user_ba);
    assert_eq!(
        m_ab.injected_ids,
        vec!["anti-dialogue-bloat".to_string(), "dialogue-subtext".to_string()]
    );
    clean_ws(&ws);
}

#[test]
fn silent_and_fidelity_commissions_deterministically_skip_conflicting_skills() {
    let ws = temp_ws("p0-skill-conflict");
    let st = init_basic(&ws, "sf_conflict", None);
    let mut silent_c = st.latest_commission.clone().unwrap();
    silent_c.sound = Some(SoundConstraint {
        no_dialogue: true,
        ..Default::default()
    });
    silent_c.enabled_skill_ids = vec![
        "cn-viral-banter-currency".into(),
        "dialogue-subtext".into(),
        "visual-storytelling-beats".into(),
    ];

    let (_u, eval_idea, m_idea) =
        evaluate_skills_for_commission(&ws, &silent_c, ShortFilmSkillRole::Idea, None, false);
    assert!(m_idea.injected_ids.is_empty());
    assert!(eval_idea
        .skipped
        .iter()
        .any(|s| s.id == "cn-viral-banter-currency" && s.reason_code == "conflict_no_dialogue"));
    assert!(eval_idea
        .skipped
        .iter()
        .any(|s| s.id == "dialogue-subtext" && s.reason_code == "conflict_no_dialogue"));

    let (_u2, eval_dir, _) =
        evaluate_skills_for_commission(&ws, &silent_c, ShortFilmSkillRole::Director, None, true);
    assert!(eval_dir.injected_ids.iter().any(|id| id == "visual-storytelling-beats"));
    assert!(eval_dir
        .skipped
        .iter()
        .any(|s| s.id == "cn-viral-banter-currency" && s.reason_code == "conflict_no_dialogue"));

    // 忠实整理与亲历日记自动跳过强反转/悬念钩子类技法
    let mut fid_c = st.latest_commission.unwrap();
    fid_c.auth_scope = ShortFilmAuthScope::Fidelity;
    fid_c.delivery_goal = Some(AdaptationGoal::Diary);
    fid_c.enabled_skill_ids = vec![
        "twist-and-suspense-chain".into(),
        "thai-emotional-twist".into(),
        "show-emotion-and-scene".into(),
    ];
    let (_u3, eval_fid, _) =
        evaluate_skills_for_commission(&ws, &fid_c, ShortFilmSkillRole::Writer, None, false);
    assert!(eval_fid
        .skipped
        .iter()
        .any(|s| s.id == "twist-and-suspense-chain" && s.reason_code == "conflict_fidelity_scope"));
    assert!(eval_fid
        .skipped
        .iter()
        .any(|s| s.id == "thai-emotional-twist" && s.reason_code == "conflict_fidelity_scope"));
    assert!(eval_fid.injected_ids.iter().any(|id| id == "show-emotion-and-scene"));

    // 本地预览命令不发外部请求即可返回完整披露
    let preview = preview_short_film_skills(
        &ws,
        PreviewShortFilmSkillsInput {
            slug: "sf_conflict".into(),
            role: ShortFilmSkillRole::Director,
            override_skill_ids: Some(vec![
                "cinematic-blocking".into(),
                "voice-design-acoustic-7d".into(),
            ]),
        },
    )
    .unwrap();
    assert_eq!(preview.injected_ids, vec!["cinematic-blocking".to_string()]);
    assert!(preview.skipped.iter().any(|s| s.id == "voice-design-acoustic-7d"));
    clean_ws(&ws);
}

#[test]
fn refine_and_switch_prompts_enforce_auth_and_no_full_synopsis_leak() {
    let ws = temp_ws("p0-refine-switch");
    let st = init_basic(&ws, "sf_rs", None);
    let mut comm = st.latest_commission.unwrap();

    let base = build_commission_payload(&ws, &comm, None, None);
    let ref_sys = build_refine_system_prompt(&comm).unwrap();
    assert!(ref_sys.contains("定向修订"));
    let ref_payload = build_refine_payload(
        &base,
        Some("修表夜"),
        Some("慢两分钟的老表救了赶末班车的人"),
        "完整旧梗概正文A",
        "把结局改得更克制一点",
    );
    assert!(ref_payload.contains("完整旧梗概正文A"));
    assert!(ref_payload.contains("把结局改得更克制一点"));

    let sw_sys = build_switch_direction_system_prompt(&comm).unwrap();
    assert!(sw_sys.contains("此前已试过的方向"));
    let sw_payload = build_switch_direction_payload(
        &base,
        &["慢两分钟的老表救了赶末班车的人".into()],
        Some("不要再写赶车"),
    );
    assert!(sw_payload.contains("慢两分钟的老表救了赶末班车的人"));
    assert!(!sw_payload.contains("完整旧梗概正文A"));

    // Fidelity 授权禁止换方向，但允许按意见定向微调
    comm.auth_scope = ShortFilmAuthScope::Fidelity;
    assert!(build_switch_direction_system_prompt(&comm).is_err());
    assert!(build_refine_system_prompt(&comm).is_ok());
    clean_ws(&ws);
}

#[test]
fn author_methods_do_not_leak_to_reader_or_novels() {
    use super::creative_context::apply_skills;
    use super::prompts::build_pitch_system_prompt;
    use super::ShortFilmPitchMode;
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    std::fs::create_dir(root.join("projects")).unwrap();
    let mut c = init_basic(root, "method_test", None).latest_commission.unwrap();
    c.enabled_skill_ids = ["cinematic-blocking", "dialogue-subtext", "not-installed"]
        .map(String::from)
        .to_vec();
    let base = build_commission_payload(root, &c, None, None);
    let (user, report) = apply_skills(root, &c, base.clone());
    assert_eq!(report.injected_ids, ["dialogue-subtext"]);
    assert_eq!(report.skipped.len(), 2);
    assert!(user.contains("潜台词"));
    assert!(!base.contains("潜台词"));
    c.auth_scope = ShortFilmAuthScope::Fidelity;
    assert!(build_pitch_system_prompt(&c, ShortFilmPitchMode::DualCompare).is_err());
}

#[test]
fn snapshot_excludes_unused_assets_and_previous_identity() {
    use super::creative_context::ip_snapshot;
    use crate::drama::ip_vault::IpProfile;
    use serde_json::json;
    let ip: IpProfile = serde_json::from_value(json!({
        "members":[{"id":"a","name":"OLD","appearance":"cap","personality":"SECRET","refVoiceRel":"local/a.wav"},
            {"id":"b","name":"OTHER"}],
        "signatureProps":[{"id":"p","name":"lamp","refImageRel":"secret.png"}]
    }))
    .unwrap();
    let input = serde_json::from_value(json!({
        "slug":"film","rawRequest":"a","authScope":"limited","selectedMemberIds":["a"],
        "roleNames":{"a":"guest"},"selectedPropIds":["p"]
    }))
    .unwrap();
    let text = ip_snapshot(&ip, &input).to_string();
    for yes in ["lamp", "guest", "cap"] {
        assert!(text.contains(yes));
    }
    for no in ["OLD", "SECRET", "OTHER", "secret.png", "local/a.wav"] {
        assert!(!text.contains(no));
    }
}

#[test]
fn ambiguous_boundaries_and_contradictory_votes_never_become_valid_defaults() {
    use super::parser::parse_pitch_reply;
    use super::selection::{parse_blind_round_json, plan_blind_rounds};
    use super::{ShortFilmPitchMode, ShortFilmRecommendMode};
    use serde_json::json;
    let raw = "旁注\n【方案一】创意｜开门\n梗概｜第一段\n【方案二】\n梗概｜第二段";
    let (drafts, warnings) = parse_pitch_reply(raw, ShortFilmPitchMode::DualCompare);
    assert!(!warnings.is_empty());
    assert_eq!(drafts[0].synopsis, raw);
    let ids = ["one".into(), "two".into()];
    let mode = ShortFilmRecommendMode::StandardSingle;
    assert!(plan_blind_rounds(&ids, mode, Some(&[2, 0])).is_err());
    let maps = plan_blind_rounds(&ids, mode, None).unwrap();
    for bad in [
        json!({"verdict":"reject","topPick":"甲","keyReason":"x"}),
        json!({"verdict":"tie","acceptable":["甲"],"keyReason":"x"}),
        json!({"verdict":"pick","topPick":"甲","acceptable":["乙"],"keyReason":"x"}),
        json!({"verdict":"pick","topPick":"乙","excluded":"乙","keyReason":"x"}),
    ] {
        assert!(parse_blind_round_json(&bad.to_string(), 1, &maps[0], None).is_err());
    }
}
