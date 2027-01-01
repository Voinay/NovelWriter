//! 摄影切点和视频分组互相独立，终审以成稿为准。
use super::*;
use crate::drama::{
    director_payload,
    screenplay::{VERSION, VERSION_V2},
    staging,
};

fn plan(version: &str) -> Value {
    let a = json!({"beat_id":1,"source":"末班车已经开走","withhold":"末班车已经开走","action":"站牌在雨里晃"});
    let b = json!({"beat_id":2,"setup_beat":[1],"action":"露出空站台","evidence":"空站台","audience":"错过了"});
    json!({"director_version":version,"video_15s_blocks":[
        {"director_version":version, "beat_context":[a,b],"camera_shots":[
            {"beat_ids":[1],"shows":[1],"frame":"站牌在雨里晃","start_ms":0,"duration_ms":900},
            {"beat_ids":[2],"frame":"举起雨伞","start_ms":900,"duration_ms":1100}]},
        {"director_version":version,"beat_context":[b],"camera_shots":[
            {"beat_ids":[2],"frame":"伞沿离开画框","start_ms":0,"duration_ms":800},
            {"beat_ids":[2],"shows":[2],"frame":"空站台","start_ms":800,"duration_ms":1200},
            {"beat_ids":[2],"shows":[2],"frame":"她站定","start_ms":2000,"duration_ms":700}]}
    ]})
}
#[test]
fn hide_later_evidence_even_when_the_batch_ends_mid_beat() {
    for version in [VERSION, VERSION_V2] {
        let ep = plan(version);
        let blocks = ep["video_15s_blocks"].as_array().unwrap();
        let mut first = vec![staging::with_openings(
            blocks,
            0,
            director_payload::task(0, &blocks[0]),
        )];
        assert!(!translate(&ep, &mut first).is_empty());
        let shown = first[0].to_string();
        assert!(
            !shown.contains("末班车") && !shown.contains("空站台") && !shown.contains("错过了")
        );
        assert!(shown.contains("站牌在雨里晃") && shown.contains("举起雨伞"));
        assert_eq!(first[0]["观看顺序"][1]["未到揭示"], true);
        let mut next = vec![director_payload::translation(blocks, 1)];
        translate(&ep, &mut next);
        assert_eq!(next[0]["观看顺序"][0]["首次可辨镜"], 2);
        assert_eq!(next[0]["camera_shots"][1]["end_ms"], 2000);
        assert!(next[0].to_string().contains("空站台"));
        assert!(review(&ep).contains("[2,2,2]"));
        assert_eq!(ep, plan(version));
    }
}
#[test]
fn no_guess_when_shows_is_missing_or_unsupported() {
    for version in [VERSION_V2, "legacy"] {
        let mut ep = plan(version);
        for camera in ep["video_15s_blocks"][1]["camera_shots"]
            .as_array_mut()
            .unwrap()
        {
            camera["shows"] = json!([]);
        }
        let mut batch = vec![director_payload::translation(
            ep["video_15s_blocks"].as_array().unwrap(),
            1,
        )];
        let before = batch.clone();
        assert!(translate(&ep, &mut batch).is_empty());
        assert_eq!(batch, before);
        assert!(!review(&ep).contains("[2,2,"));
    }
}

#[test]
fn old_tasks_do_not_gain_null_fields_or_notes() {
    let mut ep = plan(VERSION_V2);
    ep["video_15s_blocks"]
        .as_array_mut()
        .unwrap()
        .push(json!({}));
    let mut rows = vec![
        json!({"block_index":3}),
        json!({"block_index":3,"beat_context":[{"beat_id":1}]}),
    ];
    let old = rows.clone();
    assert_eq!(translate(&ep, &mut rows), "");
    assert_eq!(rows, old);
}
