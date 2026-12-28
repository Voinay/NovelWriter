//! 立项意图回归。只使用本地合成数据，不访问模型。
use super::*;
use crate::novel::writing_rules::resolve_seed_domain_data;

fn pack() -> Value {
    let cards:Vec<_>=TIERS.iter().map(|tier|json!({
        "tier":tier,"recommended":*tier==TIERS[0],"working_title":tier,
        "one_line_irony":"我在回忆里重遇旧友","protagonist_job_and_plight":"第一人称的我",
        "opening_150_scene_slice":"我心想，“除夕那晚，谁等过我？”",
        "rule_teeth_and_loophole":"信只能读一次","iceberg_secret_do_not_dump_early":"寄件人是谁"
    })).collect();
    json!({"cards":cards})
}

#[test]
fn keep_subject_when_route_missing_or_degraded() {
    let p = CreationProfile::default();
    let route = json!({"degraded":true,"quadrant":"Q1_VAGUE_GENERATE"});
    assert_eq!(scope(&route, &p), "anchored");
    assert!(!allow_seeds("anchored", false));
    let (domain, bank) = resolve_seed_domain_data(None, "auto", "小狗把多余的一把伞留给明天的自己");
    assert!(domain.is_empty() && bank.is_null());
    assert!(
        resolve_seed_domain_data(None, "ip_brand_theater", "校园导览")
            .0
            .is_empty()
    );
}

#[test]
fn preserve_serial_and_explicit_short_format() {
    let p = CreationProfile {
        planned_total_chapters: 72,
        ..Default::default()
    };
    let serial = scope(&Value::Null, &p);
    assert_eq!(serial, "serial");
    assert!(allow_seeds(serial, false));
    assert_eq!(
        resolve_seed_domain_data(None, "auto", "宗门炼丹").0,
        "xianxia"
    );
    assert!(guidance(serial, "Q2_CLICHE_MUTATE", &p).contains("72"));
    let short = scope(&json!({"scope":"compact"}), &p);
    assert!(!allow_seeds(short, true));
    assert!(!guidance(short, "Q1_VAGUE_GENERATE", &p).contains("前三章"));
}

#[test]
fn retain_edit_clear_and_restore_old_sessions() {
    let mut s = json!({"last_refresh_feedback":"叙述人不露面"});
    assert_eq!(retained(Some(&s), None), "叙述人不露面");
    s["creative_brief"] = json!(retained(Some(&s), Some(" 保留双主角 ")));
    let restored: Value = serde_json::from_str(&s.to_string()).unwrap();
    assert_eq!(retained(Some(&restored), None), "保留双主角");
    assert_eq!(retained(Some(&s), Some(" ")), "");
    s["creative_brief"] = json!("");
    assert_eq!(retained(Some(&s), None), "");
}

#[test]
fn only_author_approved_notes_cross_the_handoff() {
    let s = json!({"raw_input":"孤独的灯塔","creative_brief":"全年无对白","cards_pack":pack()});
    let fb = retained(Some(&s), None);
    let request = with_notes("孤独的灯塔", &fb, "只试三种季节");
    assert!(request.contains("只试三种季节") && request.contains(&fb));
    let mix = approval(&s, TIERS[0], &fb, "保留B的人物");
    assert!(mix.contains("保留B的人物") && mix.contains(TIERS[1]) && !mix.contains(TIERS[0]));
    for note in [
        mix,
        approval(&s, "ORIGINAL", &fb, ""),
        writing_note("孤独的灯塔", &fb),
    ] {
        assert!(
            note.contains("孤独的灯塔") && note.contains(&fb) && !note.contains("只试三种季节")
        );
    }
    assert!(!writing_note(&"后文".repeat(501), &fb).contains("后文"));
}

#[test]
fn validate_structure_without_banning_quotes_or_first_person() {
    assert!(validate(pack()).is_ok());
    let mut bad = pack();
    bad["cards"][2]["recommended"] = json!(true);
    assert!(validate(bad).is_err());
    let mut bad = pack();
    bad["cards"][0]["tier"] = json!(TIERS[1]);
    assert!(validate(bad).is_err());
    let mut bad = pack();
    bad["cards"][0]["opening_150_scene_slice"] = json!(" ");
    assert!(validate(bad).is_err());
    assert!(validate(json!({"cards":[]})).is_err());
}

#[test]
fn invalid_tier_never_falls_back_to_other_story() {
    let s = json!({"cards_pack":pack()});
    assert_eq!(pick(&s, "C").unwrap().unwrap()["tier"], TIERS[2]);
    assert_eq!(pick(&s, "ORIGINAL").unwrap(), None);
    for id in ["", "换", "C_INVALID", "D"] {
        assert!(pick(&s, id).is_err());
    }
}

#[test]
fn short_story_requires_result_and_keeps_legacy_reader() {
    let mut p = pack();
    assert!(accept(p.clone(), true).is_err());
    for card in p["cards"].as_array_mut().unwrap() {
        card["complete_scene"] =
            json!({"setup":"灯灭。","turn":"船发出信号。","outcome":"岸上举起一盏灯。"});
    }
    let saved = accept(p.clone(), true).unwrap();
    assert_eq!(
        saved["cards"][1]["opening_150_scene_slice"],
        "灯灭。\n船发出信号。\n岸上举起一盏灯。"
    );
    assert!(saved["cards"][1].get("complete_scene").is_none());
    p["cards"][0]["complete_scene"]["outcome"] = json!("船发出信号。");
    assert!(accept(p, true).is_err());
    assert!(!card_prompt("", "", false).contains("complete_scene"));
}

#[test]
fn clearing_last_creative_brief_persists_without_resurrecting() {
    let ws = std::env::temp_dir().join(format!("nw_brief_clear_{}", uuid::Uuid::new_v4()));
    let proj = ws.join("projects/clear_demo");
    std::fs::create_dir_all(&proj).unwrap();
    crate::novel::storage::atomic_write_json(
        &proj.join("premise_session.json"),
        &json!({"status":"CARDS_READY","creative_brief":"全程无对白","last_refresh_feedback":"全程无对白"}),
    )
    .unwrap();
    let updated = save_premise_brief(&ws, "clear_demo", "   ").unwrap();
    assert_eq!(updated["creative_brief"], "");
    assert_eq!(updated["last_refresh_feedback"], "");
    let reloaded = crate::novel::storage::read_json_opt(&proj.join("premise_session.json")).unwrap();
    assert_eq!(retained(Some(&reloaded), None), "");
    let _ = std::fs::remove_dir_all(ws);
}
