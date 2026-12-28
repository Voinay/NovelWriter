//! P1b 阶段离线回归验收测试（覆盖 1.5 结构化逐镜 H3 拼装/裸复写/裸主体、1.6 导出契约等价、1.7 双版本读写/未知版本拦截/分工序缓存与回滚）。

use serde_json::json;
use std::fs;

use crate::drama::episode_verifier::sync_and_verify_episode_refs;
use crate::drama::h3_subject_guard::verify_and_safely_bind_h3_subjects;
use crate::drama::screenplay::h3_assembler::{
    assemble_h3_block, detect_bare_duplicate_dialogue, detect_bare_subject_tags, VERSION_V2,
};
use crate::drama::screenplay::{cache, native, projection, script, VERSION};
use crate::drama::shotlist_compiler::ScriptCompileConfig;
use crate::drama::video_prompt_adapter::resolve_video_model_spec;

#[test]
fn p1b_1_5_structured_h3_assembly_bare_duplicate_and_bare_subject_guards() {
    let mut doc = json!({"beats":[
        {"scene":"签字室","source":"签好了。","action":"甲落笔签字，乙听见后递回笔","audience":"完成签约","evidence_from":"action",
         "lines":[
             {"speaker":"甲","receiver":"乙","voice_source_type":"named_character","line":"我签好了，别再反悔。"},
             {"speaker":"乙","receiver":"甲","voice_source_type":"named_character","line":"放心，白纸黑字。"}
         ]}
    ]});
    script(&mut doc, "签好了。", 18).unwrap();
    let cfg = ScriptCompileConfig { screenplay_first: true, screenplay_v2: true, ..Default::default() };
    let plan = json!({"lighting_color_bible":{"one_line_style_anchor":"冷白灯"},"tasks":[{
        "scene_type":"dialogue","shot_size":"中景","beat_goal":"签字确认","continuity_mode":"independent","opening_frame_mode":"in_medias_res",
        "entry_state":{"characters":["甲握笔"]},"exit_state":{"characters":["签约完成"]},
        "camera_shots":[
            {"frame":"甲落笔签字","purpose":"签约","visible":["甲","乙"],"beat_ids":[1],"shows":[1],"duration_ms":4000,
             "voices":[{"line_id":1,"mode":"sync"}]},
            {"frame":"乙接笔点头","purpose":"回应","visible":["乙"],"beat_ids":[1],"duration_ms":3000,
             "voices":[{"line_id":2,"mode":"sync"}]}
        ]
    }]});
    let (mut ep, _) = projection::project(&doc, plan, &cfg, 4, 15).unwrap();
    ep["director_version"] = json!(VERSION_V2);
    ep["screenplay"] = doc;
    assert_eq!(ep["video_15s_blocks"][0]["director_version"], VERSION_V2);

    // 1. v2 结构化逐镜输入（模型不输出台词原文）-> 程序唯一拼装 6 段 H3
    let structured = json!({
        "block_index": 1,
        "referenced_assets": [
            "@drama{char-001:甲}", "@drama{char-002:乙}", "@drama{scene-001:签字室}",
            "@drama{char-001#voice/clip-1:甲}", "@drama{char-002#voice/clip-2:乙}"
        ],
        "summary": "Calm signing across a steel desk.",
        "retention_notes": {"char-001": "keep dark coat", "char-002": "keep glasses"},
        "overall_soundscape": "Pen scratch and fluorescent hum.",
        "shots": [
            {"shot": 1, "segments": [{"ref": "char-001"}, " signs the paper calmly. ", {"voice": "V1"}]},
            {"shot": 2, "segments": ["a close-up of ", {"ref": "char-002"}, " nodding. ", {"voice": "V2"}]}
        ]
    });
    let assembled = assemble_h3_block(&ep["video_15s_blocks"][0], &structured).unwrap();
    assert!(assembled.contains("subject_definitions: <Subject 1> is @drama{char-001:甲}; <Subject 2> is @drama{char-002:乙}; <Subject 3> is @drama{scene-001:签字室}."));
    assert!(assembled.contains("[Shot 1] <Subject 1> signs the paper calmly. (S1) speaking with synced lips: <d>[Chinese] 我签好了，别再反悔。</d>"));
    assert!(assembled.contains("[Shot 2] At 00:04.000, the camera cuts to a close-up of <Subject 2> nodding. (S2) speaking with synced lips: <d>[Chinese] 放心，白纸黑字。</d>"));
    assert!(assembled.contains("non_diegetic_music: N/A"));
    ep["video_15s_blocks"][0]["prompt"] = json!(assembled);
    ep["video_15s_blocks"][0]["referenced_assets"] = structured["referenced_assets"].clone();
    assert!(native::conflicts(&mut ep).is_empty(), "{:?}", ep["director_checks"]);

    // 2. 裸复写对白检测：拦截 <d> 之外裸写台词，但豁免道具纸面文字与合法双事件复诵
    let blk = &ep["video_15s_blocks"][0];
    let bare_dup_prompt = blk["prompt"].as_str().unwrap()
        .replace("signs the paper calmly.", "says 我签好了，别再反悔。 while signing.");
    assert!(!detect_bare_duplicate_dialogue(blk, &bare_dup_prompt).is_empty());

    let prop_text_prompt = blk["prompt"].as_str().unwrap()
        .replace("signs the paper calmly.", "points at the contract paper reads 放心，白纸黑字。");
    assert!(detect_bare_duplicate_dialogue(blk, &prop_text_prompt).is_empty(), "纸面道具文字应豁免");

    let repeat_blk = json!({
        "dialogue_lines": [{"line": "别碰那个箱子！"}, {"line": "别碰那个箱子！"}],
        "camera_shots": [{"voices": [{"text": "别碰那个箱子！"}, {"text": "别碰那个箱子！"}]}]
    });
    let repeat_prompt = "detailed_description:\n[Shot 1] <Subject 1> warns: <d>[Chinese] 别碰那个箱子！</d> Steps closer: <d>[Chinese] 别碰那个箱子！</d>\noverall_soundscape: wind.";
    assert!(detect_bare_duplicate_dialogue(&repeat_blk, repeat_prompt).is_empty(), "合法双事件复诵应保留");

    // 3. 裸 Subject N（缺尖括号）检测并阻断 technical_render_ready（模拟 Flash《举刀》4 处历史问题）
    let bare_subj_prompt = "subject_definitions: <Subject 1> is @drama{char-001:甲}; <Subject 2> is @drama{char-002:乙}.\nsummary: Blade.\nretention_analysis: keep.\ndetailed_description:\n[Shot 1] Subject 1 raises blade as Subject 2 steps back. Subject 1 freezes while Subject 2 watches.\noverall_soundscape: silence.\nnon_diegetic_music: N/A";
    let bare_hits = detect_bare_subject_tags(bare_subj_prompt);
    assert_eq!(bare_hits.len(), 4);
    let mut bare_ep = json!({"director_version": VERSION, "video_15s_blocks": [{"row_id": "s1", "prompt": bare_subj_prompt}]});
    let subj_issues = verify_and_safely_bind_h3_subjects(&mut bare_ep, resolve_video_model_spec("minimax_h3"));
    assert!(subj_issues.iter().filter(|i| i["kind"] == "h3_bare_subject_tag").count() == 4);
}

#[test]
fn p1b_1_7_unknown_version_rejected_stage_keys_and_safe_rollback() {
    // 1. 未知版本 screenplay/99 绝不静默降级为旧版
    let mut unknown_ep = json!({
        "episode_num": 1, "director_version": "screenplay/99", "compile_status": "completed",
        "video_15s_blocks": [{"row_id": "s1", "director_version": "screenplay/99", "prompt": "ok"}]
    });
    let conflicts = native::conflicts(&mut unknown_ep);
    assert!(!conflicts.is_empty() && conflicts[0].contains("screenplay/99"));
    assert!(cache::reuse(&[unknown_ep.clone()], 1, "k", true).unwrap_err().message.contains("screenplay/99"));

    let tmp = std::env::temp_dir().join(format!("nw_p1b_ver_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(tmp.join("drama")).unwrap();
    let rep = sync_and_verify_episode_refs(
        &mut unknown_ep, &tmp, &json!({"character_sheets":[]}), &json!({"characters":[]}),
        resolve_video_model_spec("minimax_h3"),
    );
    assert_eq!(rep["technical_render_ready"], false);

    // 2. 分工序缓存指纹：纳入完整上下文依赖；改画幅/方言不失效 screenplay_key；改方言/静音锁不失效 direction_key
    let cfg_base = ScriptCompileConfig { screenplay_first: true, screenplay_v2: true, aspect_ratio: "9:16".into(), target_video_model: "minimax_h3".into(), ..Default::default() };
    let cfg_ratio = ScriptCompileConfig { aspect_ratio: "16:9".into(), ..cfg_base.clone() };
    let cfg_model = ScriptCompileConfig { target_video_model: "seedance_2_0".into(), ..cfg_base.clone() };
    let dummy_data = [&json!({}), &json!({}), &json!({}), &json!(null)];
    let k_base = cache::stage_keys(&cfg_base, "原文", "表演A", "前情A", "配乐A", "w", "d", "t", &dummy_data, &tmp, &tmp.join("drama"));
    let k_ratio = cache::stage_keys(&cfg_ratio, "原文", "表演A", "前情A", "配乐A", "w", "d", "t", &dummy_data, &tmp, &tmp.join("drama"));
    let k_model = cache::stage_keys(&cfg_model, "原文", "表演A", "前情A", "配乐A", "w", "d", "t", &dummy_data, &tmp, &tmp.join("drama"));
    let k_act = cache::stage_keys(&cfg_base, "原文", "表演B", "前情A", "配乐A", "w", "d", "t", &dummy_data, &tmp, &tmp.join("drama"));
    assert_eq!(k_base["screenplay_key"], k_ratio["screenplay_key"]);
    assert_ne!(k_base["direction_key"], k_ratio["direction_key"]);
    assert_eq!(k_base["direction_key"], k_model["direction_key"]);
    assert_ne!(k_base["render_prompt_key"], k_model["render_prompt_key"]);
    assert_ne!(k_base["screenplay_key"], k_act["screenplay_key"], "表演输入变化必须失效 screenplay_key");

    // 3. v1 与 v2 回滚隔离：关闭 screenplay_v2 后旧版 v1 仍可被正常识别复用，且不同版本不互相冒充签章
    let mut v1_ep = json!({
        "episode_num": 1, "director_version": VERSION, "compile_status": "completed",
        "screenplay": {"beats": []}, "episode_script": "甲：走。", "lighting_color_bible": {"one_line_style_anchor": "暗"},
        "video_15s_blocks": [{"row_id": "s1", "director_version": VERSION, "prompt": "ok"}]
    });
    cache::stamp(&mut v1_ep, "v1-key".into());
    assert!(cache::reuse(&[v1_ep.clone()], 1, "v1-key", true).unwrap().is_some());
    assert!(cache::reuse(&[v1_ep], 1, "v2-key", true).is_err(), "切到 v2 键后绝不拿旧 v1 签章冒充新稿");
    let _ = fs::remove_dir_all(&tmp);
}

#[cfg(test)]
#[path = "fix40_tests.rs"]
mod fix40_tests;
#[path = "fix40_r2_tests.rs"]
mod fix40_r2_tests;
#[path = "fix42_tests.rs"]
mod fix42_tests;
#[path = "fix42_r3_tests.rs"]
mod fix42_r3_tests;
#[path = "fix42_r4_tests.rs"]
mod fix42_r4_tests;

#[test]
#[ignore = "需通过 NW_R38_ROOT 指定本地只读第 38 轮样本目录"]
fn replay_r38_historical_samples_staged_offline() {
    let root = std::path::PathBuf::from(std::env::var("NW_R38_ROOT").expect("请设置 NW_R38_ROOT"));
    let cfg = ScriptCompileConfig { screenplay_first: true, ..Default::default() };
    let cases: &[(&str, &str, bool, &[(f64, u64)], usize, usize)] = &[
        ("举刀", "Flash", false, &[(14.0, 0)], 0, 35),
        ("举刀", "Qwen",  true,  &[(14.0, 0)], 0, 0),
        ("举刀", "Sol",   true,  &[(15.0, 0)], 0, 0),
        ("夹层", "Flash", false, &[(9.0, 100), (8.0, 900), (9.0, 0)], 0, 0),
        ("夹层", "Qwen",  true,  &[(6.0, 0), (8.0, 0), (5.0, 0), (9.0, 0)], 0, 0),
        ("夹层", "Sol",   true,  &[(13.0, 0), (12.0, 0)], 0, 0),
        ("签名", "Flash", true,  &[(10.0, 200), (11.0, 200)], 7, 0),
        ("签名", "Qwen",  true,  &[(11.0, 0), (10.0, 0)], 0, 0),
        ("签名", "Sol",   true,  &[(10.0, 0), (10.0, 0)], 0, 0),
    ];
    for &(scene, model, expect_raw_ok, expect_timings, expect_dup, expect_bare) in cases {
        let src = fs::read_to_string(root.join("原文").join(format!("{scene}.md"))).unwrap();
        let dir = root.join("一轮").join(scene).join(model);
        let mut raw_doc: serde_json::Value = serde_json::from_str(&fs::read_to_string(dir.join("编剧.txt")).unwrap()).unwrap();
        let raw_w = script(&mut raw_doc, &src, 18);
        assert_eq!(raw_w.is_ok(), expect_raw_ok, "R38 {scene}/{model} raw_writer 期望 {expect_raw_ok} 实际 {raw_w:?}");
        if !expect_raw_ok {
            assert!(raw_w.as_ref().unwrap_err().contains("歧义"), "真歧义必须保留人工选择");
        }
        // 导演回放严格使用历史真实喂给导演的剧本（不把 6 句原稿硬接 7 句历史导演稿）
        let patched_path = dir.join("补录").join("编剧.txt");
        let fallback_path = dir.join("编剧.txt");
        let src_doc_path = if patched_path.is_file() { &patched_path } else { &fallback_path };
        let mut dir_doc: serde_json::Value = serde_json::from_str(&fs::read_to_string(src_doc_path).unwrap()).unwrap();
        script(&mut dir_doc, &src, 18).unwrap_or_else(|e| panic!("R38 {scene}/{model} 导演前置剧本失败: {e}"));
        let mut plan: serde_json::Value = serde_json::from_str(&fs::read_to_string(dir.join("导演.txt")).unwrap()).unwrap();
        crate::drama::screenplay::director_input::prepare(&mut plan)
            .unwrap_or_else(|e| panic!("R38 {scene}/{model} director_input::prepare 失败: {e}"));
        let (ep, _) = projection::project(&dir_doc, plan, &cfg, 4, 15)
            .unwrap_or_else(|e| panic!("R38 {scene}/{model} 导演投影失败: {e}"));
        let got_timings: Vec<(f64, u64)> = ep["video_15s_blocks"].as_array().unwrap().iter()
            .map(|b| (b["target_duration_sec"].as_f64().unwrap(), b["final_hold_ms"].as_u64().unwrap_or(0)))
            .collect();
        assert_eq!(got_timings.as_slice(), expect_timings, "R38 {scene}/{model} 导演投影时长不符");
        let h3_path = root.join("二轮").join(scene).join(model).join("ep001_audit_pending_draft.json");
        assert!(h3_path.is_file(), "R38 {scene}/{model} 历史 H3 文件缺失: {}", h3_path.display());
        let ep_h3: serde_json::Value = serde_json::from_str(&fs::read_to_string(&h3_path).unwrap()).unwrap();
        let (mut dup_cnt, mut bare_cnt) = (0usize, 0usize);
        for blk in ep_h3["video_15s_blocks"].as_array().unwrap() {
            let p = blk["prompt"].as_str().unwrap_or("");
            dup_cnt += detect_bare_duplicate_dialogue(blk, p).len();
            bare_cnt += detect_bare_subject_tags(p).len();
        }
        assert_eq!(dup_cnt, expect_dup, "R38 {scene}/{model} 裸复写数量不符");
        assert_eq!(bare_cnt, expect_bare, "R38 {scene}/{model} 裸主体数量不符");
        println!("R38|{scene}|{model}|raw_ok={expect_raw_ok}|timings={got_timings:?}|h3_bare_dup={dup_cnt}|h3_bare_subj={bare_cnt}");
    }
}
