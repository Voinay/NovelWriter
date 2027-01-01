//! P0 离线回归：0ms 确定性分镜红灯体检、解析器与只读审读隔离验证。

use crate::drama::campaign::SoundConstraint;

use super::prod_lint::lint_storyboard;
use super::prod_parser::{parse_review_reply, parse_script_reply, parse_storyboard_reply};
use super::prod_prompts::build_review_payload;
use super::prod_types::{
    compute_asset_roster, ProductionSourceAnchor, ShortFilmStoryboardRevision,
};
use super::tests::{clean_ws, init_basic, temp_ws};
use super::tests_p0_production::sample_shots;

#[test]
fn deterministic_linter_and_parsers_catch_real_r62_to_r79_failure_modes() {
    let ws = temp_ws("p0-lint");
    let mut comm = init_basic(&ws, "sf_lint", None).latest_commission.unwrap();
    comm.target_duration_sec = 60;

    // 测试 R79 类型的超载台词、暗藏切镜、时间码断档、片尾字幕过密、说话人未登记
    let raw_json = r#"```json
    {
      "title": "合身测试",
      "directorPlan": "合并前段寒暄，留出试穿停顿。",
      "shots": [
        {
          "shotNumber": 1,
          "sceneHeading": "内景·干洗店",
          "startSec": 0.0,
          "endSec": 5.0,
          "shotSize": "中景",
          "cameraMovement": "固定",
          "visualAction": "阿明试穿西装，随后切至爷爷特写看袖口。",
          "dialogue": [{"speaker": "老板娘", "line": "这件西装你放这里已经整整两个月了今天再不来取我真的要按店规收超期保管费了你知道吗孩子快试试看合不合身啊"}],
          "subtitleText": "本片献给所有在异乡打拼却依然把最体面的衣服留到重要日子才舍得穿的年轻人希望每一次出发都有人替你熨平衣领",
          "characters": ["阿明"]
        },
        {
          "shotNumber": 2,
          "sceneHeading": "内景·干洗店",
          "startSec": 7.5,
          "endSec": 12.0,
          "shotSize": "近景",
          "cameraMovement": "缓推",
          "visualAction": "袖口正好盖住腕骨。",
          "dialogue": []
        }
      ]
    }
    ```"#;
    let (title, plan, shots, p_warn) = parse_storyboard_reply(raw_json, "回退名").unwrap();
    assert_eq!(title, "合身测试");
    assert!(plan.contains("试穿停顿"));
    assert!(p_warn.is_empty());

    let lints = lint_storyboard(&shots, &comm);
    let codes: Vec<&str> = lints.iter().map(|w| w.code.as_str()).collect();
    assert!(codes.contains(&"dialogue_rate_overload"));
    assert!(codes.contains(&"subtitle_rate_overload"));
    assert!(codes.contains(&"hidden_multi_cut"));
    assert!(codes.contains(&"timecode_gap_or_overlap"));
    assert!(codes.contains(&"speaker_not_in_characters"));
    assert!(codes.contains(&"duration_budget_deviation"));

    // 无对白模式下包含台词报 error
    comm.sound = Some(SoundConstraint {
        no_dialogue: true,
        ..Default::default()
    });
    let silent_lints = lint_storyboard(&shots, &comm);
    assert!(silent_lints
        .iter()
        .any(|w| w.code == "dialogue_in_silent_mode" && w.severity == "error"));

    // 审读载荷绝不泄露 directorNote
    let sb = ShortFilmStoryboardRevision {
        storyboard_rev: 1,
        title: title.clone(),
        director_plan: plan,
        total_duration_sec: 12.0,
        core_assets: None,
        shots: sample_shots(),
        asset_roster: compute_asset_roster(&sample_shots()),
        raw_text: String::new(),
        parse_warnings: vec![],
        lint_warnings: vec![],
        content_sha256: "x".into(),
        origin: "llm_director".into(),
        edited_by_user: false,
        source_anchor: ProductionSourceAnchor {
            source_kind: "imported_script".into(),
            commission_rev: 1,
            commission_hash: "h".into(),
            selection_id: None,
            selection_content_sha256: None,
            brief_rev: None,
            brief_hash: None,
            script_rev: Some(1),
            script_content_sha256: Some("s".into()),
        },
        parent_storyboard_rev: None,
        note: None,
        created_at: "2027-01-01T00:00:00Z".into(),
        stale_branch: false,
        stale_reason: None,
        telemetry: None,
    };
    let rev_payload = build_review_payload(&ws, &comm, None, None, Some(&sb));
    assert!(!rev_payload.contains("注意灯光打在表盘反光上"));
    assert!(rev_payload.contains("老周摘下老花镜"));

    let (parsed_title, _) = parse_script_reply("《夜班修表》\n第一场", "默认");
    assert_eq!(parsed_title, "夜班修表");
    let (ov, strengths, findings) = parse_review_reply(
        r#"{"overallSummary":"整体可拍","strengths":["表针意象好"],"findings":[{"severity":"risk_to_verify","location":"S01","summary":"台词略紧","evidence":"5秒28字","suggestion":"拆镜"}]}"#,
    );
    assert_eq!(ov, "整体可拍");
    assert_eq!(strengths.len(), 1);
    assert_eq!(findings.len(), 1);
    clean_ws(&ws);
}

#[test]
fn storyboard_roundtrip_preserves_cuts_and_marks_budget_without_changing_shots() {
    use crate::novel::cut_length::DurationMode;
    let ws = temp_ws("p0-cuts");
    let mut comm = init_basic(&ws, "cuts", None).latest_commission.unwrap();
    let (_, _, mut shots, _) = parse_storyboard_reply(r#"{"shots":[
        {"shotId":"X","startSec":0,"endSec":0.755,"visualAction":"转身"},
        {"shotId":"X","startSec":0.756,"endSec":2.001,"visualAction":"跑开"}
    ]}"#, "测试").unwrap();
    super::prod_parser::normalize_shots(&mut shots);
    assert_ne!(shots[0].shot_id, shots[1].shot_id);
    assert_eq!(shots[0].end_sec, 0.755);
    assert_eq!(shots[1].duration_sec, 1.245);
    assert_eq!(super::compute_total_duration_sec(&shots), 2.001);
    comm.target_duration_sec = 2;
    comm.duration_mode = Some(DurationMode::Ceiling);
    let flagged = |c: &super::ShortFilmCommission, id: &str|
        lint_storyboard(&shots,c).iter().any(|w|w.code == id);
    assert!(flagged(&comm,"timecode_gap_or_overlap"));
    assert!(flagged(&comm,"duration_budget_deviation"));
    comm.target_duration_sec = 3;
    assert!(!flagged(&comm,"duration_budget_deviation"));
    comm.duration_mode = Some(DurationMode::Exact);
    assert!(flagged(&comm,"duration_budget_deviation"));
    clean_ws(&ws);
}
