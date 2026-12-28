//! 用无项目依赖的场景回归剧本证据、同镜声画时序和真实切点。
use super::{
    tests::{kitchen, project},
    *,
};

fn reveal() -> (Value, Value) {
    let (mut doc, mut plan) = kitchen();
    doc["beats"][0]["lines"][0]["voice_source_type"] = json!("named_offscreen");
    plan["tasks"][0]["camera_shots"] = json!([{
        "visible":["母亲","女儿"], "beat_ids":[1], "frame":"先听母亲的声音，后来才见她进门","purpose":"女儿先听到","duration_ms":6000,
        "voices":[{"line_id":1,"mode":"offscreen","reveal":{"start_ms":100,"end_ms":3100,"enter_ms":3300}}]
    }]);
    (doc, plan)
}

#[test]
fn reveal_and_audible_constraints_survive_to_prompt() {
    let (doc, plan) = reveal();
    let (mut ep, _) = project(&doc, plan).unwrap();
    ep["director_version"] = json!(VERSION);
    let block = &mut ep["video_15s_blocks"][0];
    let prompt=native::expand(block,"detailed_description: [Shot 1] Her daughter waits. [[V1]] A figure enters.\noverall_soundscape: rain.".into());
    assert!(prompt.contains("appears only after the line at 3.300s"));
    assert_eq!(block["camera_cut_points"], json!([]));
    block["prompt"] = json!(prompt);
    assert!(native::conflicts(&mut ep).is_empty());
    ep["video_15s_blocks"][0]["prompt"] = json!(prompt.replace("3.300s", "2.100s"));
    assert!(!native::conflicts(&mut ep).is_empty());
}

#[test]
fn entering_on_a_line_needs_hidden_mouth_and_cannot_bypass_exclusions() {
    let (doc, mut plan) = reveal();
    for w in [
        json!(null),
        json!({"start_ms":20,"end_ms":1000,"enter_ms":6000}),
        json!({"start_ms":20,"end_ms":1000,"enter_ms":900}),
        json!({"start_ms":200,"end_ms":100,"enter_ms":500}),
    ] {
        plan["tasks"][0]["camera_shots"][0]["voices"][0]["reveal"] = w;
        assert!(project(&doc, plan.clone()).is_err());
    }
    plan["tasks"][0]["camera_shots"][0]["voices"][0]["reveal"] =
        json!({"start_ms":0,"end_ms":3500,"enter_ms":2000,"mouth_hidden":true});
    assert!(project(&doc, plan.clone()).is_ok());
    plan["tasks"][0]["forbid_entities"] = json!(["母亲"]);
    assert!(project(&doc, plan).is_err());
}

#[test]
fn evidence_must_exist_in_the_play_and_reach_the_correct_shot() {
    let (mut doc, mut plan) = kitchen();
    doc["beats"][0]["evidence"] = json!("她没有回答");
    assert!(script(&mut doc, "窗户", 18).is_err());
    doc["beats"][0]["evidence"] = json!("擦了三遍");
    script(&mut doc, "窗户", 18).unwrap();
    assert!(project(&doc, plan.clone()).is_err());
    plan["tasks"][0]["camera_shots"][0]["shows"] = json!([1]);
    assert!(project(&doc, plan.clone()).is_err());
    plan["tasks"][0]["camera_shots"][0]["shows"] = json!([]);
    plan["tasks"][0]["camera_shots"][1]["shows"] = json!([1]);
    let (mut ep, _) = project(&doc, plan).unwrap();
    let mut ctx = json!({});
    add_context(&ep["video_15s_blocks"][0], &mut ctx);
    assert_eq!(ctx["beat_context"][0]["evidence"], "擦了三遍");
    assert_eq!(ctx["camera_shots"][1]["shows"], json!([1]));
    ep["screenplay"] = doc;
    ep["director_version"] = json!(VERSION);
    ep["screenplay"]["beats"][0]["source_conflict"] = json!("归属不明");
    assert!(native::conflicts(&mut ep)
        .iter()
        .any(|s| s.contains("归属不明")));
}

#[test]
fn unmarked_beats_and_dense_action_reach_the_critic_without_forcing_cuts() {
    let (mut doc, mut plan) = reveal();
    doc["beats"][0]["pov"] = json!("仅女儿");
    plan["tasks"][0]["physical_events"] = json!([
        {"event_id":"a","start_sec":0,"end_sec":1},
        {"event_id":"b","start_sec":1,"end_sec":2},
        {"event_id":"c","start_sec":2,"end_sec":6}
    ]);
    let (mut ep, _) = project(&doc, plan).unwrap();
    ep["screenplay"] = doc;
    ep["director_version"] = json!(VERSION);
    let task = &ep["video_15s_blocks"][0];
    assert_eq!(task["camera_shots"].as_array().unwrap().len(), 1);
    assert!(task["direction_review"].to_string().contains("同时发生"));
    assert!(task["direction_review"]
        .to_string()
        .contains("3 个物理事件"));
    assert!(source_context(&ep, "擦完窗户，她还坐着。").contains("她还坐着"));
}

#[test]
fn only_correlated_terminal_previews_are_removed() {
    let block = json!({"director_version":VERSION,"transition":"硬切傍晚外景"});
    let prompt = |s: &str| {
        format!("detailed_description: [Shot 1] Hold on her hand {s}\noverall_soundscape: room.")
    };
    for s in [
        "before the hard cut to the lamps dimming at dusk.",
        "for the cut to evening.",
    ] {
        let p = native::clean_transition(&block, prompt(s));
        assert!(p.contains("hand.\n"));
        assert!(!p.contains("cut"));
    }
    for s in [
        "Cut to dusk.",
        "for the cut to morning.",
        "before the cut to dusk. He enters.",
        "before the cut to dusk. [Shot 2] She turns.",
        "<d>[English] before the cut to dusk.</d>",
    ] {
        assert_eq!(native::clean_transition(&block, prompt(s)), prompt(s));
    }
    let old = prompt("for the cut to dusk.");
    assert_eq!(native::clean_transition(&json!({}), old.clone()), old);
    let p = native::clean_transition(
        &block,
        prompt("then jump cut to the hall before the cut to dusk."),
    );
    assert_eq!(
        crate::drama::prompt_metrics::count_explicit_cut_markers(&p),
        1
    );
}

#[test]
fn independent_entry_is_not_a_camera_cut() {
    let mut b=json!({"director_version":VERSION,"continuity_mode":"independent","opening_frame_mode":"in_medias_res"});
    let text="detailed_description: [Shot 1] Hard cut straight into a close shot. Hard cut to her hand. [Shot 2] Hard cut to him.\noverall_soundscape: rain.";
    let cleaned=native::clean_transition(&b,text.into());
    assert_eq!(cleaned,text.replacen("Hard cut straight into","Open on",1));
    for (k,v) in [("continuity_mode",json!("continue_tail")),("relay_from_block_index",json!(1)),("opening_frame_mode",json!("relay_tail"))] {
        let original=b.clone(); b[k]=v;
        assert_eq!(native::clean_transition(&b,text.into()),text);
        b=original;
    }
}
