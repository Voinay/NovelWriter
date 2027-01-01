//! 跨阶段修订只授权一拍。输入锁、静默、资产与声音编号均由程序核对。
use super::*;
use std::collections::BTreeMap;

fn documents() -> BTreeMap<String, Value> {
    let writer = json!({"beats":[{"action":"阿琴低声说“慢一点”"},{"lines":[{"line":"好"}]}]});
    let plan = json!({"tasks":[{"camera_shots":[{"beat_ids":[1],"frame":"阿琴轻声说『慢一点』","visible":["阿琴"],"duration_ms":3300}]},
        {"camera_shots":[{"beat_ids":[2],"voices":[{"line_id":1}]}]}]});
    let row =
        json!({"blocks":[{"block_index":1,"shots":[{"shot":1,"segments":[{"ref":"char-011"}," looks back."]}]}]});
    let audit = json!({"director_conflicts":[{"block_index":1,"beat_id":1,"reason":"锁定声音槽为空，补齐原声『慢一点』"}]});
    [
        ("drama_screenplay_ep08", writer),
        ("drama_ep08", plan),
        ("drama_ep08_shots_b1", row),
        ("drama_critic_ep08", audit),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v))
    .collect()
}

fn patch() -> Value {
    json!({"edits":[{"path":"/speech","value":{"speaker":"阿琴","receiver":"伙伴","line":"慢一点","mode":"sync"}},
        {"path":"/render/shots/0/segments","value":[{"ref":"char-011"}," speaks. ",{"voice":"V1"}]}]})
}

const SOURCE: &str = "阿琴说：“慢一点。”";
#[test]
fn insert_shifts_other_voices_without_changing_words() {
    let mut d = documents();
    let t = handoff::Ticket::new(&d, 8, SOURCE, &Default::default()).unwrap();
    t.apply(&mut d, patch()).unwrap();
    let tasks = &d["drama_ep08"]["tasks"];
    assert_eq!(tasks[0]["camera_shots"][0]["voices"][0]["line_id"], 1);
    assert_eq!(tasks[1]["camera_shots"][0]["voices"][0]["line_id"], 2);
    assert_eq!(d["drama_screenplay_ep08"]["beats"][1]["lines"][0]["line"], "好");
}
#[test]
fn unsupported_changes_are_atomic() {
    for (path, value) in [
        ("/edits/0/value/line", json!("改词")),
        ("/edits/0/value/speaker", json!("陌生人")),
        ("/edits/0/path", json!("/task/camera_shots/0/duration_ms")),
        ("/edits/1/value/0/ref", json!("char-007")),
    ] {
        let mut d = documents();
        let t = handoff::Ticket::new(&d, 8, SOURCE, &Default::default()).unwrap();
        let mut edits = patch();
        *edits.pointer_mut(path).unwrap() = value;
        assert!(t.apply(&mut d, edits).is_err());
        assert_eq!(d, documents());
    }
}
#[test]
fn shared_beat_silent_reading_or_locked_stage_cannot_get_new_speech() {
    let check = |d: &_| handoff::Ticket::new(d, 8, SOURCE, &Default::default()).is_none();
    let mut d = documents();
    d.get_mut("drama_ep08").unwrap()["tasks"][1]["camera_shots"][0]["beat_ids"] = json!([1, 2]);
    assert!(check(&d));
    let mut d = documents();
    d.get_mut("drama_screenplay_ep08").unwrap()["beats"][0]["action"] = json!("阿琴默读“慢一点”");
    assert!(check(&d));
    d.remove("drama_screenplay_ep08");
    assert!(check(&d));
    let cfg = ScriptCompileConfig {
        adaptation_goal: Some(crate::novel::adaptation_goal::AdaptationGoal::Silent),
        ..Default::default()
    };
    assert!(handoff::Ticket::new(&documents(), 8, SOURCE, &cfg).is_none());
    assert!(handoff::Ticket::new(&documents(), 8, "无人说话", &Default::default()).is_none());
}

#[test]
fn restored_voice_preserves_event_and_rejects_insufficient_slack() {
    let cfg = ScriptCompileConfig {
        duration_exact: true,
        target_episode_sec: 10,
        ..Default::default()
    };
    let plan = json!({"tasks":[{"camera_shots":[{"duration_ms":4600}]},
         {"camera_shots":[{"duration_ms":5400,"physical_events":[{"end_ms":4750}]}]}]});
    let mut ep = json!({"video_15s_blocks":[
         {"generation_duration_sec":5,"target_duration_sec":5,"dialogue_lines":[{"line":"好"}],"final_hold_ms":400,"camera_shots":[{"duration_ms":5000,"final_hold_ms":400}]},
         {"generation_duration_sec":6,"target_duration_sec":5.4,"trim_hint":{"policy":"keep_head","target_duration_sec":5.4},"dialogue_lines":[],"camera_shots":[{"duration_ms":5400,"voices":[]}]}]});
    let trial = |v: &Value| rehearse_length::restore_speech(&cfg, v, &ep, 0);
    let (out, _) = trial(&plan).unwrap();
    assert_eq!(out["tasks"][1]["camera_shots"][0]["duration_ms"], 5000);
    let mut unsafe_plan = plan.clone();
    unsafe_plan["tasks"][1]["camera_shots"][0]["physical_events"][0]["end_ms"] = json!(4900);
    assert!(trial(&unsafe_plan).is_none());
    unsafe_plan["tasks"][1]["camera_shots"][0]["silent_ms"] = json!(150);
    assert!(trial(&unsafe_plan).is_none());
    ep["video_15s_blocks"][1]["dialogue_lines"] = json!([{"line":"请进"}]);
    assert!(rehearse_length::restore_speech(&cfg, &plan, &ep, 0).is_none());
}
