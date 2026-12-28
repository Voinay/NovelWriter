//! 第 42 轮三次复修离线正反测试（导演意图极性、镜内黑场位置与时长一致、RenderLab 固定标题兼容、陌生题材反例）。

use serde_json::json;

use crate::drama::screenplay::{
    cut_boundary::{self, BlackHoldAuth, BlackHoldPosition, CutDirective, CutTechnique},
    edits, h3_assembler, native, projection, script, VERSION_V2,
};
use crate::drama::shotlist_compiler::ScriptCompileConfig;
use crate::drama::video_prompt_adapter::resolve_video_model_spec;
use crate::files::archive_shotlist::build_ai_canvas_shotlist_row;

fn sample_block(frame2: &str, purpose2: &str, entry_cut: Option<&str>, black_hold: Option<serde_json::Value>, shot2_body: &str) -> serde_json::Value {
    let mut s2 = json!({"shot_id": 2, "start_ms": 4300, "duration_ms": 4700, "frame": frame2, "purpose": purpose2, "voices": []});
    if let Some(ec) = entry_cut { s2["entry_cut"] = json!(ec); }
    if let Some(bh) = black_hold { s2["black_hold"] = bh; }
    json!({
        "block_index": 1, "director_version": VERSION_V2, "no_sub_no_bgm_lock": true,
        "transition": "保持到结束。", "camera_cut_points": [4.3],
        "referenced_assets": [], "dialogue_lines": [],
        "camera_shots": [
            {"shot_id": 1, "start_ms": 0, "duration_ms": 4300, "frame": "固定中景拍采访桌。", "purpose": "建立空间", "voices": []},
            s2
        ],
        "prompt": format!(
            "subject_definitions: No external visual references.\nsummary: Interview cut test.\nretention_analysis: keep.\ndetailed_description:\n[Shot 1] Fixed medium shot of the interview desk.\n[Shot 2] At 00:04.300, the camera cuts to {shot2_body}\noverall_soundscape: quiet room tone.\nnon_diegetic_music: N/A"
        )
    })
}

#[test]
fn r42_3_cut_directive_polarity_scope_and_structured_override() {
    // 1. 中英文肯定、否定/禁止、未指定、非入口范围（purpose / 举例 / 下镜铺垫）严格区分
    assert_eq!(cut_boundary::parse_cut_directive(&json!({"frame": "Jump cut. 固定中景"})), CutDirective::Allow(CutTechnique::Jump));
    assert_eq!(cut_boundary::parse_cut_directive(&json!({"frame": "这里跳切。固定中景"})), CutDirective::Allow(CutTechnique::Jump));
    assert_eq!(cut_boundary::parse_cut_directive(&json!({"frame": "No jump cut. 固定中景"})), CutDirective::Forbid(CutTechnique::Jump));
    assert_eq!(cut_boundary::parse_cut_directive(&json!({"frame": "这里不要用跳切，保持普通切换。"})), CutDirective::Forbid(CutTechnique::Jump));
    assert_eq!(cut_boundary::parse_cut_directive(&json!({"frame": "无需匹配剪辑，正常切入。"})), CutDirective::Forbid(CutTechnique::Match));
    assert_eq!(cut_boundary::parse_cut_directive(&json!({"frame": "Avoid a match cut. 固定中景"})), CutDirective::Forbid(CutTechnique::Match));
    assert_eq!(cut_boundary::parse_cut_directive(&json!({"frame": "固定中景拍她举杯。"})), CutDirective::Unspecified);

    // 严禁刮取 purpose；举例/类比与下一镜铺垫绝不触发当镜手法
    assert_eq!(cut_boundary::parse_cut_directive(&json!({"frame": "固定中景。", "purpose": "这里说明为何适合跳切或 match cut"})), CutDirective::Unspecified);
    assert_eq!(cut_boundary::parse_cut_directive(&json!({"frame": "固定中景，类似跳切的节奏感。"})), CutDirective::Unspecified);
    assert_eq!(cut_boundary::parse_cut_directive(&json!({"frame": "固定中景拍圆形杯口。为下一镜的匹配剪辑留出轮廓。"})), CutDirective::Unspecified);
    assert_eq!(cut_boundary::parse_cut_directive(&json!({"frame": "从无遮挡门框做匹配剪辑。"})), CutDirective::Allow(CutTechnique::Match));

    // 可选结构化 entry_cut 优先于自由文本
    assert_eq!(cut_boundary::parse_cut_directive(&json!({"entry_cut": "standard", "frame": "这里跳切。"})), CutDirective::Unspecified);
    assert_eq!(cut_boundary::parse_cut_directive(&json!({"entry_cut": "match_cut", "frame": "固定特写杯口。"})), CutDirective::Allow(CutTechnique::Match));
    assert_eq!(cut_boundary::parse_cut_directive(&json!({"entry_cut": "forbid_jump_cut", "frame": "固定中景。"})), CutDirective::Forbid(CutTechnique::Jump));

    // 2. 肯定 / 禁止 / 未指定在 H3 正文与导出分镜表上有明确、可解释的交付差异，且全部保持 RenderLab 固定标题
    let spec = resolve_video_model_spec("minimax_h3");
    let plain = sample_block("固定中景。", "观察", None, None, "a fixed medium view of the witness.");
    let allow_j = sample_block("这里跳切。固定中景。", "压缩时间", None, None, "a fixed medium view of the witness.");
    let forbid_j = sample_block("这里不要用跳切，保持普通切换。", "保持连贯", None, None, "a fixed medium view of the witness.");

    let p_plain = native::clean_transition(&plain, plain["prompt"].as_str().unwrap().into());
    let p_allow = native::clean_transition(&allow_j, allow_j["prompt"].as_str().unwrap().into());
    let p_forbid = native::clean_transition(&forbid_j, forbid_j["prompt"].as_str().unwrap().into());

    assert_eq!(p_plain, p_forbid, "禁止跳切不得在 H3 正文产生跳切效果");
    assert_ne!(p_allow, p_plain, "授权跳切应在 H3 正文保留可拍视觉差异");
    for p in [&p_plain, &p_allow, &p_forbid] {
        assert!(p.contains("[Shot 2] At 00:04.300, the camera cuts to "), "须保留 RenderLab 固定标题: {p}");
        assert!(!p.to_ascii_lowercase().contains("jump cut"), "H3 正文不得带出额外 CUT 正则词: {p}");
    }
    let r_plain = build_ai_canvas_shotlist_row(1, 0, &plain, &p_plain, spec);
    let r_allow = build_ai_canvas_shotlist_row(1, 0, &allow_j, &p_allow, spec);
    let r_forbid = build_ai_canvas_shotlist_row(1, 0, &forbid_j, &p_forbid, spec);
    assert!(r_allow["transition"].as_str().unwrap().contains("跳切 (jump cut)"));
    assert!(!r_forbid["transition"].as_str().unwrap().contains("跳切"));
    assert!(r_forbid["note"].as_str().unwrap().contains("禁跳切"));
    assert!(!r_plain["note"].as_str().unwrap().contains("跳切"));

    // 禁止跳切时若正文仍强行写跳切视觉词 -> 拦截
    let mut bad_forbid = forbid_j.clone();
    bad_forbid["prompt"] = json!(p_allow);
    assert!(native::check(&bad_forbid).unwrap_err().contains("禁止跳切"));
}

#[test]
fn r42_3_black_hold_auth_duration_position_and_new_cut_guard() {
    // 1. 禁止黑场、未授权黑场、时长不符（1s vs 2s）、缺时长、位置不符（结尾授权却放开头）全部拦截
    assert_eq!(cut_boundary::parse_black_hold_auth(&json!({"frame": "禁止插入黑场。"})), BlackHoldAuth::Forbid);
    let auth1 = cut_boundary::parse_black_hold_auth(&json!({"frame": "镜头开头留一秒黑场。"}));
    assert!(matches!(auth1, BlackHoldAuth::Allow(s) if s.position == BlackHoldPosition::Opening && s.duration_ms == Some(1000)));

    let no_black = sample_block("禁止插入黑场。", "连续", None, None, "Black for one second. Fade up on a fixed hallway.");
    assert!(native::check(&no_black).unwrap_err().contains("禁止黑场"));

    let unauth = sample_block("固定走廊。", "连续", None, None, "Black for 0.5 seconds. Fade up on a fixed hallway.");
    assert!(native::check(&unauth).unwrap_err().contains("未经导演授权的黑场时长"));

    let agree = sample_block("镜头开头留一秒黑场。", "停顿", None, None, "Black for one second. Fade up on a fixed hallway.");
    assert!(native::check(&agree).is_ok(), "1s 授权匹配应通过: {:?}", native::check(&agree));

    let changed = sample_block("镜头开头留一秒黑场。", "停顿", None, None, "Black for two seconds. Fade up on a fixed hallway.");
    let err_dur = native::check(&changed).unwrap_err();
    assert!(err_dur.contains("黑场时长与导演授权不一致") && err_dur.contains("1s") && err_dur.contains("2s"), "{err_dur}");

    let missing_dur = sample_block("镜头开头留黑场。", "停顿", None, None, "Black for one second. Fade up on a fixed hallway.");
    assert!(native::check(&missing_dur).unwrap_err().contains("未明确黑场时长"));

    let wrong_pos = sample_block("镜头结尾留一秒黑场。", "收尾", None, None, "Black for one second. Fade up on a fixed hallway.");
    assert!(native::check(&wrong_pos).unwrap_err().contains("黑场位置与导演授权不一致"));

    let struct_ok = sample_block("固定走廊。", "停顿", None, Some(json!({"position": "opening", "duration_ms": 500})), "Black for 0.5 seconds. Fade up on a fixed hallway.");
    assert!(native::check(&struct_ok).is_ok());

    // 2. 比较级 Cut wider to 转为 RenderLab 兼容方位描述且幂等；先等动作再切镜（有无冠词 a）全部拦截
    let wide = sample_block("更宽机位。", "展示全景", None, None, "Cut wider to a fixed same-side medium-wide looking down the corridor.");
    let wide_clean = native::clean_transition(&wide, wide["prompt"].as_str().unwrap().into());
    assert!(wide_clean.contains("[Shot 2] At 00:04.300, the camera cuts to a wider framing, a fixed same-side medium-wide"), "{wide_clean}");
    assert_eq!(native::clean_transition(&wide, wide_clean.clone()), wide_clean);
    let mut wide_chk = wide.clone();
    wide_chk["prompt"] = json!(wide_clean.clone());
    assert!(native::check(&wide_chk).is_ok());

    // 局部补丁重放与首次组装结果完全一致
    let patched = edits::materialize(&wide_chk, &json!({"shot_edits": [{"shot": 2, "body": "Cut wider to a fixed same-side medium-wide looking down the corridor."}]})).unwrap();
    assert_eq!(native::clean_transition(&wide_chk, patched["prompt"].as_str().unwrap().into()), wide_clean);

    for bad_body in [
        "In medium shot the dog waits for a beat; a hard cut lands as the frame changes to a wide hallway.",
        "In medium shot the dog waits for a beat; hard cut lands as the frame changes to a wide hallway.",
    ] {
        let bad_blk = sample_block("中景。", "变化", None, None, bad_body);
        assert!(native::check(&bad_blk).is_err(), "先等待动作再换画幅必须拦截: {bad_body}");
    }
}

#[test]
fn r42_3_projection_validates_optional_structured_directives_and_v2_assembly() {
    let mut doc = json!({"beats": [
        {"scene": "纪录片演播室", "source": "受访者停顿片刻后指向墙上旧表。", "action": "受访者沉默后指向墙上旧表", "audience": "指向时间线索", "evidence_source": {"kind": "action"}}
    ]});
    script(&mut doc, "受访者停顿片刻后指向墙上旧表。", 18).unwrap();
    let cfg = ScriptCompileConfig { screenplay_first: true, screenplay_v2: true, ..Default::default() };

    // 非法 entry_cut 与超长 black_hold 必须在投影阶段拦截
    let bad_plan = json!({
        "lighting_color_bible": {"one_line_style_anchor": "柔和演播室侧光"},
        "tasks": [{
            "scene_type": "reveal", "shot_size": "中景", "beat_goal": "指表",
            "continuity_mode": "independent", "opening_frame_mode": "in_medias_res",
            "entry_state": {"characters": ["受访者落座"]}, "exit_state": {"characters": ["指向旧表"]},
            "camera_shots": [
                {"frame": "中景", "purpose": "停顿", "visible": ["受访者"], "beat_ids": [1], "duration_ms": 3000},
                {"frame": "特写旧表", "purpose": "看清表盘", "visible": [], "beat_ids": [1], "shows": [1], "duration_ms": 3000, "entry_cut": "wipe_dissolve"}
            ]
        }]
    });
    assert!(projection::project(&doc, bad_plan, &cfg, 4, 15).unwrap_err().contains("entry_cut"));

    // 合法可选 entry_cut="match_cut" 在 v2 拼装后保留 RenderLab 固定标题并携带图形匹配描述
    let ok_plan = json!({
        "lighting_color_bible": {"one_line_style_anchor": "柔和演播室侧光"},
        "tasks": [{
            "scene_type": "reveal", "shot_size": "中景", "beat_goal": "指表",
            "continuity_mode": "independent", "opening_frame_mode": "in_medias_res",
            "entry_state": {"characters": ["受访者落座"]}, "exit_state": {"characters": ["指向旧表"]},
            "camera_shots": [
                {"frame": "中景拍受访者腕表", "purpose": "起手", "visible": ["受访者"], "beat_ids": [1], "duration_ms": 3000},
                {"frame": "特写墙上圆表", "purpose": "呼应圆形表盘", "visible": [], "beat_ids": [1], "shows": [1], "duration_ms": 3000, "entry_cut": "match_cut"}
            ]
        }]
    });
    let (ep, _) = projection::project(&doc, ok_plan, &cfg, 4, 15).unwrap();
    let blk = &ep["video_15s_blocks"][0];
    let assembled = h3_assembler::assemble_h3_block(blk, &json!({
        "block_index": 1, "referenced_assets": [], "summary": "Watch to wall clock match.",
        "overall_soundscape": "Steady clock ticking.",
        "shots": [
            {"shot": 1, "segments": ["Close-up on the circular wristwatch."]},
            {"shot": 2, "segments": ["Match cut to a close-up of the circular wall clock."]}
        ]
    })).unwrap();
    assert!(assembled.contains("[Shot 2] At 00:03.000, the camera cuts to a graphic-matched framing, a close-up of the circular wall clock."));
    let mut chk = blk.clone();
    chk["prompt"] = json!(assembled);
    assert!(native::check(&chk).is_ok());
}
