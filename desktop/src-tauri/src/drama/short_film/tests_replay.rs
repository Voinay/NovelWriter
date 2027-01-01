//! R53–R58 冻结回包格式解析、脱敏提示门禁、匿名换序裁决与 R57 核查映射离线单测（AC-006 至 AC-009）。

use std::collections::BTreeMap;
use std::path::Path;

use super::parser::{parse_legacy_pipe_ballot, parse_pitch_reply, parse_r57_verify_json};
use super::prompts::{
    build_commission_payload, build_pitch_system_prompt, build_recommend_system_prompt,
    validate_prompt_output_contract,
};
use super::selection::{
    aggregate_recommendation, parse_blind_round_json, plan_blind_rounds,
};
use super::{
    ShortFilmAuthScope, ShortFilmCommission, ShortFilmConstraints, ShortFilmPitchMode,
    ShortFilmRecommendMode, ShortFilmVerdictKind,
};
use crate::drama::campaign::{
    BriefIdentity, BriefRevisionRecord, CampaignAssetRef, CampaignBrief, ClaimItem,
    CommercialTerms, DurationBudget,
};

#[test]
fn ac006_parses_all_five_r53_to_r58_heading_variants_and_broken_split_safely() {
    // 1. R58 pairs 双案（【方案一】/【方案二】无片名）
    let r58_pair = "【方案一】\n创意｜新手女婿开纯电船过窄泊位。\n梗概｜周六清晨带岳父出海，42分贝静音，稳稳靠岸。\n\n【方案二】\n创意｜三位中年老友海上打赌谁先聊工作谁请客。\n梗概｜手机静音躺平亲水平台，傍晚快充喝茶。";
    let (cands, warns) = parse_pitch_reply(r58_pair, ShortFilmPitchMode::DualCompare);
    assert!(warns.is_empty());
    assert_eq!(cands.len(), 2);
    assert!(cands[0].working_title.is_none());
    assert!(cands[0].idea_line.as_deref().unwrap().contains("新手女婿"));
    assert!(cands[1].synopsis.contains("快充喝茶"));

    // 2. R57 A_G2_O_3 变体：**创意｜一句话核心** + 第二段漏竖线 **梗概**
    let r57_missing_pipe = "**创意｜一句话核心**\n梧小鸮误把直播航拍机当迷路铁鸟。\n\n**梗概**\n七十周年校庆清晨，一路抄近路拍出最鲜活直播。";
    let (c2, w2) = parse_pitch_reply(r57_missing_pipe, ShortFilmPitchMode::SingleFast);
    assert!(w2.is_empty());
    assert_eq!(c2[0].idea_line.as_deref(), Some("梧小鸮误把直播航拍机当迷路铁鸟。"));
    assert!(c2[0].synopsis.contains("七十周年校庆清晨"));

    // 3. R55 G1_R / G3_R 保真非剧情脉络（无创意｜/梗概｜）
    let r55_fidelity = "**片名**：《慢两分钟》\n\n**人物**\n- 阿哲：27岁。\n\n**核心梗概**\n外公修好慢两分钟的机械表并点破失业。";
    let (c3, _) = parse_pitch_reply(r55_fidelity, ShortFilmPitchMode::FidelityOnly);
    assert_eq!(c3[0].working_title.as_deref(), Some("慢两分钟"));
    assert!(c3[0].synopsis.contains("外公修好慢两分钟"));

    // 4. R53/R54 `===` 三案分隔
    let r53_triple = "创意｜甲案\n梗概｜甲经过\n===\n创意｜乙案\n梗概｜乙经过\n===\n创意｜丙案\n梗概｜丙经过";
    let (c4, w4) = parse_pitch_reply(r53_triple, ShortFilmPitchMode::TripleDeep);
    assert!(w4.is_empty());
    assert_eq!(c4.len(), 3);

    // 5. 畸形未分案回包：不丢字、留告警
    let broken = "这是一段没有分案标记的自由回复。";
    let (c5, w5) = parse_pitch_reply(broken, ShortFilmPitchMode::DualCompare);
    assert_eq!(c5.len(), 1);
    assert_eq!(c5[0].synopsis, broken);
    assert!(!w5.is_empty());
}

#[test]
fn ac007_auth_scope_not_inferred_redacts_secrets_and_blocks_prompt_conflict() {
    let comm_open = ShortFilmCommission {
        revision: 1,
        commission_hash: "h".into(),
        saved_at: "2026-01-01T00:00:00Z".into(),
        title: "短".into(),
        story_type: Some("unit_story".into()),
        raw_request: "很短一句话".into(),
        materials: vec![],
        auth_scope: ShortFilmAuthScope::Fidelity,
        delivery_goal: None,
        target_duration_sec: 0,
        duration_mode: None,
        sound: None,
        enabled_skill_ids: vec![],
        content_language: "zh-CN".into(),
        constraints: ShortFilmConstraints::default(),
        ip_binding: None,
        source_brief_ref: None,
    };
    let sys_fid = build_pitch_system_prompt(&comm_open, ShortFilmPitchMode::FidelityOnly).unwrap();
    assert!(sys_fid.contains("忠实整理"));
    assert!(build_recommend_system_prompt(&["甲", "乙"]).is_ok());

    // 冲突拼接必拦
    assert!(validate_prompt_output_contract("只交正文。严格输出单个 JSON", false).is_err());
    assert!(validate_prompt_output_contract("只交正文。", true).is_err());
    assert!(validate_prompt_output_contract("严格输出单个 JSON", false).is_err());

    // 脱敏校验：绝不泄露 ownerReviewer、proofNote、legal_proof
    let brief_rec = BriefRevisionRecord {
        revision: 1,
        brief_hash: "bh".into(),
        saved_at: "2026-01-01T00:00:00Z".into(),
        warnings: vec![],
        brief: CampaignBrief {
            identity: BriefIdentity {
                title: "脱敏测试".into(),
                project_mode: "commercial_campaign".into(),
                story_type: "brand_creative".into(),
                owner_reviewer: "SECRET_REVIEWER_ZHANG".into(),
                ..Default::default()
            },
            summary_prompt: "公开需求".into(),
            commercial: Some(CommercialTerms {
                mandatory_claims: vec![ClaimItem {
                    requirement_id: "R1".into(),
                    text: "公开卖点".into(),
                    verbatim: true,
                    proof_note: "SECRET_LAB_PROOF_999".into(),
                }],
                ..Default::default()
            }),
            duration_budget: DurationBudget::default(),
            campaign_assets: vec![CampaignAssetRef {
                asset_id: "a1".into(),
                kind: "legal_proof".into(),
                label: "SECRET_CONTRACT.pdf".into(),
                rel_path: "state/campaign_assets/contract.pdf".into(),
                sha256: "deadbeef".into(),
                project_only: true,
            }],
            ..Default::default()
        },
    };
    let payload = build_commission_payload(Path::new("/tmp"), &comm_open, Some(&brief_rec), None);
    assert!(payload.contains("公开卖点"));
    assert!(!payload.contains("SECRET_REVIEWER_ZHANG"));
    assert!(!payload.contains("SECRET_LAB_PROOF_999"));
    assert!(!payload.contains("SECRET_CONTRACT.pdf"));
}

#[test]
fn ac008_blind_rounds_verdicts_tie_reject_split_and_legacy_r53_r54_ballots() {
    let ids = vec!["cand-1".into(), "cand-2".into()];
    let rounds_plan = plan_blind_rounds(&ids, ShortFilmRecommendMode::DeepRotated, Some(&[0, 1])).unwrap();
    assert_eq!(rounds_plan.len(), 2);
    assert_eq!(rounds_plan[0].get("甲").map(String::as_str), Some("cand-1"));
    assert_eq!(rounds_plan[1].get("甲").map(String::as_str), Some("cand-2"));

    // 换序两轮指向同一真实候选 → Pick
    let r1 = parse_blind_round_json(
        r#"{"verdict":"pick","topPick":"乙","acceptable":["甲","乙"],"excluded":[],"keyReason":"乙中段扎实","notes":[{"label":"乙","highlight":"靠泊","gapOrCondition":"需确认挂绳","riskNotes":["实拍安全"]}]}"#,
        1,
        &rounds_plan[0],
        None,
    )
    .unwrap();
    let r2 = parse_blind_round_json(
        r#"{"verdict":"pick","topPick":"甲","acceptable":["甲"],"excluded":[],"keyReason":"甲同上","notes":[]}"#,
        2,
        &rounds_plan[1],
        None,
    )
    .unwrap();
    let agg_ok = aggregate_recommendation("b1", 1, ShortFilmRecommendMode::DeepRotated, vec![r1.clone(), r2]).unwrap();
    assert_eq!(agg_ok.verdict, ShortFilmVerdictKind::Pick);
    assert_eq!(agg_ok.top_pick_id.as_deref(), Some("cand-2"));
    assert_eq!(agg_ok.acceptable_ids.len(), 2);
    assert!(agg_ok.acceptable_ids.contains(&"cand-1".to_string()));
    assert!(agg_ok.acceptable_ids.contains(&"cand-2".to_string()));

    // 换序两轮各自选了不同真实候选 → Split 且 top_pick_id 必须为 None（绝不兜底首案）
    let r2_conflict = parse_blind_round_json(
        r#"{"verdict":"pick","topPick":"乙","acceptable":["乙"],"excluded":[],"keyReason":"偏另一个","notes":[]}"#,
        2,
        &rounds_plan[1],
        None,
    )
    .unwrap();
    let agg_split = aggregate_recommendation("b1", 1, ShortFilmRecommendMode::DeepRotated, vec![r1, r2_conflict]).unwrap();
    assert_eq!(agg_split.verdict, ShortFilmVerdictKind::Split);
    assert!(agg_split.top_pick_id.is_none());

    // Tie / Reject 结构上恒为 top_pick_id = None
    let r_tie = parse_blind_round_json(
        r#"{"verdict":"tie","topPick":null,"acceptable":["甲","乙"],"excluded":[],"keyReason":"旗鼓相当","notes":[]}"#,
        1,
        &rounds_plan[0],
        None,
    )
    .unwrap();
    assert!(r_tie.top_pick_id.is_none());
    let agg_tie = aggregate_recommendation("b1", 1, ShortFilmRecommendMode::StandardSingle, vec![r_tie]).unwrap();
    assert_eq!(agg_tie.verdict, ShortFilmVerdictKind::Tie);
    assert!(agg_tie.top_pick_id.is_none());

    let r_rej = parse_blind_round_json(
        r#"{"verdict":"reject","topPick":null,"acceptable":[],"excluded":["甲","乙"],"keyReason":"均未兑现","notes":[]}"#,
        1,
        &rounds_plan[0],
        None,
    )
    .unwrap();
    let agg_rej = aggregate_recommendation("b1", 1, ShortFilmRecommendMode::StandardSingle, vec![r_rej]).unwrap();
    assert_eq!(agg_rej.verdict, ShortFilmVerdictKind::Reject);
    assert!(agg_rej.top_pick_id.is_none());

    // 矛盾票（topPick 在 excluded）与评分矩阵坏包必拒
    assert!(parse_blind_round_json(
        r#"{"verdict":"pick","topPick":"甲","acceptable":["甲"],"excluded":["甲"],"keyReason":"矛盾"}"#,
        1,
        &rounds_plan[0],
        None,
    )
    .is_err());
    assert!(parse_blind_round_json(r#"[{"score_A":9},{"score_B":8}]"#, 1, &rounds_plan[0], None).is_err());

    // R54 纯文本选票回放（含 `入围｜`）
    let mut bmap3 = BTreeMap::new();
    bmap3.insert("甲".into(), "01".into());
    bmap3.insert("乙".into(), "02".into());
    bmap3.insert("丙".into(), "03".into());
    let r54_raw = "选择｜乙\n入围｜甲、乙\n甲｜反光背心好笑\n乙｜垃圾桶死角合作\n丙｜洒水车结尾\n关键｜乙更连贯";
    let (v, pick, acc, reason, notes) = parse_legacy_pipe_ballot(r54_raw, &bmap3).unwrap();
    assert_eq!(v, "pick");
    assert_eq!(pick.as_deref(), Some("02"));
    assert_eq!(acc.unwrap(), vec!["01", "02"]);
    assert_eq!(reason, "乙更连贯");
    assert_eq!(notes.len(), 3);
}

#[test]
fn ac009_r57_fenced_and_bare_verify_json_maps_to_four_columns_without_blocking() {
    let fenced = "```json\n{\"overall_verdict\":\"hard_errors_found\",\"hard_errors\":[{\"issue\":\"元注释\"}],\"uncertain_items\":[{\"note\":\"无需搀扶待核\"}],\"authorized_creations\":[{\"change\":\"时间线整理\"}]}\n```";
    let mapped = parse_r57_verify_json(fenced).unwrap();
    assert_eq!(mapped["contradictions"].as_array().unwrap().len(), 1);
    assert_eq!(mapped["unverifiedItems"].as_array().unwrap().len(), 1);
    assert_eq!(mapped["protectedChoices"].as_array().unwrap().len(), 1);
    assert_eq!(mapped["optionalNotes"].as_array().unwrap().len(), 0);
}
