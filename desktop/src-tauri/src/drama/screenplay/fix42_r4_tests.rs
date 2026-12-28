//! 第 42 轮统一修复独立正反测试（不依赖历史台词与词序，覆盖多题材、多语序、中英文、结构化与自由文本、终审回退）。

use serde_json::json;

use crate::drama::screenplay::{
    edits, h3_assembler, native, patch_format, projection, revisions, script, VERSION_V2,
};
use crate::drama::shotlist_compiler::ScriptCompileConfig;
use crate::drama::video_prompt_adapter::resolve_video_model_spec;
use crate::files::archive_shotlist::build_ai_canvas_shotlist_row;

fn pottery_block(frame2: &str, dur2_ms: u64, extra2: serde_json::Value, body2: &str) -> serde_json::Value {
    let mut s2 = json!({
        "shot_id": 2, "start_ms": 3500, "duration_ms": dur2_ms,
        "frame": frame2, "purpose": "延续陶艺工序观察", "voices": []
    });
    if let Some(obj) = extra2.as_object() {
        for (k, v) in obj {
            s2[k] = v.clone();
        }
    }
    json!({
        "block_index": 1, "director_version": VERSION_V2, "no_sub_no_bgm_lock": true,
        "transition": "保持到结束。", "camera_cut_points": [3.5],
        "referenced_assets": [], "dialogue_lines": [],
        "camera_shots": [
            {"shot_id": 1, "start_ms": 0, "duration_ms": 3500, "frame": "固定中景拍陶工拉坯。", "purpose": "建立动作", "voices": []},
            s2
        ],
        "prompt": format!(
            "subject_definitions: No external visual references.\nsummary: Ceramic wheel study.\nretention_analysis: keep.\ndetailed_description:\n[Shot 1] Fixed medium shot of the potter shaping wet clay on the wheel.\n[Shot 2] At 00:03.500, the camera cuts to {body2}\noverall_soundscape: soft wheel hum.\nnon_diegetic_music: N/A"
        )
    })
}

#[test]
fn r42_4_combined_forbid_and_allow_across_languages_and_word_orders() {
    let spec = resolve_video_model_spec("minimax_h3");
    let cases = [
        ("本镜禁止跳切，改以形状匹配剪辑切入。", "a close-up of the kiln rim.", "匹配剪辑", "graphic-matched"),
        ("改用匹配剪辑入镜，同时不要做跳切。", "Match cut to a close-up of the kiln rim.", "匹配剪辑", "graphic-matched"),
        ("Avoid a jump cut; use a match cut into the spinning wheel.", "a close-up of the kiln rim.", "匹配剪辑", "graphic-matched"),
        ("Use a smash cut on entry, without a jump cut.", "Cut closer to a close-up of the kiln rim.", "冲击切", "high-contrast impact"),
    ];
    for (frame, body, cn_tag, en_cue) in cases {
        let blk = pottery_block(frame, 4000, json!({}), body);
        let cleaned = native::clean_transition(&blk, blk["prompt"].as_str().unwrap().into());
        assert!(cleaned.contains("[Shot 2] At 00:03.500, the camera cuts to "), "须保持 RenderLab 固定标题: {cleaned}");
        assert!(cleaned.to_ascii_lowercase().contains(en_cue), "组合要求不得丢失正向手法 {en_cue}: {cleaned}");
        assert!(!cleaned.to_ascii_lowercase().contains("cut closer"), "不得残留比较级重复入口: {cleaned}");
        assert!(!cleaned.to_ascii_lowercase().contains("abrupt temporal jump"), "禁止项不得生效: {cleaned}");
        assert_eq!(native::clean_transition(&blk, cleaned.clone()), cleaned, "须严格幂等");
        let mut chk = blk.clone();
        chk["prompt"] = json!(cleaned.clone());
        assert!(native::check(&chk).is_ok(), "合法组合应通过: {:?}", native::check(&chk));

        let row = build_ai_canvas_shotlist_row(1, 0, &chk, &cleaned, spec);
        let tr = row["transition"].as_str().unwrap();
        assert!(tr.contains(cn_tag) && !tr.contains("镜2 跳切"), "分镜表 transition 应仅标正向手法: {tr}");
        assert!(row["note"].as_str().unwrap().contains("禁跳切"), "分镜表 note 应保留禁止约束: {}", row["note"]);
    }

    // 同一手法既要求又禁止 -> 真实冲突不得静默猜测，须拦截并上报预检
    let conflict = pottery_block("用跳切入镜，禁止跳切。", 4000, json!({}), "a close-up of the kiln rim.");
    assert!(native::check(&conflict).is_err(), "同一手法自相矛盾必须拦截");
    let struct_conflict = pottery_block("禁止匹配剪辑。", 4000, json!({"entry_cut": "match_cut"}), "a close-up of the kiln rim.");
    assert!(native::check(&struct_conflict).is_err(), "结构化授权与自由文本禁止同一手法冲突必须拦截");
}

#[test]
fn r42_4_future_scope_comma_persistence_and_quoted_dialogue_isolation() {
    let spec = resolve_video_model_spec("minimax_h3");
    // 逗号不能清空“下一镜”时间范围；引语/台词中的剪辑词绝不触发当镜执行
    let non_current_frames = [
        "下一镜，跳切到窑门外。",
        "中景跟拍陶工拉坯，动作中途禁止切镜；下一镜，匹配剪辑切到成品瓷瓶。",
        "Medium shot on the wheel; next shot, jump cut to the kiln door.",
        "中景长镜拍剪辑师对着屏幕说“这里跳切或者用匹配剪辑都行”。",
    ];
    let plain = pottery_block("中景跟拍陶工拉坯。", 4000, json!({}), "Cut closer on the same side to his hands.");
    let plain_clean = native::clean_transition(&plain, plain["prompt"].as_str().unwrap().into());

    for frame in non_current_frames {
        let blk = pottery_block(frame, 4000, json!({}), "Cut closer on the same side to his hands.");
        let cleaned = native::clean_transition(&blk, blk["prompt"].as_str().unwrap().into());
        assert_eq!(cleaned, plain_clean, "非当镜或引语中的剪辑词不得改变本镜正文 ({frame}): {cleaned}");
        assert!(!cleaned.to_ascii_lowercase().contains("cut closer"));
        let row = build_ai_canvas_shotlist_row(1, 0, &blk, &cleaned, spec);
        let tr = row["transition"].as_str().unwrap();
        assert!(!tr.contains("镜2 跳切") && !tr.contains("镜2 匹配剪辑"), "非当镜指令不得写入本镜 transition ({frame}): {tr}");
    }

    // 显式“当前镜，”逗号后仍属当镜，且先归一 Cut closer 再组合跳切
    let current = pottery_block("当前镜，跳切到窑门。", 4000, json!({}), "Cut closer on the same side to the kiln door.");
    let cur_clean = native::clean_transition(&current, current["prompt"].as_str().unwrap().into());
    assert!(cur_clean.contains("At 00:03.500, the camera cuts to an abrupt temporal jump along the same axis, a closer view on the same side"), "{cur_clean}");
    assert!(!cur_clean.to_ascii_lowercase().contains("cut closer"));
    let mut cur_chk = current.clone();
    cur_chk["prompt"] = json!(cur_clean);
    assert!(native::check(&cur_chk).is_ok());
}

#[test]
fn r42_4_black_hold_decimals_multi_event_budget_required_vs_optional_and_critic_protection() {
    // 1. 0.5秒 / 半秒 / 500毫秒 / 结构化 500ms 完全等价，小数点绝不拆句
    for (frame, extra) in [
        ("镜头开头留0.5秒黑场。", json!({})),
        ("镜头开头留半秒黑场。", json!({})),
        ("镜头开头留500毫秒黑场。", json!({})),
        ("固定中景。", json!({"black_hold": {"position": "opening", "duration_ms": 500}})),
    ] {
        let ok = pottery_block(frame, 3000, extra.clone(), "Black for 0.5 seconds. Fade up on the wet clay.");
        assert!(native::check(&ok).is_ok(), "等值 0.5s 开头黑场应全部通过 ({frame}): {:?}", native::check(&ok));
        let wrong = pottery_block(frame, 3000, extra, "Black for 2 seconds. Fade up on the wet clay.");
        let err = native::check(&wrong).unwrap_err();
        assert!(err.contains("黑场时长与导演授权不一致") && err.contains("0.5s") && err.contains("2s"), "应精确报 0.5s vs 2s ({frame}): {err}");
    }

    // 2. 禁止小数黑场与“下一镜黑场”全部拦截
    let neg_dec = pottery_block("开头禁止0.5秒黑场。", 3000, json!({}), "Black for 0.5 seconds. Fade up on the wet clay.");
    assert!(native::check(&neg_dec).unwrap_err().contains("禁止黑场"));
    let next_bh = pottery_block("下一镜开头留一秒黑场。", 3000, json!({}), "Black for one second. Fade up on the wet clay.");
    assert!(native::check(&next_bh).unwrap_err().contains("未经导演授权的黑场"));

    // 3. 2.3s 镜头只授权开头 1s，正文多出结尾 2s -> 必须拦截（不可只查首个命中，且总时长超限）
    let second_hold = pottery_block(
        "固定中景。", 2300, json!({"black_hold": {"position": "opening", "duration_ms": 1000}}),
        "Black for one second. Fade up on the wet clay. Hold on black for two seconds."
    );
    assert!(native::check(&second_hold).is_err(), "超出授权次数/总时长的第二段黑场必须拦截");

    // 4. 明确要求 vs 仅允许：必需黑场缺失或被终审补丁删掉必须拦截；仅允许（optional）可省略
    let req_missing = pottery_block("固定中景。", 3000, json!({"black_hold": {"position": "opening", "duration_ms": 500}}), "the wet clay spins.");
    assert!(native::check(&req_missing).unwrap_err().contains("缺失导演要求的黑场"));

    let opt_missing = pottery_block("固定中景。", 3000, json!({"black_hold": {"position": "opening", "duration_ms": 500, "mode": "optional"}}), "the wet clay spins.");
    assert!(native::check(&opt_missing).is_ok(), "仅允许(optional)黑场省略应合法: {:?}", native::check(&opt_missing));
    let opt_present = pottery_block("允许开头留0.5秒黑场。", 3000, json!({}), "Black for 0.5 seconds. Fade up on the wet clay.");
    assert!(native::check(&opt_present).is_ok());
    let opt_omit_text = pottery_block("允许开头留0.5秒黑场。", 3000, json!({}), "the wet clay spins.");
    assert!(native::check(&opt_omit_text).is_ok());

    // 终审 shot_edits 若把必需 0.5s 黑场删掉 -> revisions::apply 必须拒收改写并保留原黑场
    let styled = json!({"character_sheets": [], "scene_sheets": [], "prop_sheets": []});
    let cast = json!({"characters": []});
    let spec = resolve_video_model_spec("minimax_h3");
    let req_ok = pottery_block("开头留0.5秒黑场。", 3000, json!({}), "Black for 0.5 seconds. Fade up on the wet clay.");
    assert!(patch_format::pre_critic_diagnostics(&json!({"director_version": VERSION_V2, "video_15s_blocks": [req_ok.clone()]})).is_empty());
    let mut ep = json!({"director_version": VERSION_V2, "video_15s_blocks": [req_ok.clone()]});
    let applied = revisions::apply(&mut ep, &json!({}), &[json!({
        "block_index": 1, "needs_rewrite": true,
        "shot_edits": [{"shot": 2, "body": "the wet clay spins quietly."}]
    })], &styled, &cast, &[], spec).unwrap();
    assert_eq!(applied, 0, "终审补丁删掉必需黑场时必须拒收");
    assert!(ep["video_15s_blocks"][0]["prompt"].as_str().unwrap().contains("Black for 0.5 seconds"));
    assert!(ep["screenplay_review"]["revisions"]["issues"][0].as_str().unwrap().contains("缺失导演要求的黑场"));

    // 多事件（开头 0.5s + 结尾 0.5s，总镜长 4s）同时满足通过，只写一个缺必需项拦截
    let dual_ok = pottery_block(
        "镜头开头留0.5秒黑场，镜头结尾留0.5秒黑场。", 4000, json!({}),
        "Black for 0.5 seconds. Fade up on the wet clay. Hold on black for 0.5 seconds."
    );
    assert!(native::check(&dual_ok).is_ok(), "合法双黑场事件应通过: {:?}", native::check(&dual_ok));
    let dual_miss_end = pottery_block("镜头开头留0.5秒黑场，镜头结尾留0.5秒黑场。", 4000, json!({}), "Black for 0.5 seconds. Fade up on the wet clay.");
    assert!(native::check(&dual_miss_end).is_err(), "缺第二个必需黑场必须拦截");
}

#[test]
fn r42_4_legacy_cut_type_compat_and_dialogue_reaction_preservation() {
    let mut doc = json!({"beats": [{
        "scene": "剪辑室", "source": "剪辑师摇头说不用跳切。",
        "action": "剪辑师摇头按停时间线", "audience": "决定保持连贯",
        "evidence_source": {"kind": "line", "line_index": 1},
        "lines": [{"speaker": "剪辑师", "receiver": "助理", "voice_source_type": "named_character", "line": "这里别用跳切，留着呼吸。"}]
    }]});
    script(&mut doc, "剪辑师摇头说不用跳切。", 18).unwrap();
    let cfg = ScriptCompileConfig { screenplay_first: true, screenplay_v2: true, ..Default::default() };

    // 旧扩展字段 cut_type="hard_cut" 合法兼容不中断导演投影；台词中提“跳切”绝不误判为切点
    let plan = json!({
        "lighting_color_bible": {"one_line_style_anchor": "冷色显示器微光"},
        "tasks": [{
            "scene_type": "dialogue", "shot_size": "中景", "beat_goal": "决定保留呼吸",
            "continuity_mode": "independent", "opening_frame_mode": "in_medias_res",
            "entry_state": {"characters": ["剪辑师坐桌前"]}, "exit_state": {"characters": ["时间线停住"]},
            "camera_shots": [
                {"frame": "中景拍剪辑师按停键盘", "purpose": "交代发声", "visible": ["剪辑师"], "beat_ids": [1], "shows": [1], "duration_ms": 3000,
                 "voices": [{"line_id": 1, "mode": "sync"}]},
                {"frame": "反打助理点头回应", "purpose": "听者反应", "visible": ["助理"], "beat_ids": [1], "duration_ms": 2000, "cut_type": "hard_cut"}
            ]
        }]
    });
    let (ep, _) = projection::project(&doc, plan, &cfg, 4, 15).expect("旧扩展 cut_type=hard_cut 不得阻断导演投影");
    let blk = &ep["video_15s_blocks"][0];
    let assembled = h3_assembler::assemble_h3_block(blk, &json!({
        "block_index": 1, "referenced_assets": [], "summary": "Editor keeps the pause.",
        "overall_soundscape": "Soft keyboard click.",
        "shots": [
            {"shot": 1, "segments": ["Medium shot of the editor pausing the timeline. ", {"voice": "V1"}]},
            {"shot": 2, "segments": ["Cut closer to the assistant nodding quietly."]}
        ]
    })).unwrap();
    assert!(assembled.contains("[Shot 2] At 00:03.000, the camera cuts to a closer view of the assistant nodding quietly."));
    let mut chk = blk.clone();
    chk["prompt"] = json!(assembled.clone());
    assert!(native::check(&chk).is_ok());

    // 局部补丁重放完全幂等
    let patched = edits::materialize(&chk, &json!({"shot_edits": [{"shot": 2, "body": "Cut closer to the assistant nodding quietly."}]})).unwrap();
    assert_eq!(native::clean_transition(&chk, patched["prompt"].as_str().unwrap().into()), assembled);
}
