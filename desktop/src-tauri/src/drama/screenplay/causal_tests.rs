//! 用非项目样本验证因果、时序和空间门禁，禁止用说明文字或技术补时替代实际声画。
use super::{causality::*, tests::kitchen, *};
use crate::drama::{
    prompt_load_guard::check_spatial_contradictions, scene_state_guard::detect_categories,
};

const SOURCE: &str = "他松手。木筏被暗流拖向下游。船夫回头。";

fn example() -> Value {
    json!({"director_version":VERSION,"screenplay":{"beats":[{"source":"船夫回头。"},{"source":"他松手。"}]},
    "screenplay_review":{},"video_15s_blocks":[{
        "camera_shots":[{"start_ms":0},{"start_ms":1700}],
        "prompt":"summary: water\ndetailed_description: [Shot 1] A swirl tugs at the raft. [Shot 2] At 00:01.700, the camera cuts to The raft sweeps downstream.\noverall_soundscape: river."
    }]})
}

#[test]
fn adjacent_cause_only_when_unique_uncovered_and_near() {
    let mut ep = example();
    let refs = gaps(&ep, SOURCE);
    assert_eq!(refs, vec![json!({"id":1,"source":"木筏被暗流拖向下游。"})]);
    assert!(brief(&refs).contains("causal_checks"));
    assert!(brief(&[]).is_empty());
    assert!(gaps(
        &ep,
        &format!(
            "他松手。{}木筏被暗流拖向下游。{}船夫回头。",
            "风。".repeat(60),
            "水。".repeat(60)
        )
    )
    .is_empty());
    assert!(gaps(&ep, "他松手。他松手。木筏被暗流拖走。").is_empty());
    ep["screenplay"]["beats"][1]["source"] = json!("他松手。木筏被暗流拖向下游。");
    assert!(gaps(&ep, SOURCE).is_empty());
    ep["director_version"] = json!("legacy");
    assert!(gaps(&ep, "木筏被暗流拖走。船夫回头。").is_empty());
}

#[test]
fn reasons_must_bind_to_the_adopted_performance() {
    let mut ep = example();
    let refs = gaps(&ep, SOURCE);
    let ok = json!({"id":1,"supported":true,"reason":"旋流牵动筏头，下一镜筏子加速漂走","cause":[1,1],"effect":[1,2]});
    for bad in [
        json!([]),
        json!([ok, ok]),
        json!([{"id":1,"reason":"画面不足","supported":false,"cause":[1,1],"effect":[1,2]}]),
        json!([{"id":1,"reason":" ","supported":true,"cause":[1,1],"effect":[1,2]}]),
        json!([{"id":1,"supported":true,"reason":"越界","cause":[1,1],"effect":[1,3]}]),
        json!([{"id":1,"elided":true}]),
        json!([{"id":1,"elided":true,"supported":true,"reason":"结论矛盾"}]),
    ] {
        record(&mut ep, &refs, &json!({"causal_checks":bad}));
        assert_eq!(conflicts(&ep).len(), 1);
    }
    record(&mut ep, &refs, &json!({"causal_checks":[ok]}));
    assert!(conflicts(&ep).is_empty());
    let before = ep["video_15s_blocks"][0]["prompt"].as_str().unwrap();
    ep["video_15s_blocks"][0]["prompt"] =
        json!(before.replace("A swirl tugs at the raft.", "Still water."));
    assert_eq!(conflicts(&ep).len(), 1);
    ep["video_15s_blocks"][0]["prompt"] =
        json!("summary: [Shot 1] River.\noverall_soundscape: silence.");
    record(&mut ep, &refs, &json!({"causal_checks":[ok]}));
    assert!(!conflicts(&ep).is_empty());
}

#[test]
fn same_shot_reverse_order_cross_task_and_intentional_ellipsis() {
    let mut ep = example();
    let refs = gaps(&ep, SOURCE);
    let task = ep["video_15s_blocks"][0].clone();
    ep["video_15s_blocks"].as_array_mut().unwrap().push(task);
    for pair in [json!([1, 1]), json!([1, 2]), json!([2, 1])] {
        record(
            &mut ep,
            &refs,
            &json!({"causal_checks":[{"id":1,"supported":true,"reason":"先见漂远，再回看旋流","cause":pair,"effect":[1,1]}]}),
        );
        assert!(conflicts(&ep).is_empty());
    }
    record(
        &mut ep,
        &refs,
        &json!({"causal_checks":[{"id":1,"elided":true,"reason":"原文故意延迟说明暗流，此处只需看到船夫回头。"}]}),
    );
    assert!(conflicts(&ep).is_empty());
}

#[test]
fn coordinated_subjects_do_not_negate_a_second_fact() {
    for s in [
        "未发生屋顶或楼板坍塌。",
        "没有发生隧道与入口封闭。",
        "尚未发生墙体、楼板以及屋架倒塌或隧道封闭。",
    ] {
        assert!(detect_categories(s).is_empty(), "{s}");
    }
    for s in [
        "未发生屋顶或楼板坍塌，但出口已经封闭。",
        "没有发生厂房倒塌，墙体已经倒塌。",
        "屋架和楼板坍塌。",
        "未发生通道或隧道封闭，仓库已烧毁。",
    ] {
        assert!(!detect_categories(s).is_empty(), "{s}");
    }
}

#[test]
fn no_path_credit_for_incomplete_distant_or_contradictory_contact() {
    let check = |text: &str, possible: bool, range: &str| {
        check_spatial_contradictions(
            &[
                json!({"actor_node":"a","target_node":"b","trajectory":text,"contact_possible":possible,"interaction_range":range}),
            ],
            &[],
        )
    };
    for t in [
        "往左滚并坐定",
        "蹬地→落在台上",
        "向右轻靠至衣袖相挨→停住，不使对方移位",
        "左侧倾→肩头相贴",
    ] {
        assert!(check(t, true, "近处").is_empty(), "{t}");
        assert!(!check(t, true, "far").is_empty(), "{t}");
    }
    for t in [
        "只侧倾观望",
        "向右轻靠但没能碰到对方",
        "没能蹬地→落在台上",
        "她往左滚但没能坐定",
    ] {
        assert!(!check(t, true, "近处").is_empty(), "{t}");
    }
    assert!(check("顺势偏转，仍未触壁", false, "隔空").is_empty());
    assert!(!check("未触发机关", false, "隔空").is_empty());
    assert!(!check("未触壁，最后撞上墙体", false, "隔空").is_empty());
}

#[test]
fn fractional_dialogue_and_cut_return_both_errors() {
    let (doc, mut plan) = kitchen();
    let task = &mut plan["tasks"][0];
    task["camera_shots"][2]["duration_ms"] = json!(1300);
    task["physical_events"] = json!([{"event_id":"swing","start_sec":4.0,"end_sec":7.0,"camera_cut_policy":"avoid_during_action"}]);
    let reason = tests::project(&doc, plan).unwrap_err();
    assert!(
        reason.contains("11.8") && reason.contains("5.5s") && reason.contains("swing"),
        "{reason}"
    );
}

#[test]
fn negated_completed_state_is_local_to_the_named_event() {
    for s in [
        "一切仍正常，无已发生的楼板坍塌。",
        "未见任何已完成的封锁或屋顶倒塌。",
        "不预置封路或钢架垮塌。",
        "没有已经发生过的通道封闭。",
        "不存在已形成的废墟。",
    ] {
        assert!(detect_categories(s).is_empty(), "{s}");
    }
    for (s, tag) in [
        ("无已发生的屋顶坍塌，但出口已关闭。","closure"),
        ("没有发生通道封锁；外墙倒塌。","collapse"),
        ("未见屋顶倒塌，仓库已烧毁。","destruction"),
        ("没有灯光的楼板已经坍塌。","collapse"),
        ("入口未关闭，屋顶已倒塌。","collapse"),
        ("无照明，已发生的厂房倒塌。","collapse"),
        ("不预置通道封闭，但房屋已倒塌。","collapse"),
        ("不预置照明，已封路。","closure"),
    ] {
        let cats=detect_categories(s);
        assert!(cats.len()==1 && cats.contains(tag), "{s} {cats:?}");
    }
}
