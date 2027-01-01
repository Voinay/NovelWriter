//! 使用虚拟探测数据和占位字节验证原生时间线，不运行生视频、合成或付费服务。
use super::*;
use crate::drama::music_versions;
use crate::novel::storage::{atomic_write_json, read_json_opt};
use std::fs;

fn probe(shot: &Shot) -> Value {
    json!({"duration":shot.length,"width":720,"height":1280,"decodable":true,"audioCodec":"aac"})
}

#[test]
fn story_window_holds_silence_and_never_loops() {
    let mut plan = super::tests::example();
    plan.music = Some(("original".into(), "配乐".into()));
    plan.window = Some(story::Window {
        start: 1.,
        end: 13.,
        quiet: vec![(4., 6.)],
    });
    let mut p = timeline::Probes::new();
    for s in &plan.shots {
        p.insert(s.id.clone(), probe(s));
    }
    p.insert("original".into(), json!({"duration":8,"audioCodec":"wav"}));
    let out = plan.assemble(&p).unwrap();
    let clips = out["tracks"][1]["clips"].as_array().unwrap();
    assert_eq!(clips.len(), 1);
    let track = &clips[0];
    assert_eq!(track["timelineStart"], 1.);
    assert_eq!(track["sourceOut"], 8.);
    let vol = track["volumePoints"].as_array().unwrap();
    for t in [3., 5.] {
        assert!(vol.iter().any(|v| v["t"] == t && v["gain"] == 0.))
    }
    assert!(vol.iter().any(|v| v["gain"].as_f64().unwrap() > 0.));
    assert!(vol
        .iter()
        .all(|v| !(3.0..=5.).contains(&v["t"].as_f64().unwrap()) || v["gain"] == 0.));
}

#[test]
fn local_effects_reanchor_once_not_at_preliminary_clock() {
    let mut plan = super::tests::example();
    let item = crate::audiobook::sfx_matcher::SfxEntry {
        name: "木门".into(),
        rel: "wood.wav".into(),
        path: "wood.wav".into(),
        kind: "oneshot".into(),
        triggers: vec!["关门".into()],
    };
    let items = [item];
    let mut meta = story::Intent {
        no_fx: false,
        planned: true,
        metadata: Some(json!({"effects":[{"name":"木门","anchor":"她关门","at_sec":12.2}]})),
    };
    let mut ep = json!({"video_15s_blocks":[{"camera_shots":[{"frame":"她关门。","start_ms":3000,"duration_ms":1500}]},{}]});
    let hits = story::align(&meta, &ep, &mut plan, &items, vec![]);
    assert_eq!(hits.len(), 1);
    assert!((3.0..4.5).contains(&hits[0].0 .0));
    assert!(hits[0].1);
    meta.metadata.as_mut().unwrap()["effects"][0]["foreground"] = json!(true);
    assert!(!story::align(&meta, &ep, &mut plan, &items, vec![])[0].1);
    ep["video_15s_blocks"][1]["beat_summary"] = json!("她关门");
    assert!(story::align(&meta, &ep, &mut plan, &items, vec![]).is_empty());
    ep["video_15s_blocks"][1] = json!({});
    ep["video_15s_blocks"][0]["sound_design"] = json!("全段无音效");
    assert!(story::align(&meta, &ep, &mut plan, &items, vec![]).is_empty());
    meta.no_fx = true;
    assert!(story::align(
        &meta,
        &ep,
        &mut plan,
        &items,
        vec![(1., 1., &items[0], false)]
    )
    .is_empty());
}

#[test]
fn selected_music_only_current_project_and_hash() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let dir = root.join("projects/mine");
    fs::create_dir_all(dir.join("chapters")).unwrap();
    fs::create_dir_all(dir.join("drama")).unwrap();
    for name in ["project.json", "story_bible.json"] {
        atomic_write_json(&dir.join(name), &json!({"project_mode":"ip_story"})).unwrap();
    }
    fs::write(dir.join("chapters/ch_001.md"), "他听见滴答声。").unwrap();
    let sheet = json!({"seconds":8,"idea":"慢","music":{"title":"滴答","start_sec":0,"end_sec":8,"prompt":"clock","quiet":[]},"effects":[]});
    crate::drama::story_score::seed_for_test(&dir, &sheet);
    let pack = read_json_opt(&dir.join("drama/music_pack.json")).unwrap();
    let track = pack["story_score"]["music"]["track_id"].as_str().unwrap();
    let file = music_versions::save(&dir, track, "wav", b"test-only", "滴答", "本地").unwrap();
    let opts = AiCanvasExportOptions {
        post_mode: Mode::Director,
        ..Default::default()
    };
    let ep = json!({"episodes":[{"video_15s_blocks":[{"duration_sec":8}]}]});
    let test = || prepare(&root, &dir, &ep, &opts);
    assert!(test().unwrap().unwrap().plan.music.is_none());
    music_versions::choose(&root, "mine", &file, true).unwrap();
    let plan = test().unwrap().unwrap().plan;
    assert_eq!(plan.music.unwrap().1, "滴答");
    fs::write(dir.join("drama/music").join(file), "changed").unwrap();
    assert!(test().is_err());
    fs::write(dir.join("chapters/ch_001.md"), "另一稿").unwrap();
    assert!(test().unwrap().unwrap().plan.music.is_none());
}

#[test]
fn secondary_foley_stays_below_accents_without_ducking_the_score() {
    let mut p = super::tests::example();
    p.music = Some(("bed".into(), "底乐".into()));
    let mut probes = timeline::Probes::new();
    for shot in &p.shots {
        probes.insert(shot.id.clone(), probe(shot));
    }
    for id in ["bed", "cue"] {
        probes.insert(id.into(), json!({"duration":14,"audioCodec":"wav"}));
    }
    let plain = p.assemble(&probes).unwrap();
    p.cues.push(Cue {
        id: "cue".into(),
        name: "纸张".into(),
        at: 4.,
        length: 0.5,
        ambience: false,
        detail: true,
        offset: 0.,
        after_action: false,
        tail: None,
    });
    let background = p.assemble(&probes).unwrap();
    p.cues[0].detail = false;
    let accent = p.assemble(&probes).unwrap();
    let gain = |p: &Value| {
        p["tracks"][2]["clips"][0]["volumePoints"][1]["gain"]
            .as_f64()
            .unwrap()
    };
    assert!(gain(&background) > 0. && gain(&background) < gain(&accent) / 3.);
    assert_eq!(plain["tracks"][1], background["tracks"][1]);
    assert_ne!(plain["tracks"][1], accent["tracks"][1]);
}

fn on_edge() -> (
    Plan,
    Value,
    story::Intent,
    crate::audiobook::sfx_matcher::SfxEntry,
) {
    let mut plan = super::tests::example();
    plan.shots[0].dialogue = false;
    let ep = json!({"video_15s_blocks":[
        {"entry_scene_ids":["scene-a"],"row_id":"x","camera_shots":[
            {"frame":"她关门。","start_ms":11000,"duration_ms":1000}]},
        {"entry_scene_ids":["scene-a"],"continuity_mode":"continue_tail","relay_from_block_index":1,
         "relay_from_block_key":"x","narrative_time":"sequential","camera_shots":[
            {"frame":"他抬眼。","start_ms":0,"duration_ms":900},{"frame":"他开始走动。","start_ms":900,"duration_ms":1100}]}
    ]});
    let meta = story::Intent {
        no_fx: false,
        planned: true,
        metadata: Some(json!({"effects":[{"name":"木门","anchor":"她关门","carry_tail":true}]})),
    };
    let item = crate::audiobook::sfx_matcher::SfxEntry {
        name: "木门".into(),
        rel: "wood.wav".into(),
        path: "wood.wav".into(),
        kind: "oneshot".into(),
        triggers: vec!["关门".into()],
    };
    (plan, ep, meta, item)
}

#[test]
fn natural_tail_survives_retiming_once_and_stops_before_the_next_cut() {
    let (mut plan, ep, meta, item) = on_edge();
    let items = [item];
    let hits = story::align(
        &meta,
        &ep,
        &mut plan,
        &items,
        vec![(11.8, 0.2, &items[0], false)],
    );
    let ((at, _, _, _), detail, tail) = hits[0];
    assert!(tail.is_some());
    let mut probes = timeline::Probes::new();
    for shot in &plan.shots {
        probes.insert(shot.id.clone(), probe(shot));
    }
    probes.insert("hit".into(), json!({"duration":3.0,"audioCodec":"wav"}));
    plan.cues.push(Cue {
        id: "hit".into(),
        name: "木门".into(),
        at,
        length: 2.4,
        ambience: false,
        detail,
        offset: 0.1,
        after_action: false,
        tail,
    });
    timing::align(&mut plan, 0, &[(10.8, 100.), (11.75, 10.)]);
    assert_eq!(plan.cues[0].at, 11.75);
    let get = |p: &Plan, probes: &timeline::Probes| {
        let doc = p.assemble(probes).unwrap();
        let clips = doc["tracks"][1]["clips"].as_array().unwrap();
        assert_eq!(clips.len(), 1);
        let fx = &clips[0];
        fx["timelineStart"].as_f64().unwrap() + fx["sourceOut"].as_f64().unwrap()
            - fx["sourceIn"].as_f64().unwrap()
    };
    assert!((get(&plan, &probes) - 12.9).abs() < 1e-6);
    assert_eq!(
        plan.assemble(&probes).unwrap(),
        plan.assemble(&probes).unwrap()
    );
    let mut other = plan.clone();
    let mut second = other.cues[0].clone();
    second.at = 12.15;
    second.tail = None;
    other.cues.push(second);
    tails::bound(&mut other, &[0., 12.], 14.);
    assert!((other.cues[0].length - 0.4).abs() < 1e-6);
    plan.cues[0].tail = None;
    assert!((get(&plan, &probes) - 12.).abs() < 1e-6);
    plan.cues[0].tail = tail;
    probes.get_mut("hit").unwrap()["duration"] = json!(0.2);
    assert!((get(&plan, &probes) - 11.85).abs() < 1e-6);
}

#[test]
fn carry_is_opt_in_adjacent_and_never_inferred_from_music_alone() {
    let (mut p, ep, intent, item) = on_edge();
    let cue = &intent.metadata.as_ref().unwrap()["effects"][0];
    let permit = |ep: &Value, p: &Plan| tails::permit(ep, p, cue, &item, 11.75).is_some();
    assert!(permit(&ep, &p));
    assert!(tails::permit(&ep, &p, &json!({"anchor":"她关门"}), &item, 11.75).is_none());
    for (k, v) in [
        ("entry_scene_ids", json!(["scene-b"])),
        ("continuity_mode", json!("independent")),
        ("relay_from_block_index", json!(0)),
        ("relay_from_block_key", json!("wrong")),
        ("narrative_time", json!("time_skip")),
        ("sound_design", json!("全段静默")),
        ("camera_shots", json!([])),
    ] {
        let mut other = ep.clone();
        other["video_15s_blocks"][1][k] = v;
        assert!(!permit(&other, &p), "{k}");
    }
    for (action, expected) in [("无配乐", true), ("全段静音", false)] {
        let mut other = ep.clone();
        other["bgm_cue_sheet"] = json!({"cues":[{"block_id":"T02","action":action}]});
        assert!(cues::quiet(&other, &other["video_15s_blocks"][1], 1));
        assert_eq!(permit(&other, &p), expected);
    }
    p.shots[1].dialogue = true;
    assert!(!permit(&ep, &p));
}

#[test]
fn post_uses_only_safe_director_trims_and_cumulative_frame_edges() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let base = json!({"duration_sec":4,"generation_duration_sec":4,"target_duration_sec":2.2,
        "trim_hint":{"policy":"keep_head"}});
    let mut tail = base.clone();
    tail["trim_hint"]["policy"] = json!("keep_tail");
    let mut talking = base.clone();
    talking["dialogue_lines"] = json!([{"line":"到了。"}]);
    let mut busy = base.clone();
    busy["physical_events"] =
        json!([{"camera_cut_policy":"avoid_during_action","start_sec":2,"end_sec":3}]);
    let mut tasks = vec![base.clone(), tail, talking, busy];
    tasks.extend(vec![base; 10]);
    let drama = json!({"episodes":[{"video_15s_blocks":tasks}]});
    let opts = AiCanvasExportOptions {
        post_mode: Mode::Effects,
        ..Default::default()
    };
    let plan = prepare(root, root, &drama, &opts).unwrap().unwrap().plan;
    assert_eq!(plan.summary.seconds, 34.4);
    let mut probes = timeline::Probes::new();
    for s in &plan.shots {
        let mut v = probe(s);
        v["duration"] = json!(s.requested);
        probes.insert(s.id.clone(), v);
    }
    let out = plan.assemble(&probes).unwrap();
    let clips = out["tracks"][0]["clips"].as_array().unwrap();
    assert_eq!(clips[0]["sourceIn"], 0.);
    assert!(clips[1]["sourceIn"].as_f64().unwrap() > 1.7);
    for c in &clips[2..4] {
        assert_eq!(c["sourceIn"], 0.);
        assert_eq!(c["sourceOut"], 4.);
    }
    let mut end = 0.;
    for (clip, s) in clips.iter().zip(&plan.shots) {
        assert!((clip["timelineStart"].as_f64().unwrap() - s.start).abs() <= 0.5 / 24. + 1e-6);
        end = clip["timelineStart"].as_f64().unwrap() + clip["sourceOut"].as_f64().unwrap()
            - clip["sourceIn"].as_f64().unwrap();
    }
    assert!((end - plan.summary.seconds).abs() <= 0.5 / 24. + 1e-6);
    probes.get_mut(&plan.shots[0].id).unwrap()["duration"] = json!(5.);
    assert!(plan.assemble(&probes).is_err());
}
