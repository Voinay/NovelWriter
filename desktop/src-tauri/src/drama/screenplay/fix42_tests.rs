//! 第 42 轮正反成对离线回归测试（全通用合成夹具，不含具体作品/模型特例）。
//! 覆盖：1) 唯一证据契约与主次歧义；2) 切镜归属、片尾切黑与含 cut 日常词；3) 旧版括注主体兼容与原声/重播区分；
//! 4) 陌生题材合成夹具（庭审录音重播 + 接力赛换镜）；5) 缓存指纹与原稿保护。

use serde_json::json;

use crate::drama::screenplay::{
    edits, h3_assembler, native, patch_format, projection, revisions, script, subject_binding,
    v2_guard, VERSION, VERSION_V2, WRITER,
};
use crate::drama::shotlist_compiler::ScriptCompileConfig;
use crate::drama::video_prompt_adapter::resolve_video_model_spec;

#[test]
fn fix42_1_evidence_single_contract_dual_compat_and_priority_ambiguity() {
    // 1. WRITER 指令与 JSON 示例只索取唯一的 evidence_source，不再要求 evidence_from
    assert!(WRITER.contains("\"evidence_source\":{\"kind\":\"action\"}"));
    assert!(!WRITER.contains("\"evidence_from\""));
    assert!(!WRITER.contains("都要 evidence_from"));

    let base_beat = || json!({
        "scene": "值班室", "source": "他按下闸刀并喊停。",
        "action": "甲按下闸刀切断电源", "audience": "停电成功",
        "lines": [{"speaker": "甲", "receiver": "乙", "voice_source_type": "named_character", "line": "停电了！"}]
    });

    // 2. 双字段完全一致（dual_identical）与旧字段匹配多项主证据（dual_primary_subset）无损合并并保留完整集合
    let mut doc_id = json!({"beats": [{
        "scene": "值班室", "source": "他按下闸刀并喊停。", "action": "甲按下闸刀", "audience": "停电",
        "evidence_source": {"kind": "action"}, "evidence_from": "action"
    }]});
    script(&mut doc_id, "他按下闸刀并喊停。", 18).unwrap();
    assert_eq!(doc_id["beats"][0]["evidence_compat"]["origin"], "dual_identical");

    let mut b_sub = base_beat();
    b_sub["evidence_source"] = json!([{"kind": "line", "line_index": 1}, {"kind": "action"}]);
    b_sub["evidence_from"] = json!(1);
    let mut doc_sub = json!({"beats": [b_sub]});
    script(&mut doc_sub, "他按下闸刀并喊停。", 18).unwrap();
    assert_eq!(doc_sub["beats"][0]["evidence_compat"]["origin"], "dual_primary_subset");
    assert_eq!(doc_sub["beats"][0]["evidence_line_id"], 1);
    assert_eq!(doc_sub["beats"][0]["evidence_sources"].as_array().unwrap().len(), 2);

    // 3. 主次不一致（首项为 line，旧字段指向第 2 项 action）-> 精确报主次冲突，不盲选不丢台词
    let mut b_prio = base_beat();
    b_prio["evidence_source"] = json!([{"kind": "line", "line_index": 1}, {"kind": "action"}]);
    b_prio["evidence_from"] = json!("action");
    let err = script(&mut json!({"beats": [b_prio]}), "他按下闸刀并喊停。", 18).unwrap_err();
    assert!(err.contains("节拍 1") && err.contains("主次冲突"), "应报主次冲突: {err}");

    // 4. 矛盾引用、空数组、越界、直填 line_id、伪造程序字段全部拦截
    let bad_cases = [
        json!({"evidence_source": {"kind": "action"}, "evidence_from": 1}),
        json!({"evidence_source": []}),
        json!({"evidence_source": {"kind": "line", "line_index": 0}}),
        json!({"evidence_source": {"kind": "line", "line_index": 9}}),
        json!({"evidence_source": {"kind": "line", "line_id": 1}}),
        json!({"evidence_source": {"kind": "line", "line_index": 1, "line_id": 999}}),
        json!({"evidence_source": {"kind": "action"}, "evidence_sources": [{"kind": "action", "evidence": "x"}]}),
        json!({"evidence_source": {"kind": "action"}, "evidence_compat": {"origin": "fake"}}),
    ];
    for extra in bad_cases {
        let mut b = base_beat();
        for (k, v) in extra.as_object().unwrap() {
            b[k] = v.clone();
        }
        assert!(script(&mut json!({"beats": [b]}), "他按下闸刀并喊停。", 18).is_err(), "应拦截非法证据: {extra}");
    }
}

#[test]
fn fix42_2_cut_ownership_terminal_black_idioms_and_patch_idempotency() {
    let make_blk = |transition: &str, s1: &str, s2: &str| json!({
        "block_index": 1, "director_version": VERSION_V2, "no_sub_no_bgm_lock": true,
        "continuity_mode": "independent", "opening_frame_mode": "in_medias_res",
        "transition": transition, "camera_cut_points": [4.0],
        "referenced_assets": ["@drama{char-001:甲}"],
        "dialogue_lines": [{"line_id": 1, "speaker": "甲", "voice_source_type": "named_character", "line": "Cut to the chase!"}],
        "camera_shots": [
            {"shot_id": 1, "start_ms": 0, "duration_ms": 4000, "visible": ["甲"], "voices": [{"slot": "[[V1]]", "line_id": 1, "speaker": "甲", "speaker_no": 1, "mode": "sync", "language": "English", "text": "Cut to the chase!"}]},
            {"shot_id": 2, "start_ms": 4000, "duration_ms": 4000, "visible": ["甲"], "voices": []}
        ],
        "prompt": format!(
            "subject_definitions: <Subject 1> is @drama{{char-001:甲}}.\nsummary: Test.\nretention_analysis: keep.\ndetailed_description:\n[Shot 1] {s1}\n[Shot 2] At 00:04.000, the camera cuts to {s2}\noverall_soundscape: room tone.\nnon_diegetic_music: N/A"
        )
    });

    // 1. 第 2 镜重复 Cut to、入镜 hard cut lands、末镜授权硬切黑、rack focus、声桥、含 cut 日常词/对白均合法且幂等
    let blk_ok = make_blk(
        "在停手上收尾，硬切黑；不另加黑场时长。",
        "<Subject 1> cuts along the paper seam, rack focus to the blade, (S1) speaking with synced lips: <d>[English] Cut to the chase!</d> Voice continues seamlessly across the cut.",
        "Cut to a fixed close-up; hard cut lands as her breath settles, tearing the ticket cut to pieces. Hold for 1.2 seconds, then cut to black at the endpoint without adding a black hold."
    );
    let once = native::clean_transition(&blk_ok, blk_ok["prompt"].as_str().unwrap().into());
    let twice = native::clean_transition(&blk_ok, once.clone());
    assert_eq!(once, twice, "切点归一化必须严格幂等");
    assert!(!once.contains("the camera cuts to Cut to "));
    assert!(!once.contains("cut to black"));
    let mut checked_blk = blk_ok.clone();
    checked_blk["prompt"] = json!(once.clone());
    assert!(native::check(&checked_blk).is_ok(), "合法归一化后应通过门禁: {:?}", native::check(&checked_blk));

    // 2. 局部 shot_edits 补丁重放与首次组装结果完全一致
    let patched = edits::materialize(&checked_blk, &json!({
        "shot_edits": [{"shot": 2, "body": "Cut to a fixed close-up; hard cut lands as her breath settles, tearing the ticket cut to pieces. Hold for 1.2 seconds, then cut to black at the endpoint without adding a black hold."}]
    })).unwrap();
    let patched_clean = native::clean_transition(&checked_blk, patched["prompt"].as_str().unwrap().into());
    assert_eq!(patched_clean, once, "首次组装与补丁重放输出须完全一致");

    // 3. 镜中真实新切镜、提前切黑（在 Shot 1）、未授权切黑（转场为渐隐）必须拦截并精确定位
    let mid_cut = make_blk("原机位留画。", "<Subject 1> pauses. (S1) speaking with synced lips: <d>[English] Cut to the chase!</d>", "A fixed wide. She turns. Cut to his clenched hand.");
    let err_mid = native::check(&mid_cut).unwrap_err();
    assert!(err_mid.contains("摄影镜头 2") && err_mid.contains("Cut to"), "应精确定位镜中真实切点: {err_mid}");

    let early_black = make_blk("硬切黑。", "<Subject 1> freezes, then cut to black. (S1) speaking with synced lips: <d>[English] Cut to the chase!</d>", "A wide shot.");
    assert!(native::check(&early_black).is_err(), "非末镜提前切黑必须拦截");

    let unauth_black = make_blk("渐隐收尾。", "<Subject 1> (S1) speaking with synced lips: <d>[English] Cut to the chase!</d>", "Hold for 1.2 seconds, then cut to black at the endpoint.");
    assert!(native::check(&unauth_black).is_err(), "转场未授权硬切黑时不得放行切黑");

    // 4. 程序预检仅在存在未解决缺陷时输出定位提示，干净稿返回空
    assert!(patch_format::pre_critic_diagnostics(&json!({"director_version": VERSION_V2, "video_15s_blocks": [checked_blk]})).is_empty());
    let diags = patch_format::pre_critic_diagnostics(&json!({"director_version": VERSION_V2, "video_15s_blocks": [mid_cut]}));
    assert_eq!(diags.len(), 1);
    assert!(diags[0].contains("T01") && diags[0].contains("摄影镜头 2"));
}

#[test]
fn fix42_3_legacy_parenthetical_subjects_and_malicious_rejection() {
    let styled = json!({
        "character_sheets": [
            {"asset_id": "char-001", "name": "甲", "aliases": ["老甲"]},
            {"asset_id": "char-002", "name": "乙"}
        ],
        "scene_sheets": [], "prop_sheets": [{"asset_id": "prop-001", "name": "铁盒"}]
    });
    let cast = json!({"characters": [{"character_id": "char-001", "name": "甲"}, {"character_id": "char-002", "name": "乙"}]});
    let legacy_prompt = "subject_definitions: <Subject 1> (man in a navy coat) is @drama{char-001:甲}; <Subject 2> (woman holding the box) is @drama{char-002:乙}; <Subject 3> (dented tin box) is @drama{prop-001:铁盒}.\nsummary: Box handoff.\nretention_analysis: keep.\ndetailed_description:\n[Shot 1] <Subject 1> hands <Subject 3> to <Subject 2> across the counter.\noverall_soundscape: quiet room.\nnon_diegetic_music: N/A";
    let blk = json!({
        "block_index": 1, "director_version": VERSION, "no_sub_no_bgm_lock": true,
        "generation_duration_sec": 6, "camera_cut_points": [],
        "referenced_assets": ["@drama{char-001:甲}", "@drama{char-002:乙}", "@drama{prop-001:铁盒}"],
        "dialogue_lines": [], "camera_shots": [{"shot_id": 1, "start_ms": 0, "duration_ms": 6000, "voices": []}],
        "prompt": legacy_prompt
    });
    let spec = resolve_video_model_spec("minimax_h3");

    // 1. 合法括注在终审 shot_edits 与导出前核验均通过，且无损保留服装/持有人描述
    let mut ep = json!({"director_version": VERSION, "video_15s_blocks": [blk.clone()]});
    let applied = revisions::apply(&mut ep, &json!({}), &[json!({
        "block_index": 1, "needs_rewrite": true,
        "shot_edits": [{"shot": 1, "body": "<Subject 1> slides <Subject 3> to <Subject 2> across the oak counter."}]
    })], &styled, &cast, &[], spec).unwrap();
    assert_eq!(applied, 1, "旧版合法括注应兼容通过: {:?}", ep["screenplay_review"]["revisions"]["issues"]);
    let after = ep["video_15s_blocks"][0]["prompt"].as_str().unwrap();
    assert!(after.contains("<Subject 1> (man in a navy coat) is @drama{char-001:甲}"), "不得删掉合法造型括注");
    assert!(after.contains("<Subject 2> (woman holding the box) is @drama{char-002:乙}"), "不得删掉持有人括注");
    assert!(subject_binding::verify_export_v2_block(&ep["video_15s_blocks"][0], &styled, &cast).is_ok());

    // 2. 身份互换、恶意括注夹带第二标签、乱序孤立标签、重复编号、声纹冒充视觉、未登记变体必须拦截
    let bad_defs = [
        legacy_prompt.replace("char-001:甲", "TMP").replace("char-002:乙", "char-001:甲").replace("TMP", "char-002:乙"),
        legacy_prompt.replace("(man in a navy coat)", "(man @drama{char-999:伪造})"),
        legacy_prompt.replace("<Subject 1> (man in a navy coat) is @drama{char-001:甲}", "is @drama{char-001:甲} <Subject 1>"),
        legacy_prompt.replace("<Subject 2>", "<Subject 1>"),
        legacy_prompt.replace("@drama{char-001:甲}", "@drama{char-001#voice/v1:甲}"),
        legacy_prompt.replace("@drama{char-001:甲}", "@drama{char-001__outfit-99:甲·假衣}"),
    ];
    for bad in bad_defs {
        let mut ep_bad = json!({"director_version": VERSION, "video_15s_blocks": [blk.clone()]});
        let n = revisions::apply(&mut ep_bad, &json!({}), &[json!({"block_index": 1, "needs_rewrite": true, "prompt": bad})], &styled, &cast, &[], spec).unwrap();
        assert_eq!(n, 0, "非法旧版定义必须拦截");
    }
}

#[test]
fn fix42_4_synthetic_courtroom_replay_and_track_relay_boundaries() {
    // 合成夹具 A（陌生题材·庭审）：证人当庭说出一句 + 随后法庭录音设备重播同一句 -> 两者均合法；声音槽外裸复写继续拦截
    let court_blk = json!({
        "block_index": 1, "director_version": VERSION_V2, "no_sub_no_bgm_lock": true,
        "camera_cut_points": [4.0],
        "referenced_assets": ["@drama{char-001:证人}", "@drama{prop-001:证物录音机}"],
        "dialogue_lines": [
            {"line_id": 1, "speaker": "证人", "voice_source_type": "named_character", "line": "我从未签过那份协议。"},
            {"line_id": 2, "speaker": "证人", "voice_source_type": "device_prompt", "line": "我从未签过那份协议。"}
        ],
        "camera_shots": [
            {"shot_id": 1, "start_ms": 0, "duration_ms": 4000, "visible": ["证人"], "voices": [{"slot": "[[V1]]", "line_id": 1, "speaker": "证人", "speaker_no": 1, "mode": "sync", "language": "Chinese", "text": "我从未签过那份协议。"}]},
            {"shot_id": 2, "start_ms": 4000, "duration_ms": 4000, "visible": ["证人"], "voices": [{"slot": "[[V2]]", "line_id": 2, "speaker": "证人", "speaker_no": 1, "mode": "device", "language": "Chinese", "text": "我从未签过那份协议。"}]}
        ]
    });
    let spec_ok = json!({
        "block_index": 1, "referenced_assets": ["@drama{char-001:证人}", "@drama{prop-001:证物录音机}"],
        "summary": "Witness testimony contrasted with courtroom tape replay.",
        "overall_soundscape": "Hushed courtroom murmur and tape hiss.",
        "shots": [
            {"shot": 1, "segments": [{"ref": "char-001"}, " testifies calmly at the stand. ", {"voice": "V1"}]},
            {"shot": 2, "segments": ["Close-up on ", {"ref": "prop-001"}, " playing back while ", {"ref": "char-001"}, " keeps lips tightly shut. ", {"voice": "V2"}]}
        ]
    });
    let prompt_ok = h3_assembler::assemble_h3_block(&court_blk, &spec_ok).unwrap();
    assert_eq!(prompt_ok.matches("<d>[Chinese] 我从未签过那份协议。</d>").count(), 2, "当庭原声与设备重播应各自完整保留");
    assert!(v2_guard::detect_bare_duplicate_dialogue(&court_blk, &prompt_ok).is_empty());

    // 紧跟 </d> 裸复写同句（类似 1D）必须继续拦截
    let bare_dup_prompt = prompt_ok.replace("</d>", "</d> 『我从未签过那份协议。』");
    assert!(!v2_guard::detect_bare_duplicate_dialogue(&court_blk, &bare_dup_prompt).is_empty());

    // 合成夹具 B（陌生题材·田径接力）：第 1 镜一镜看清交棒，第 2 镜换机位跟跑（入口重复 Cut to 自动归一，镜中假切被拦）
    let mut doc = json!({"beats": [
        {"scene": "田径场跑道", "source": "一棒把接力棒拍进二棒掌心，二棒加速冲出。", "action": "一棒将接力棒拍入二棒掌心，二棒攥紧起步", "audience": "交接成功", "evidence_source": {"kind": "action"}},
        {"scene": "田径场跑道", "source": "二棒冲入直道。", "action": "二棒全速冲入直道", "audience": "进入冲刺", "evidence_source": {"kind": "action"}}
    ]});
    script(&mut doc, "一棒把接力棒拍进二棒掌心，二棒加速冲出。二棒冲入直道。", 18).unwrap();
    let plan = json!({
        "lighting_color_bible": {"one_line_style_anchor": "正午晴空自然光"},
        "tasks": [{
            "scene_type": "action", "shot_size": "中景", "beat_goal": "交棒与冲刺",
            "continuity_mode": "independent", "opening_frame_mode": "in_medias_res",
            "entry_state": {"characters": ["一棒持棒逼近"]}, "exit_state": {"characters": ["二棒持棒入直道"]},
            "camera_shots": [
                {"frame": "跟拍一棒将棒拍入二棒掌心", "purpose": "连续交接", "visible": ["一棒", "二棒"], "beat_ids": [1], "shows": [1], "duration_ms": 5000},
                {"frame": "低机位拍二棒冲入直道", "purpose": "换机位冲刺", "visible": ["二棒"], "beat_ids": [2], "shows": [2], "duration_ms": 4000}
            ]
        }]
    });
    let (ep, _) = projection::project(&doc, plan, &ScriptCompileConfig { screenplay_first: true, screenplay_v2: true, ..Default::default() }, 4, 15).unwrap();
    let blk = &ep["video_15s_blocks"][0];
    assert_eq!(blk["camera_cut_points"], json!([5.0]));
    let relay_spec = json!({
        "block_index": 1, "referenced_assets": [],
        "summary": "Clean baton pass into sprint.", "overall_soundscape": "Spikes on track.",
        "shots": [
            {"shot": 1, "segments": ["Tracking side shot as runner one slaps the baton into runner two's open palm in one unbroken move."]},
            {"shot": 2, "segments": ["Cut to a low-angle front view as runner two drives down the straightaway."]}
        ]
    });
    let relay_prompt = h3_assembler::assemble_h3_block(blk, &relay_spec).unwrap();
    assert!(!relay_prompt.contains("the camera cuts to Cut to "));
    let mut check_blk = blk.clone();
    check_blk["prompt"] = json!(relay_prompt);
    assert!(native::check(&check_blk).is_ok());
}

#[test]
fn fix42_5_special_match_cut_preserved_negated_black_and_unauthorized_black_hold_blocked() {
    use crate::files::archive_shotlist::build_ai_canvas_shotlist_row;

    // 1. 陌生题材（交响乐/厨房形状匹配剪辑）：导演锁定 match cut 时保留 match cut to；未锁定时绝不静默降级为普通切
    let locked_match_blk = json!({
        "block_index": 1, "director_version": VERSION_V2, "no_sub_no_bgm_lock": true,
        "transition": "鼓点收尾，硬切黑；不另加黑场时长。", "camera_cut_points": [4.0],
        "referenced_assets": [], "dialogue_lines": [],
        "camera_shots": [
            {"shot_id": 1, "start_ms": 0, "duration_ms": 4000, "frame": "俯拍旋转的黑胶唱片", "voices": []},
            {"shot_id": 2, "start_ms": 4000, "duration_ms": 4000, "frame": "从圆盘边缘做形状匹配剪辑（match cut）切入滚沸汤锅", "voices": []}
        ],
        "prompt": "subject_definitions: No external visual references.\nsummary: Vinyl to pot match cut.\nretention_analysis: keep.\ndetailed_description:\n[Shot 1] Overhead view of a spinning vinyl record.\n[Shot 2] At 00:04.000, the camera cuts to Match cut to an overhead view of a simmering circular soup pot. Hold for 1.2 seconds, then cut to black at the endpoint without adding a black hold.\noverall_soundscape: soft vinyl crackle.\nnon_diegetic_music: N/A"
    });
    let cleaned = native::clean_transition(&locked_match_blk, locked_match_blk["prompt"].as_str().unwrap().into());
    assert!(cleaned.contains("At 00:04.000, the camera cuts to a graphic-matched framing, an overhead view"), "应保持 RenderLab 固定标题并保留匹配关系: {cleaned}");
    assert!(!cleaned.to_ascii_lowercase().contains("match cut to"));
    assert!(!cleaned.contains("cut to black"));
    assert_eq!(native::clean_transition(&locked_match_blk, cleaned.clone()), cleaned, "必须幂等");
    let mut ok_match = locked_match_blk.clone();
    ok_match["prompt"] = json!(cleaned.clone());
    assert!(native::check(&ok_match).is_ok(), "合法 match cut 与授权片尾切黑应通过: {:?}", native::check(&ok_match));

    // 导出分镜表 transition 同时保留导演匹配剪辑与片尾切黑指令（且不污染 H3 固定标题）
    let spec = resolve_video_model_spec("minimax_h3");
    let row = build_ai_canvas_shotlist_row(1, 0, &ok_match, &cleaned, spec);
    assert!(row["transition"].as_str().unwrap().contains("硬切黑"), "导出分镜表应保留导演片尾切黑指令: {row}");
    assert!(row["transition"].as_str().unwrap().contains("匹配剪辑 (match cut)"), "导出分镜表应可核对匹配剪辑: {row}");

    // 未锁定 match cut 却擅写 Match cut to -> 不得静默降级为普通切，必须拦截
    let mut unauth_match = locked_match_blk.clone();
    unauth_match["camera_shots"][1]["frame"] = json!("俯拍滚沸汤锅");
    assert!(native::check(&unauth_match).is_err(), "未授权 Match cut 不得静默降级通过");

    // 2. 比较级方位重复 `Cut closer/lower` 转为 RenderLab 兼容的镜内方位短语，保持幂等且消除冗余词
    let comp_blk = json!({
        "block_index": 1, "director_version": VERSION_V2, "no_sub_no_bgm_lock": true,
        "transition": "保持到结束。", "camera_cut_points": [3.0],
        "referenced_assets": [], "dialogue_lines": [],
        "camera_shots": [
            {"shot_id": 1, "start_ms": 0, "duration_ms": 3000, "frame": "中景", "voices": []},
            {"shot_id": 2, "start_ms": 3000, "duration_ms": 3000, "frame": "更近同侧机位", "voices": []}
        ],
        "prompt": "subject_definitions: No external visual references.\nsummary: Closer.\nretention_analysis: keep.\ndetailed_description:\n[Shot 1] Wide room.\n[Shot 2] At 00:03.000, the camera cuts to Cut closer on the same side to her face.\noverall_soundscape: room tone.\nnon_diegetic_music: N/A"
    });
    let comp_clean = native::clean_transition(&comp_blk, comp_blk["prompt"].as_str().unwrap().into());
    assert!(comp_clean.contains("At 00:03.000, the camera cuts to a closer view on the same side"), "应保持 RenderLab 固定标题并保留更近方位: {comp_clean}");
    assert!(!comp_clean.to_ascii_lowercase().contains("cut closer"));
    assert_eq!(native::clean_transition(&comp_blk, comp_clean.clone()), comp_clean);
    let mut comp_chk = comp_blk.clone();
    comp_chk["prompt"] = json!(comp_clean);
    assert!(native::check(&comp_chk).is_ok());

    // 3. 否定切黑（禁止切黑 / Do not cut to black）、未经授权的一秒黑场（black_open）、先动作后切镜（second_cut）全部拦截
    for neg_tr in ["停在原处，禁止切黑，保持到结束。", "Hold to the end. Do not cut to black."] {
        let mut neg_blk = locked_match_blk.clone();
        neg_blk["transition"] = json!(neg_tr);
        assert!(native::check(&neg_blk).is_err(), "否定转场不得授权切黑: {neg_tr}");
    }
    let mut black_open = comp_blk.clone();
    black_open["prompt"] = json!(comp_blk["prompt"].as_str().unwrap().replace("Cut closer on the same side to her face.", "Cut to black for one second. Fade up on her face."));
    assert!(native::check(&black_open).is_err(), "未经授权的 1 秒黑场插入必须拦截");

    let mut second_cut = comp_blk.clone();
    second_cut["prompt"] = json!(comp_blk["prompt"].as_str().unwrap().replace("Cut closer on the same side to her face.", "The dog waits for a beat; hard cut lands on her face."));
    assert!(native::check(&second_cut).is_err(), "先发生等待动作再硬切到新对象必须拦截");
}
