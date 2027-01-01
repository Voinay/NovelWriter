//! 短片本地交付回归。用文本与虚拟探测值验证主轨、字幕和关键选项，绝不生成素材。
use super::*;
use crate::files::post::{film::is_card, tests::exercise_film};

fn card(start: f64, end: f64) -> FilmStoryboardShot {
    FilmStoryboardShot {
        shot_id: "S02".into(),
        shot_number: 2,
        scene_heading: "片中".into(),
        visual_action: "静态黑底".into(),
        start_sec: start,
        end_sec: end,
        duration_sec: end - start,
        subtitle_text: "第二幕\n十年后".into(),
        reference_intent: Some(serde_json::from_value(json!({"noVisualRefsNeeded":true})).unwrap()),
        ..Default::default()
    }
}

#[test]
fn card_requires_clear_action_and_no_performance() {
    let mut c = card(1., 5.);
    assert!(is_card(&c));
    c.visual_action = "黑底，小镇逐渐显现".into();
    assert!(!is_card(&c));
    c.visual_action = "黑底".into();
    c.dialogue = sample_shots().remove(0).dialogue;
    assert!(!is_card(&c));
    c.dialogue.clear();
    c.reference_intent = None;
    assert!(!is_card(&c));
}

#[test]
fn timecode_survives_cards_rounding_and_native_import() {
    let mut shots = sample_shots();
    shots[0].end_sec = 4.5;
    shots[0].duration_sec = 4.5;
    shots[0].subtitle_text = "旧时".into();
    shots[1].shot_number = 3;
    shots[1].shot_id = "S03".into();
    shots[1].start_sec = 22.5;
    shots[1].end_sec = 28.5;
    shots.insert(1, card(4.5, 22.5));
    let (ws, mut i) = setup(shots);
    i.aspect = "16:9".into();
    i.options.visual_style = "水墨手绘".into();
    i.music = false;
    i.voices = false;
    let p = preflight(ws.path(), &i).unwrap();
    assert_eq!((p.card_count, p.caption_count, p.requested_sec), (1, 1, 11));
    assert_eq!(p.visual_style, "水墨手绘");
    let m = prepare(ws.path(), &i).unwrap();
    let timeline = exercise_film(m.post.as_ref().unwrap());
    let clips = &timeline["tracks"][0]["clips"];
    assert_eq!(clips[0]["sourceOut"], 4.5);
    assert_eq!(clips[1]["textStyle"]["content"], "第二幕\n十年后");
    assert_eq!(clips[2]["timelineStart"], 22.5);
    assert_eq!(timeline["tracks"][1]["clips"][0]["textStyle"]["content"], "旧时");
    let r = publish(ws.path(), &i, m).unwrap();
    assert_eq!(r.target_sec, 28.5);
    assert!(r.post.is_some());
    let pack = unpack(&r.path);
    let record = &pack["video-editor.json"]["records"][0];
    assert_eq!(record["output"]["width"], 1920);
    assert_eq!(record["tracks"][1]["clips"][1]["fileName"], "文字");
    assert_eq!(record["tracks"][1]["clips"][1]["timelineStart"], 4.5);
    assert_eq!(
        pack["project.json"]["defaultSettings"]["visualStyle"]["prompt"],
        "水墨手绘"
    );
    assert_eq!(p.resolution, "768P");
    assert!(pack["project.json"]["defaultSettings"]["generation"]
        .get("videoResolution")
        .is_none());
    assert_eq!(r.tasks, 2);
}

#[test]
fn model_controls_are_checked_locally_and_script_only_skips_post() {
    let (ws, mut i) = setup(sample_shots());
    i.options.resolution = "2K".into();
    let p = preflight(ws.path(), &i).unwrap();
    assert_eq!(p.resolution, "2K");
    i.dialect = "happywan".into();
    assert!(preflight(ws.path(), &i).is_err());
    i.options.resolution = "720p".into();
    assert_eq!(preflight(ws.path(), &i).unwrap().resolution, "720p");
    i.format = "script".into();
    let m = prepare(ws.path(), &i).unwrap();
    assert!(m.post.is_none());
}

#[test]
fn local_audio_preserves_silent_beats_and_never_loops() {
    let mut shots = sample_shots();
    shots[0].music_cue = "无配乐".into();
    shots[1].music_cue = "轻快".into();
    let (ws, mut i) = setup(shots);
    i.music = false;
    i.voices = false;
    i.options.local_sound = true;
    i.dialect = "happywan".into();
    i.options.resolution = "720p".into();
    let m = prepare(ws.path(), &i).unwrap();
    let prepared = m.post.as_ref().unwrap();
    assert!(prepared.media.is_empty());
    let edit = crate::files::post::tests::film_with_sound(prepared);
    let tracks = edit["tracks"].as_array().unwrap();
    let clips = |id: &str| {
        tracks.iter().find(|t| t["id"] == id).unwrap()["clips"]
            .as_array()
            .unwrap()
    };
    assert_eq!(clips("music").len(), 1);
    let score = &clips("music")[0];
    assert_eq!(score["sourceOut"], 7.);
    let points = score["volumePoints"].as_array().unwrap();
    assert!(points
        .iter()
        .filter(|pt| pt["t"].as_f64().unwrap() <= 5.)
        .all(|pt| pt["gain"] == 0.));
    assert!(points.iter().any(|pt| pt["gain"].as_f64().unwrap() > 0.));
    assert_eq!(clips("foley")[0]["timelineStart"], 1.5);
    assert_eq!(clips("foley")[0]["sourceIn"], 0.1);
    let r = publish(ws.path(), &i, m).unwrap();
    assert_eq!(
        unpack(&r.path)["project.json"]["defaultSettings"]["generation"]["videoResolution"],
        "720p"
    );
}
