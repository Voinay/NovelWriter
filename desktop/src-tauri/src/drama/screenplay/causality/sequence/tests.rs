//! 区分跨任务叙事时长、镜内延迟、非线性叙述以及修订后已消失的疑点。
use super::*;

fn fixture() -> Value {
    json!({"director_version":VERSION_V2,"screenplay":{"beats":[
        {"beat_id":1,"source":"先亮灯，再开闸。"},
        {"beat_id":2,"source":"他后退。"},
        {"beat_id":3,"source":"半秒后，风扇开始转动。","setup_beat":[1,2]}]},
        "video_15s_blocks":[
        {"target_duration_sec":1.5,"generation_duration_sec":4,"narrative_time":"sequential",
         "camera_shots":[{"beat_ids":[1],"duration_ms":1500,"start_ms":0}],
         "prompt":"detailed_description: [Shot 1] The signals flash in exact sync.\noverall_soundscape: fan"},
        {"target_duration_sec":3,"generation_duration_sec":4,"narrative_time":"sequential",
         "camera_shots":[{"beat_ids":[2],"duration_ms":1200,"start_ms":0},
           {"beat_ids":[3],"duration_ms":1800,"start_ms":1200}]}]})
}

#[test]
fn uses_narrative_time_across_tasks_and_leaves_creative_choices_open() {
    let mut ep = fixture();
    let original = ep.clone();
    let items = notes(&ep);
    assert_eq!(items.len(), 2);
    assert!(items[0].contains("同步"));
    assert!(items[1].contains("1200–4500"));
    assert!(brief(&ep).contains("成片2700–4500"));
    assert_eq!(original, ep);
    assert!(rehearsal(&ep["screenplay"], true).contains("500毫秒"));
    assert!(rehearsal(&ep["screenplay"], false).is_empty());
    ep["director_version"] = json!("screenplay/1");
    assert!(notes(&ep).is_empty() && brief(&ep).is_empty());
}

#[test]
fn does_not_force_clock_on_inserts_ambiguous_beats_or_in_shot_delay() {
    for mode in ["flashback", "insert", "time_skip", "simultaneous"] {
        let mut ep = fixture();
        ep["video_15s_blocks"][0]["narrative_time"] = json!(mode);
        assert_eq!(notes(&ep).len(), 1);
    }
    let mut ep = fixture();
    ep["screenplay"]["beats"][2]["source"] = json!("电门合上。半秒后，风扇转动。");
    assert_eq!(notes(&ep).len(), 1);
    let mut ep = fixture();
    ep["video_15s_blocks"][1]["camera_shots"][0]["beat_ids"] = json!([1, 2]);
    assert_eq!(notes(&ep).len(), 1);
    let mut ep = fixture();
    ep["screenplay"]["beats"][2]["source"] = json!("两秒后，风扇转动。");
    assert_eq!(notes(&ep).len(), 1);
}

#[test]
fn reads_only_adopted_body_and_recognizes_fractional_units() {
    assert_eq!(delay("过了1.25秒，按钮亮起。"), Some(1250));
    assert_eq!(delay("After 350 ms, it opens."), Some(350));
    assert_eq!(delay("十秒之后才发现。"), Some(10000));
    assert_eq!(delay("两年以后。"), None);
    assert_eq!(delay("2秒，镜头长度。"), None);
    assert_eq!(delay("two seconds later"), Some(2000));
    for body in [
        "not in exact sync",
        "并非同步",
        "<d>同时</d>",
        "one then the other",
    ] {
        let mut ep = fixture();
        ep["video_15s_blocks"][0]["prompt"] = json!(format!(
            "summary: in sync\ndetailed_description: [Shot 1] {body}\noverall_soundscape: 同时"
        ));
        assert_eq!(notes(&ep).len(), 1);
    }
}
