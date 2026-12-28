//! 回归可拍性风险在蓝图、终审和落盘之间的传递，只使用合成文字。
use super::prompt_load_guard::{
    analyze_episode_prompt_load, assess_plan_structural_load, build_compact_load_brief,
};
use super::video_prompt_adapter::resolve_video_model_spec;
use serde_json::{json, Value};

fn analyze(blocks: Value) -> Value {
    let mut ep = json!({"video_15s_blocks":blocks});
    let report = analyze_episode_prompt_load(&mut ep, resolve_video_model_spec("minimax_h3"));
    ep["brief"] = build_compact_load_brief(&report);
    ep
}

#[test]
fn dense_chain_is_reviewed_without_splitting_the_event() {
    let b = json!({"block_index":1,"generation_duration_sec":12,"camera_cut_points":[],
        "physical_events":[{"event_id":"e","start_sec":1,"end_sec":7,"camera_cut_policy":"avoid_during_action",
            "description":"助手出袋压低按钮露出触点，沿手臂入袖贴腕"}]});
    let plan = assess_plan_structural_load(&json!({"block_blueprints":[b]}), 9);
    let ep = analyze(
        json!([b, {"physical_events":[{"description":"turn → reach → grasp → release"}]},
        {"physical_events":[{"description":"持续转身，转身，转身，转身"}]}]),
    );
    let flagged = &ep["brief"]["flagged_blocks"];
    assert!(flagged[0]["factors"].to_string().contains("dense_event_chain:e"));
    assert_eq!(flagged[0]["split_recommended"], false);
    assert_eq!(flagged[1]["block_index"], 2);
    assert_eq!(flagged.as_array().unwrap().len(), 2);
    assert_eq!(plan["blocks"][0]["level"], "moderate");
    assert_eq!(ep["video_15s_blocks"][0]["physical_events"], b["physical_events"]);
}

#[test]
fn occupied_hands_must_belong_to_the_same_actor_and_lack_support() {
    let b = json!({"gear_states":[{"holder":"甲","name":"卷轴","attachment":"左手抱持"}],
        "motion_designs":[{"subject":"甲","contact_or_gap":"双手攀住梯级"}]});
    let mut other = b.clone();
    other["motion_designs"][0]["subject"] = json!("乙");
    let mut secured = b.clone();
    secured["motion_designs"][0]["contact_or_gap"] = json!("卷轴放入背包后双手攀住梯级");
    let mut hidden = b.clone();
    hidden["gear_states"][0]["visibility"] = json!("hidden");
    let same_motion =
        json!({"motion_designs":[{"subject":"丙","contact_or_gap":"前臂夹包，转身双手抓住栏杆"}]});
    let ep = analyze(json!([b, other, secured, hidden, same_motion]));
    let list = ep["brief"]["flagged_blocks"].as_array().unwrap();
    assert_eq!(list.len(), 2);
    assert!(list[0]["factors"].to_string().contains("support_transition:甲"));
    assert_eq!(list[1]["block_index"], 5);
}

#[test]
fn relay_composition_uses_real_parent_and_last_view_only() {
    let mut blocks = json!([
        {"row_id":"p","camera":"切入主观视角","prompt":"detailed_description: Cut to her POV."},
        {"row_id":"q","camera":"俯拍"},
        {},{},
        {"continuity_mode":"continue_tail","relay_from_block_key":"p","camera":"侧面跟拍","entry_state":{"characters":["乙握梯"]}}
    ]);
    let ep = analyze(blocks.clone());
    assert!(ep["brief"]["flagged_blocks"][0]["factors"]
        .to_string()
        .contains("relay_exit_view:5"));
    assert_eq!(ep["brief"]["flagged_blocks"][0]["block_index"], 1);
    blocks[0]["prompt"] = json!("detailed_description: Cut to her POV. Return to a side view and hold.");
    assert!(!analyze(blocks.clone())["brief"]
        .to_string()
        .contains("relay_exit_view"));
    blocks[0]["prompt"] = json!("detailed_description: Cut to her POV.");
    blocks[4]["continuity_mode"] = json!("independent");
    assert!(!analyze(blocks)["brief"].to_string().contains("relay_exit_view"));
}

#[test]
fn distinguish_abstract_paths_from_lit_objects_and_surface_effects() {
    let ep = analyze(json!([
        {"prompt":"detailed_description: Trace two force paths from her palms."},
        {"prompt":"受力线汇成一束。"},
        {"prompt":"detailed_description: A force path appears as a hairline highlight on the pane."},
        {"prompt":"玻璃表面浮起细如发丝的受力线。"},
        {"prompt":"一根实体霓虹灯管照亮路牌。"}
    ]));
    let flags = ep["brief"]["flagged_blocks"].as_array().unwrap();
    assert_eq!(flags.len(), 2);
    assert!(flags[0]["factors"]
        .to_string()
        .contains("abstract_effect_unanchored"));
    assert_eq!(flags[1]["block_index"], 2);
}

#[test]
fn plan_reaches_script_with_support_and_camera_warning() {
    let plan = json!({"block_blueprints":[
        {"block_index":1,"camera_movement":"转入第一视点看纹路",
         "motion_designs":[{"subject":"访客","contact_or_gap":"前臂压住包裹，两手在窗沿就位"}],
         "physical_events":[{"description":"从柜内取出钥匙，压稳弹簧，插入锁孔，旋转后扣紧卡扣"}]},
        {"block_index":2,"continuity_mode":"continue_tail","relay_from_block_index":1}
    ]});
    let report = assess_plan_structural_load(&plan, 9);
    let note = super::staging::planning_note(&report["blocks"][0]).unwrap();
    assert_eq!(note["suggestions"].as_array().unwrap().len(), 3);
    assert!(note.get("safe_split_boundaries").is_none());
}

#[test]
fn relay_reset_requires_external_composition_not_widening_alone() {
    let risk = |body: &str| {
        let ep =
            analyze(json!([{"prompt":body},{"continuity_mode":"continue_tail","relay_from_block_index":1}]));
        ep["brief"].to_string().contains("relay_exit_view")
    };
    assert!(!risk(
        "In Rui’s view. Cut to the same-side rail view. Widen. Hold her whole body and the platform."
    ));
    assert!(!risk("主观视角接近机关，切回同轴梁侧，定住整身和双脚。"));
    assert!(risk("POV. Widen to see the other person's whole body."));
    assert!(risk("Cut to the same-side beam view, then return to POV."));
}

#[test]
fn spatial_access_distinguishes_a_path_from_an_intentional_miss() {
    let check = |trajectory: &str, possible: bool| {
        super::prompt_load_guard::check_spatial_contradictions(
            &[
                json!({"actor":"A","target":"B","actor_node":"L","target_node":"R",
                 "trajectory":trajectory,"contact_possible":possible}),
            ],
            &[],
        )
    };
    for path in [
        "向上探近另一端，摆腿到平台",
        "沿岸进到一臂内，左手推开对方",
        "隔空指向对面，不接触",
    ] {
        assert!(check(path, !path.starts_with("隔空")).is_empty(), "{path}");
    }
    assert!(check("差半臂即回收", false).is_empty());
    assert!(!check("目光相对", true).is_empty());
    assert!(!check("隔空指向对方后抓住手臂", false).is_empty());
    assert!(!check("没有接近，隔岸对视", true).is_empty());
}

#[test]
fn protected_overlap_without_boundary_recommends_reblocking() {
    let b = json!({"generation_duration_sec":9,"physical_events":[
        {"start_sec":0.1,"end_sec":6.1,"camera_cut_policy":"avoid_during_action"},
        {"start_sec":4.2,"end_sec":8.9,"camera_cut_policy":"avoid_during_action"}]});
    let ep = analyze(json!([b]));
    let note = &ep["brief"]["flagged_blocks"][0];
    assert_eq!(note["level"], "overloaded");
    assert_eq!(note["split_recommended"], false);
    assert!(note["suggestions"].to_string().contains("无安全拆点"));
    let plan = assess_plan_structural_load(&json!({"block_blueprints":[b]}), 9);
    assert_eq!(plan["blocks"][0]["level"], "overloaded");
    assert!(super::staging::planning_note(&plan["blocks"][0]).is_some());
}

#[test]
fn completed_damage_must_not_imply_a_closed_exit() {
    let assets = json!({"scene_sheets":[{"asset_id":"scene-003","state_variants":[
        {"variant_name":"倒塌后","state_prompt":"仓库倒塌，铁门已关"},
        {"variant_name":"仓库倒塌，尚未合门"}]}]});
    for id in ["scene-003", "scene-003__state-01"] {
        let ep = json!({"video_15s_blocks":[{"entry_state":{"completed_events":["仓库倒塌"]},
            "beat_summary":"乘客过门，最后铁门已关","referenced_assets":[format!("@drama{{{id}:仓库}}")]}]});
        let advice = super::scene_state_guard::build_scene_state_temporal_brief(&ep, &assets, None);
        assert!(advice[0]["suggested_fix"]
            .as_str()
            .unwrap()
            .contains("scene-003__state-02"));
    }
}

#[test]
fn chapter_style_uses_its_own_moment_and_known_variant_ids() {
    let bible = json!({"chapters_plan":[{"chapter_num":2,"signature_visual_moment":"剪影变成3D木偶"},
        {"chapter_num":1,"signature_visual_moment":"下雨"}]});
    let assets = json!({"character_sheets":[{"asset_id":"char-005","name":"演员",
        "outfit_variants":[{"asset_id":"char-005__outfit-08","variant_name":"木偶形态"}]}]});
    let d = super::visual_review::chapter_direction(2, &bible, &assets);
    assert!(d.contains("3D木偶") && d.contains("char-005__outfit-08"));
    assert!(!d.contains("下雨") && !d.contains("outfit-01"));
    assert!(super::visual_review::chapter_direction(3, &bible, &assets).is_empty());
}

#[test]
fn critic_gets_exact_tokens_for_missing_visible_gear_only() {
    let assets = json!({"prop_sheets":[{"asset_id":"prop-008","name":"布包","aliases":["行囊"]},
        {"asset_id":"prop-002","name":"钥匙"}]});
    let block = json!({"row_id":"test","gear_states":[{"name":"行囊"},{"prop_id":"prop-002","visibility":"offscreen"}]});
    let ep = json!({"video_15s_blocks":[block]});
    let hints = super::visual_review::binding_gaps(&ep, &assets);
    assert!(hints.contains("@drama{prop-008:布包}"));
    assert!(!hints.contains("prop-002"));
    assert!(ep["video_15s_blocks"][0].get("referenced_assets").is_none());
}

#[test]
fn compact_model_inputs_keep_per_shot_lighting_and_transition() {
    let shot = json!({"lighting":"纸面转入水墨，暗部保留纸纹","transition":"最后一笔散开后切回现实"});
    let compact = super::staging::with_openings(std::slice::from_ref(&shot), 0, json!({}));
    for field in ["lighting", "transition"] {
        assert_eq!(compact[field], shot[field]);
    }
}

#[test]
fn timed_handoff_must_have_room_before_a_real_cut() {
    let report = |body: &str, cut: f64| {
        analyze(json!([{"block_index":1,"generation_duration_sec":9,
        "physical_events":[{"end_sec":2.2}], "camera_cut_points":[cut],
        "prompt":format!("detailed_description: {body}")}]))["brief"]
            .to_string()
    };
    let body =
        "She stops by 2.2s. She lets the sling take the weight before freeing her hand. At 2.4s cut wide.";
    assert!(report(body, 2.4).contains("support_time_gap"));
    assert!(report("2.2秒站稳，换手承重。2.4秒切至全景。", 2.4).contains("support_time_gap"));
    assert!(!report(body, 5.0).contains("support_time_gap"));
    assert!(!report("Stops by 2.2s. Holds still. At 2.4s cut wide.", 2.4).contains("support_time_gap"));
    assert!(!report("Stops by 2.2s. She changes hands. At 5s cut wide.", 5.).contains("support_time_gap"));
}

#[test]
fn high_risk_sequence_suggests_only_boundaries_between_complete_events() {
    let mut task = json!({"block_index":1,"generation_duration_sec":12,
        "action_feasibility":{"risk_level":"high","mitigation":"先完成辨认，再拍整段位移"},
        "camera_cut_points":[3,6,11],"physical_events":[
        {"event_id":"a","start_sec":0,"end_sec":2,"camera_cut_policy":"avoid_during_action"},
        {"event_id":"b","start_sec":4,"end_sec":10,"camera_cut_policy":"avoid_during_action"}]});
    let plan = assess_plan_structural_load(&json!({"block_blueprints":[task]}), 9);
    let note = super::staging::planning_note(&plan["blocks"][0]).unwrap();
    assert_eq!(note["split_recommended"], true);
    assert_eq!(note["safe_split_boundaries"], json!([2.0, 3.0]));
    assert!(note["suggestions"].to_string().contains("先完成辨认"));
    let assess = |b: &Value| super::production_guards::assess_task_overload(b, 9, 3, 12);
    task["action_feasibility"]["risk_level"] = json!("medium");
    assert_eq!(assess(&task)["split_recommended"], false);
    task["action_feasibility"]["risk_level"] = json!("high");
    task["physical_events"].as_array_mut().unwrap().remove(0);
    assert_eq!(assess(&task)["split_recommended"], false);
}

#[test]
fn independent_camera_can_see_recent_physics_without_copying_old_actions() {
    let previous = json!({"planned_scene_ids":["scene-002__state-03"],"narrative_time":"sequential",
        "exit_state":{"world_physics":["烟尘贴地向北流"],"completed_events":["支架倒下"],"characters":["路人"]}});
    let mut now = json!({"planned_scene_ids":["scene-002"],"narrative_time":"sequential",
        "continuity_mode":"independent","entry_state":{"characters":["访客"]}});
    let context = |b: &Value| super::staging::with_openings(&[previous.clone(), b.clone()], 1, json!({}));
    let item = context(&now);
    assert_eq!(item["prior_world_physics"], json!(["烟尘贴地向北流"]));
    assert!(!item.to_string().contains("支架倒下"));
    now["entry_state"]["world_physics"] = json!([]);
    assert!(context(&now).get("prior_world_physics").is_none());
    now["entry_state"] = json!({});
    now["narrative_time"] = json!("flashback");
    assert!(context(&now).get("prior_world_physics").is_none());
    now["narrative_time"] = json!("sequential");
    now["planned_scene_ids"] = json!(["scene-003"]);
    assert!(context(&now).get("prior_world_physics").is_none());
}

#[test]
fn directional_detail_only_in_sound_requests_visual_review() {
    let check = |visual: &str, sound: &str| {
        let shot = json!({"exit_state":{"world_physics":["细沙沿坡向上飞"]},
          "prompt":format!("detailed_description: {visual}\noverall_soundscape: {sound}\nnon_diegetic_music: N/A")});
        analyze(json!([shot]))["brief"]
            .to_string()
            .contains("direction_only_in_sound")
    };
    assert!(check("The ridge lies still.", "Upward sand, low wind."));
    assert!(!check(
        "Sand flies upward along the ridge.",
        "Upward sand, low wind."
    ));
    assert!(!check("The ridge lies still.", "Upward pitch, low wind."));
    assert!(!check("The ridge lies still.", "Soft footsteps."));
}

#[test]
fn one_dense_high_risk_event_requires_reblocking_not_a_cut() {
    let mut b = json!({"block_index":1,"generation_duration_sec":14,"camera_cut_points":[5],
        "action_feasibility":{"risk_level":"high"},
        "physical_events":[{"event_id":"lift","camera_cut_policy":"avoid_during_action","start_sec":0,"end_sec":11,
            "description":"风帆吃风→绳索绷紧→水手离地→荡向船舷→脚尖落稳"}]});
    let assess = |b: &Value| super::production_guards::assess_task_overload(b, 9, 3, 12);
    let result = assess(&b);
    assert_eq!(result["overload_level"],"overloaded");
    assert_eq!(result["split_recommended"],false);
    assert_eq!(result["safe_split_boundaries"],json!([]));
    let report = assess_plan_structural_load(&json!({"block_blueprints":[b]}),9);
    let note = super::staging::planning_note(&report["blocks"][0]).unwrap();
    assert!(note["suggestions"].to_string().contains("主动作"));
    b["physical_events"][0]["description"] = json!("下蹲→站稳→站稳→站稳");
    assert_ne!(assess(&b)["overload_level"], "overloaded");
}

#[test]
fn grip_side_must_survive_in_picture_text_not_screen_direction() {
    let review = |body:&str| {
        let b=json!({"motion_designs":[{"subject":"甲","contact_or_gap":"左手始终抓稳，右手转动摇柄"}],
            "prompt":format!("summary: Left hand.\ndetailed_description: {body}\noverall_soundscape: left fingers")});
        analyze(json!([b]))["brief"]["flagged_blocks"].to_string()
    };
    let missing = review("Upper-left hatch. Her right hand turns it. <d>[Chinese] 左手抓住！</d>");
    assert!(missing.contains("missing_hand_side:left"),"{missing}");
    assert!(!missing.contains("missing_hand_side:right"));
    assert!(!review("Her left fingertips hold firm as the right hand turns.").contains("missing_hand_side"));
    assert!(!review("左指扣稳旁边的支点，右手转动。").contains("missing_hand_side"));
}

#[test]
fn cut_context_preserves_the_visible_result_without_predicting_later_events() {
    let mut b=json!({"generation_duration_sec":8,"camera_cut_points":[3,3],
        "physical_events":[{"end_sec":3,"end_state":"闸门升起，卡销外露"},
            {"end_sec":4,"end_state":"访客穿门而过"}]});
    let context=|b:&Value|super::staging::with_openings(std::slice::from_ref(b),0,json!({}));
    assert_eq!(context(&b)["carry_after_cut"],json!([{"cut_sec":3.0,"result":"闸门升起，卡销外露"}]));
    for cuts in [json!([]),json!(null),json!([2.95]),json!([7])] {
        b["camera_cut_points"]=cuts;
        assert!(context(&b).get("carry_after_cut").is_none());
    }
}

#[test]
fn dialect_dedup_allows_persistent_support_after_a_cut() {
    for id in ["minimax_h3","seedance_2_0"] {
        let directive = super::video_prompt_dialects::build_dialect_prompt_directive(
            resolve_video_model_spec(id),12,"9:16",true,"dialogue");
        assert!(!directive.contains("每条视觉事实只说一次") && !directive.contains("每条事实只写一次"));
        assert!(directive.contains("切镜后") && directive.contains("持续"));
    }
}
