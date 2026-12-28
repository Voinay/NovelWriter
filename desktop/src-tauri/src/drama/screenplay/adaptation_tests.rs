//! 只读剧本回放与跨阶段契约回归。不得给工作稿补标、改写对白或联网。
use super::{
    tests::{kitchen, project},
    *,
};

#[test]
fn independent_excerpt_keeps_its_own_range_and_cannot_clear_a_review() {
    let (mut d, _) = kitchen();
    let source = "🌱“旧物”窗户";
    let b = &mut d["beats"][0];
    b["source_conflict"] = json!({"notes":" 归属有歧义 ","source":"\"旧物\""});
    b["conflict_source_utf16"] = json!([0, 1]);
    b["evidence"] = json!("讲往事");
    script(&mut d, source, 18).unwrap();
    let b = &d["beats"][0];
    assert_eq!(b["source"], "窗户");
    assert_eq!(b["source_utf16"], json!([6, 8]));
    assert_eq!(b["source_conflict"], "归属有歧义");
    assert_eq!(b["conflict_source"], "“旧物”");
    assert_eq!(b["conflict_source_utf16"], json!([2, 6]));
    let mut again = d.clone();
    script(&mut again, source, 18).unwrap();
    assert_eq!(d, again);
    let mut ep = json!({"director_version":VERSION,"screenplay":d,
        "video_15s_blocks":[{"beat_ids":[1],"camera_shots":[{"shows":[1]}]}]});
    let verdict = json!({"source_decisions":[{"beat_id":1,"source":"窗户","basis":"explicit_source","evidence":"讲往事","reason":"原文明确"}]});
    review::record(&mut ep, &verdict, source).unwrap();
    assert!(!review::resolved(&ep, b));
    assert!(native::conflicts(&mut ep)
        .iter()
        .any(|s| s.contains("归属有歧义")));
    ep["screenplay"]["beats"][0]["conflict_source"] = json!("窗户");
    ep["screenplay"]["beats"][0]["conflict_source_utf16"] = json!([6, 8]);
    review::record(&mut ep, &verdict, source).unwrap();
    assert!(review::resolved(&ep, &ep["screenplay"]["beats"][0]));
    assert!(!review::resolved(&ep, b));
}

#[test]
fn reject_ambiguous_lost_or_invented_citations() {
    for v in [
        json!(" "),
        json!(false),
        json!([]),
        json!(null),
        json!({"note":"甲"}),
        json!({"note":" ","source":"晴天"}),
        json!({"note":"甲","notes":"乙","source":"晴天"}),
        json!({"note":"甲","other":"乙","source":"晴天"}),
        json!({"notes":["甲"],"source":"晴天"}),
        json!({"note":"甲","source":"雨天"}),
        json!({"note":"甲","source":"窗户"}),
    ] {
        let (mut d, _) = kitchen();
        d["beats"][0]["source_conflict"] = v;
        let err = script(&mut d, "窗户窗户晴天", 20).unwrap_err();
        assert!(
            err.contains("节拍 1") && err.contains("source_conflict"),
            "{err}"
        );
    }
    let (mut d, _) = kitchen();
    d["beats"][0]["conflict_source"] = json!("不存在");
    assert!(script(&mut d, "窗户", 20).is_err());
    d["beats"][0]["source_conflict"] = json!("甲");
    assert!(script(&mut d, "窗户", 20).is_err());
}

#[test]
fn no_broken_link_can_disappear_inside_an_array() {
    for raw in [
        json!(0),
        json!(null),
        json!([]),
        json!([1, 1]),
        json!([1, 3]),
        json!([1, 4]),
        json!([2, -1]),
        json!([1, "2"]),
        json!([1, null]),
        json!([1, 2.5]),
    ] {
        let err = adaptation::setups(&json!({"setup_beat":raw}), 3).unwrap_err();
        assert!(err.contains("节拍 3"));
    }
    let mut b = json!({"setup_beats":[2,1],"setup_evidence":"伪造"});
    adaptation::normalize(&mut b, "", 3).unwrap();
    assert_eq!(adaptation::setups(&b, 3).unwrap(), vec![2, 1]);
    assert!(b.get("setup_evidence").is_none());
    b["setup_beats"] = json!([1]);
    assert!(adaptation::normalize(&mut b, "", 3).is_err());
    let mut beats = vec![
        json!({"evidence":"一"}),
        json!({}),
        json!({"setup_beat":[1,2],"evidence":"三"}),
    ];
    assert!(direction::check_setups(&beats).is_err());
    beats[1]["evidence"] = json!("二");
    beats[2].as_object_mut().unwrap().remove("evidence");
    assert!(direction::check_setups(&beats).is_err());
}

#[test]
fn dialogue_and_silent_setup_reach_both_prompt_stages() {
    let (mut d, mut p) = kitchen();
    d["beats"][0]["evidence"] = json!("那晚上");
    d["beats"].as_array_mut().unwrap().extend([
        json!({"scene":"夜·厨房","source":"碗","action":"她捧起旧碗","audience":"旧习","evidence":"捧起旧碗"}),
        json!({"scene":"夜·厨房","source":"摆","action":"她又摆了两份","audience":"还在等他","evidence":"摆了两份","withhold":"去向","setup_beat":[2,1]})
    ]);
    script(&mut d, "窗户碗摆", 20).unwrap();
    let brief = viewing::brief(&d).unwrap();
    assert!(brief.contains("2动作、1台词 → 3动作") && !brief.contains("还在等他"));
    let shots = &mut p["tasks"][0]["camera_shots"];
    shots[0]["shows"] = json!([1]);
    shots[1]["beat_ids"] = json!([1, 2]);
    shots[1]["shows"] = json!([2]);
    shots[2]["beat_ids"] = json!([3]);
    shots[2]["shows"] = json!([3]);
    let (ep, _) = project(&d, p.clone()).unwrap();
    let t = &ep["video_15s_blocks"][0];
    let mut batch = json!({});
    add_context(t, &mut batch);
    assert_eq!(
        batch["beat_context"][2]["setup_evidence"],
        json!([
        {"beat_id":2,"evidence":"捧起旧碗"},{"beat_id":1,"evidence":"那晚上"}])
    );
    let mut blocks = vec![batch];
    audience_pass(&json!({"director_version":VERSION}), &mut blocks);
    let notes = blocks[0]["direction_review"].to_string();
    assert!(notes.contains("拍2@T1镜2、拍1@T1镜1") && notes.contains("代价"));
    assert!(!blocks[0].to_string().contains("还在等他"));
    let shots = &mut p["tasks"][0]["camera_shots"];
    shots[1]["shows"] = json!([]);
    shots[2]["beat_ids"] = json!([2, 3]);
    shots[2]["shows"] = json!([3, 2]);
    assert!(project(&d, p.clone()).unwrap_err().contains("铺垫 2"));
    p["tasks"][0]["camera_shots"][2]["shows"] = json!([2, 3]);
    let ep = project(&d, p).unwrap().0;
    assert!(ep["video_15s_blocks"][0]["direction_review"]
        .to_string()
        .contains("同镜先后"));
}

#[test]
fn many_prerequisites_across_tasks_are_a_review_not_a_cut_quota() {
    let mut seen = viewing::Seen::default();
    let mut notes = vec![];
    for i in 1..=4 {
        seen.show(&json!({}), i, i, 1, &mut notes).unwrap();
    }
    seen.show(&json!({"setup_beat":[1,4,3,2]}), 5, 5, 1, &mut notes)
        .unwrap();
    assert_eq!(notes.len(), 1);
    assert!(notes[0].contains("线索多") && notes[0].contains("拍4@T4镜1"));
}

/// 无真实导演稿时，仅在内存为每拍安排一个测试机位，验证传递。不可据此验收表演或时长。
fn fixture(doc: &Value) -> Value {
    let (_, mut plan) = kitchen();
    let mut tasks = vec![];
    for b in doc["beats"].as_array().unwrap() {
        let mut task = plan["tasks"][0].clone();
        let voices: Vec<_> = b["lines"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|l| json!({"line_id":l["line_id"],"mode":"offscreen"}))
            .collect();
        let shows = if b.get("evidence").is_some() {
            json!([b["beat_id"]])
        } else {
            json!([])
        };
        task["camera_shots"] = json!([{"frame":b["action"],"purpose":"仅测传递","duration_ms":12000,
            "visible":[],"beat_ids":[b["beat_id"]],"shows":shows,"voices":voices}]);
        tasks.push(task);
    }
    plan["tasks"] = json!(tasks);
    plan
}

#[test]
#[ignore = "提供 NW_REPLAY 和 NW_EXPECT（拍、句、旁证、回扣拍、关联数），仅离线读取原稿"]
fn replay_adaptation() {
    let root = std::path::PathBuf::from(std::env::var("NW_REPLAY").unwrap());
    let src = std::fs::read_to_string(root.join("chapters/ch_001.md")).unwrap();
    let raw: Value =
        serde_json::from_slice(&std::fs::read(root.join("logs/screenplay_raw.json")).unwrap())
            .unwrap();
    let mut doc = raw.clone();
    script(
        &mut doc,
        &src,
        ScriptCompileConfig::default().max_line_chars as usize,
    )
    .unwrap();
    let brief = viewing::brief(&doc).unwrap();
    let (mut ep, _) = project(&doc, fixture(&doc)).unwrap();
    ep["screenplay"] = doc.clone();
    ep["director_version"] = json!(VERSION);
    let blocks = ep["video_15s_blocks"].as_array().unwrap();
    let mut staged = vec![];
    let mut counts = [blocks.len(), 0, 0, 0, 0];
    for (i, b) in blocks.iter().enumerate() {
        let original = &raw["beats"][i];
        let ctx = crate::drama::staging::with_openings(blocks, i, json!({}));
        let beat = &ctx["beat_context"][0];
        assert_eq!(beat["action"], original["action"]);
        assert_eq!(beat["evidence"], original["evidence"]);
        let lines = original["lines"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        assert_eq!(lines.len(), b["dialogue_lines"].as_array().unwrap().len());
        for (j, line) in lines.iter().enumerate() {
            counts[1] += 1;
            let mut locked = line.clone();
            locked["line_id"] = json!(counts[1]);
            assert_eq!(locked, b["dialogue_lines"][j]);
            assert_eq!(line["line"], ctx["camera_shots"][0]["voices"][j]["text"]);
        }
        let conflict = &original["source_conflict"];
        if conflict.is_object() {
            counts[2] += 1;
            assert_eq!(
                beat["source_conflict"],
                *conflict
                    .get("note")
                    .or_else(|| conflict.get("notes"))
                    .unwrap()
            );
            let span = &beat["conflict_source_utf16"];
            let utf: Vec<_> = src.encode_utf16().collect();
            let quote = String::from_utf16(
                &utf[span[0].as_u64().unwrap() as usize..span[1].as_u64().unwrap() as usize],
            )
            .unwrap();
            assert_eq!(beat["conflict_source"], quote);
            assert_eq!(
                quote,
                review::locate(&src, conflict["source"].as_str().unwrap())
                    .unwrap()
                    .0
            );
        }
        if let Some(setup) = original.get("setup_beat") {
            counts[3] += 1;
            let ids = setup
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_else(|| std::slice::from_ref(setup));
            for (j, id) in ids.iter().enumerate() {
                counts[4] += 1;
                let prior = id.as_u64().unwrap() as usize;
                let expected = &raw["beats"][prior - 1]["evidence"];
                let value = &beat["setup_evidence"];
                if setup.is_array() {
                    assert_eq!(value[j], json!({"beat_id":prior,"evidence":expected}));
                } else {
                    assert_eq!(value, expected);
                }
                assert!(ctx["direction_review"]
                    .to_string()
                    .contains(&format!("拍{prior}@T{prior}镜1")));
            }
        }
        staged.push(ctx);
    }
    audience_pass(&ep, &mut staged);
    for (i, ctx) in staged.iter().enumerate() {
        let beat = &ctx["beat_context"][0];
        assert!(beat.get("audience").is_none() && beat.get("motive").is_none());
        assert_eq!(
            beat["setup_evidence"],
            blocks[i]["beat_context"][0]["setup_evidence"]
        );
    }
    if let Ok(q) = std::env::var("NW_REPLAY_QUOTE") {
        assert!(source_context(&ep, &src).contains(&q));
    }
    assert_eq!(brief.matches('→').count(), counts[3]);
    println!("剧本 拍/对白/旁证/回扣拍/关联 {counts:?}");
    let expected: Value = serde_json::from_str(&std::env::var("NW_EXPECT").unwrap()).unwrap();
    assert_eq!(json!(counts), expected);
}

#[test]
fn shape_errors_report_beat_field_and_type_without_echoing_the_payload() {
    let mut b = json!({"source_conflict":{"notes":["私密原文"],"source":"摘句"}});
    let e = adaptation::normalize(&mut b, "摘句", 7).unwrap_err();
    for msg in ["节拍 7", "source_conflict.notes", "字符串", "数组"] {
        assert!(e.contains(msg));
    }
    assert!(!e.contains("私密原文"));
    let e = adaptation::setups(&json!({"setup_beat":[1,"2"]}), 3).unwrap_err();
    assert!(e.contains("第 2 项") && e.contains("字符串"));
}
