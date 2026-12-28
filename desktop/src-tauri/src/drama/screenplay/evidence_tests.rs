//! 离线验证声桥、证据选择、旧稿来源和终审。测试文案不依赖项目或特定模型。
use super::{
    tests::{kitchen, project},
    *,
};

#[test]
fn spoken_selector_survives_a_cut_and_cannot_be_proved_by_the_action() {
    let (mut doc, p) = kitchen();
    let b = &mut doc["beats"][0];
    b["action"] = b["lines"][0]["line"].clone();
    b["evidence_from"] = json!(1);
    script(&mut doc, "窗户", 18).unwrap();
    assert_eq!(doc["beats"][0]["evidence_line_id"], 1);
    for i in 0..3 {
        let mut plan = p.clone();
        plan["tasks"][0]["camera_shots"][i]["shows"] = json!([1]);
        assert_eq!(project(&doc, plan).is_ok(), i == 1);
    }
}

#[test]
fn local_selector_uses_global_identity_even_when_the_words_match() {
    let (mut doc, _) = kitchen();
    let mut next = doc["beats"][0].clone();
    let line = next["lines"][0].clone();
    next["lines"].as_array_mut().unwrap().push(line);
    next["evidence_from"] = json!(2);
    doc["beats"].as_array_mut().unwrap().push(next);
    script(&mut doc, "窗户", 18).unwrap();
    let b = &doc["beats"][1];
    assert_eq!(b["evidence_line_id"], 3);
    let mut sample = b.clone();
    sample["lines"][1]["line"] = json!("改词");
    assert!(direction::verify_beat(&sample, 2).is_err());
    for id in [2, 3] {
        let mut task = json!({"camera_shots":[{"beat_ids":[2],"shows":[2],"start_ms":0,"duration_ms":5000,"frame":"母女同框","voices":[{"line_id":id,"text":b["evidence"]}]}]});
        assert_eq!(
            direction::review(
                doc["beats"].as_array().unwrap(),
                std::slice::from_mut(&mut task)
            )
            .is_ok(),
            id == 3
        );
    }
}

#[test]
fn invalid_selectors_and_forged_fields_do_not_pass() {
    let (d, _) = kitchen();
    for key in [
        json!(0),
        json!(-1),
        json!("1"),
        json!(2),
        json!(null),
        json!(true),
        json!(u64::MAX),
    ] {
        let mut doc = d.clone();
        doc["beats"][0]["evidence_from"] = key;
        assert!(script(&mut doc, "窗户", 18).is_err());
    }
    for field in ["evidence", "evidence_line_id", "source_claim"] {
        let mut doc = d.clone();
        doc["beats"][0][field] = json!("讲往事");
        doc["beats"][0]["evidence_from"] = json!("action");
        assert!(script(&mut doc, "窗户", 18).is_err());
    }
}

fn silent() -> Value {
    json!({"beats":[{"source":"她把伞让给孩子。","scene":"街口","action":"她把伞柄塞进孩子手里","audience":"孩子得到庇护","evidence":"让给孩子"}]})
}

#[test]
fn old_claims_must_not_borrow_another_sentence_dialogue_or_ambiguous_source() {
    for (src, chapter) in [
        ("她把伞", "她把伞让给孩子。"),
        ("她把伞让给孩子。", "她把伞让给孩子。她把伞让给孩子。"),
        ("让给孩子", "他说：“快让给孩子！”"),
        ("让给孩子让给孩子", "让给孩子让给孩子"),
    ] {
        let mut doc = silent();
        doc["beats"][0]["source"] = json!(src);
        assert!(script(&mut doc, chapter, 18).is_err());
    }
    let mut doc = silent();
    doc["beats"][0]["lines"] = kitchen().0["beats"][0]["lines"].clone();
    assert!(script(&mut doc, "她把伞让给孩子。", 18).is_err());
}

#[test]
fn old_claims_require_a_specific_review_bound_to_the_real_shot() {
    let chapter = "她把伞让给孩子。";
    let mut doc = silent();
    script(&mut doc, chapter, 18).unwrap();
    let context = adaptation::context(doc["beats"].as_array().unwrap(), 1).unwrap();
    assert_eq!(context["source_claim"], "让给孩子");
    assert_eq!(context["evidence"], context["action"]);
    let mut ep = json!({"director_version":VERSION,"screenplay":doc,"video_15s_blocks":[{
        "camera_shots":[{"beat_ids":[1],"shows":[1],"frame":"孩子接住伞柄"}]
    }]});
    assert!(direction::audience_pass(&ep, &mut []).contains("evidence_checks"));
    let yes = json!({"beat_id":1,"supported":true,"reason":"她松手后孩子接住伞柄"});
    let pending = |ep: &mut Value| {
        native::conflicts(ep)
            .iter()
            .any(|s| s.contains("对应关系待终审"))
    };
    for bad in [
        json!({}),
        json!({"evidence_checks":[yes,yes]}),
        json!({"evidence_checks":[{"beat_id":1,"supported":true,"reason":" "}]}),
        json!({"evidence_checks":[{"beat_id":1,"supported":false,"reason":"画面看不到交接"}]}),
        json!({"evidence_checks":[{"beat_id":1,"reason":"缺表态"}]}),
        json!({"evidence_checks":[{"beat_id":2,"supported":true,"reason":"通过"}]}),
    ] {
        review::record(&mut ep, &bad, chapter).unwrap();
        assert!(pending(&mut ep));
    }
    review::record(&mut ep, &json!({"evidence_checks":[yes]}), chapter).unwrap();
    assert!(!pending(&mut ep));
    ep["video_15s_blocks"][0]["camera_shots"][0]["frame"] = json!("她收回伞");
    assert!(pending(&mut ep));
    ep["video_15s_blocks"][0]["camera_shots"][0]["shows"] = json!([]);
    review::record(&mut ep, &json!({"evidence_checks":[yes]}), chapter).unwrap();
    assert!(pending(&mut ep));
}
