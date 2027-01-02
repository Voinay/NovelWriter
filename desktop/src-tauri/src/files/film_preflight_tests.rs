//! 不访问模型，以本地快照测试预检与实际交付的一致性和非破坏性。
use super::*;
use references::with_core;

fn assign(shot: &mut FilmStoryboardShot, refs: Value) {
    shot.reference_intent = Some(serde_json::from_value(json!({"visualRefs":refs})).unwrap());
}

fn long_shots() -> Vec<FilmStoryboardShot> {
    let mut shots = sample_shots();
    for (n, s) in shots.iter_mut().enumerate() {
        s.start_sec = n as f64 * 18.;
        s.duration_sec = 18.;
        s.end_sec = s.start_sec + s.duration_sec;
    }
    shots
}

#[test]
fn formal_delivery_requires_current_preview_before_any_translation() {
    let (ws, mut input) = setup(sample_shots());
    let root = ws.path();
    for dialect in ALL_VIDEO_DIALECTS {
        input.dialect = (*dialect).into();
        input.adapt = true;
        input.options.expected_plan_hash = None;
        let preview = preflight(root, &input).unwrap();
        for hash in [None, Some("   ".into()), Some("stale".into())] {
            input.options.expected_plan_hash = hash;
            let err = prepare(root, &input).err().expect("正式转写必须核对非空预检指纹");
            assert!(err.message.contains("预检"), "{err:?}");
        }
        input.options.expected_plan_hash = Some(preview.plan_hash);
        assert!(prepare(root, &input).is_ok());
        input.options.expected_plan_hash = None;
        input.adapt = false;
        assert!(prepare(root, &input).is_ok());
    }
    assert!(!root.join("projects/film/exports").exists());
}

#[test]
fn every_state_conflict_and_duration_issue_is_reported_without_switching_variants() {
    let mut shots = long_shots();
    assign(
        &mut shots[0],
        json!([{"assetKey":"closed","stateLabel":"开门"},{"assetKey":"不存在"}]),
    );
    assign(&mut shots[1], json!([{"assetKey":"店面","stateLabel":"改建"}]));
    let (ws, mut i) = with_core(
        shots,
        json!([
            {"assetKey":"closed","kind":"location","name":"店面","stateLabel":"关门"},
            {"assetKey":"open","kind":"location","name":"店面","stateLabel":"开门"}
        ]),
    );
    let root = ws.path();
    let msg = preflight(root, &i).unwrap_err().message;
    for word in ["closed", "open", "改建", "不存在", "S01", "S02"] {
        assert!(msg.contains(word), "{msg}");
    }
    assert_eq!(msg.matches("18 秒").count(), 2, "{msg}");
    assert_eq!(msg, prepare(root, &i).err().unwrap().message);
    i.dialect = "happywan".into();
    let msg = preflight(root, &i).unwrap_err().message;
    assert!(msg.contains("改建") && !msg.contains("18 秒"));
    assert!(!root.join("projects/film/exports").exists());
    i.format = "script".into();
    assert!(prepare(root, &i).is_ok());
}

#[test]
fn preflight_uses_target_without_editing_or_publishing_and_rechecks_revisions() {
    let (ws, mut i) = setup(long_shots());
    let root = ws.path();
    i.adapt = true;
    for dialect in ALL_VIDEO_DIALECTS {
        i.dialect = (*dialect).into();
        let result = preflight(root, &i);
        let spec = crate::drama::video_prompt_adapter::resolve_video_model_spec(dialect);
        if spec.max_sec < 18 {
            let msg = result.unwrap_err().message;
            assert!(msg.contains("S01") && msg.contains("S02") && msg.contains(spec.display_name));
        } else {
            let plan = result.unwrap();
            assert_eq!(plan.requested_sec, 36);
            assert_eq!(plan.max_sec, u64::from(spec.max_sec));
        }
    }
    assert!(!root.join("projects/film/exports").exists());
    i.storyboard_sha = Some("old".into());
    assert!(preflight(root, &i).unwrap_err().message.contains("更新"));
}

#[test]
fn dynamic_state_survives_in_prompt_and_receipt_without_extra_card_for_all_targets() {
    let mut shots = sample_shots();
    for (shot, state) in shots.iter_mut().zip(["正转", "停下"]) {
        assign(
            shot,
            json!([{"assetKey":"hand","stateLabel":state,"required":true}]),
        );
    }
    let (ws, mut i) = with_core(shots, json!([{"assetKey":"hand","kind":"prop","name":"秒针"}]));
    for dialect in ALL_VIDEO_DIALECTS {
        i.dialect = (*dialect).into();
        let preview = preflight(ws.path(), &i).unwrap();
        assert_eq!(preview.references.len(), 1);
        assert_eq!(preview.references[0].images, ["秒针"]);
        assert_eq!(preview.references[0].text_only, ["秒针（正转）", "秒针（停下）"]);
        let m = prepare(ws.path(), &i).unwrap();
        assert_eq!(m.styled["prop_sheets"].as_array().unwrap().len(), 1);
        let prompt = m.pack["episodes"][0]["video_15s_blocks"][0]["prompt"]
            .as_str()
            .unwrap();
        assert!(prompt.find("正转").unwrap() < prompt.find("停下").unwrap());
        let r = publish(ws.path(), &i, m).unwrap();
        assert_eq!(json!(preview.references), json!(r.references));
    }
    i.assets = false;
    i.voices = false;
    let p = preflight(ws.path(), &i).unwrap();
    assert!(p.references[0].images.is_empty());
    assert!(p.references[0].text_only.iter().any(|v| v.contains("正转")));
}

#[test]
fn source_material_can_identify_a_legacy_prop_but_cannot_override_a_director() {
    let mut shots = sample_shots();
    for s in &mut shots {
        s.shot_size = "中景".into();
        s.props = vec!["老式机械表".into(), "铅笔".into()];
    }
    let (ws, i) = setup(shots.clone());
    let preview = preflight(ws.path(), &i).unwrap();
    let refs = &preview.references[0];
    assert!(refs.images.iter().any(|x| x == "老式机械表"));
    assert!(refs.text_only.iter().any(|x| x == "铅笔"));
    for s in &mut shots {
        s.reference_intent = Some(serde_json::from_value(json!({"noVisualRefsNeeded":true})).unwrap());
    }
    let (ws, i) = setup(shots);
    assert!(preflight(ws.path(), &i).unwrap().references[0].images.is_empty());
}

#[test]
fn locked_project_variant_cannot_be_swapped_by_a_different_requested_label() {
    let styled = json!({"character_sheets":[{
        "name":"值班员","asset_id":"char-042","outfit_variants":[
            {"asset_id":"coat","variant_name":"外套"},
            {"asset_id":"uniform","variant_name":"制服"}
        ]
    }]});
    for (key, ok) in [("coat", false), ("uniform", true), ("char-042", true)] {
        let mut shots = sample_shots();
        for s in &mut shots {
            assign(s, json!([{"assetKey":"staff","required":true}]));
        }
        let (ws, i) = with_core(
            shots,
            json!([{"assetKey":"staff","name":"接班人","kind":"character",
            "existingAssetRef":key,"stateLabel":"制服"}]),
        );
        let dir = ws.path().join("projects/film/drama");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("styled_assets.json"), styled.to_string()).unwrap();
        let result = preflight(ws.path(), &i);
        if ok {
            assert_eq!(result.unwrap().references[0].images, ["值班员·制服"]);
        } else {
            let e = result.unwrap_err();
            assert!(e.message.contains("外套") && e.message.contains("制服"), "{e:?}");
        }
    }
}

#[test]
fn choosing_to_move_a_change_to_action_does_not_create_or_rename_locked_cards() {
    let mut shots = sample_shots();
    let core = json!([{"assetKey":"light","name":"指示灯","kind":"prop","stateLabel":"装好"}]);
    assign(
        &mut shots[0],
        json!([{"assetKey":"light","stateLabel":"快闪","required":true}]),
    );
    let (ws, i) = with_core(shots.clone(), core.clone());
    assert!(preflight(ws.path(), &i).unwrap_err().message.contains("快闪"));
    let r = shots[0].reference_intent.as_mut().unwrap();
    r.visual_refs[0].state_label = Some("装好".into());
    r.state_transition = Some("指示灯（快闪）".into());
    let (ws2, i2) = with_core(shots, core);
    let m = prepare(ws2.path(), &i2).unwrap();
    let block = &m.pack["episodes"][0]["video_15s_blocks"][0];
    assert!(block["prompt"].as_str().unwrap().contains("指示灯（快闪）"));
    let assets = block["referenced_assets"].to_string();
    assert!(assets.contains("指示灯·装好") && !assets.contains("快闪"));
    assert!(preflight(ws.path(), &i).unwrap_err().message.contains("快闪"));
}
