//! 第 40 轮 Codex 复验阻塞与 B 项缺陷的离线回归测试（先复现失败，再修生产路径）。

use flate2::read::GzDecoder;
use serde_json::{json, Value};
use std::fs;
use std::io::Read;
use std::path::PathBuf;
use tar::Archive;

use crate::drama::screenplay::h3_assembler::{
    detect_bare_duplicate_dialogue, VERSION_V2,
};
use crate::drama::screenplay::{native, projection, script};
use crate::drama::shotlist_compiler::ScriptCompileConfig;
use crate::files::archive_nodes::AiCanvasExportOptions;
use crate::files::project_archive::export_ai_canvas_bundle;
use crate::novel::skills_routing::{build_role_skills_prompt_block, SkillRole};
use crate::novel::skills_store::{import_skill_markdown, set_project_enabled_skills};

fn tmp_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("nw_fix40_{tag}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn fix40_a1_v2_instructions_never_mix_v1_prose_rules() {
    let ep_v2 = json!({"director_version": VERSION_V2});
    let instr = native::instructions(&ep_v2, false);
    assert!(
        !instr.contains("detailed_description:") && !instr.contains("[Shot N]") && !instr.contains("[[V1]]"),
        "v2 Pass-2B 不得附带旧版 v1 正文指令: {instr}"
    );
}

#[test]
fn fix40_a2_split_requires_provable_boundary_state_and_remaps_downstream_relay() {
    let mut doc = json!({"beats":[
        {"scene":"修理厂","source":"他按住她的手腕。","action":"甲按住乙的手腕","audience":"制腕开始","evidence_from":"action"},
        {"scene":"修理厂","source":"油污贴近脸颊。","action":"刀尖停在油污旁","audience":"危急","evidence_from":"action"},
        {"scene":"修理厂","source":"住手！","action":"丙大喝一声","audience":"喝止","evidence_from":"action",
         "lines":[{"speaker":"丙","receiver":"甲","voice_source_type":"named_character","line":"住手！"}]},
        {"scene":"修理厂","source":"他松开了手。","action":"甲松开手腕后退","audience":"解除危急","evidence_from":"action"},
        {"scene":"修理厂","source":"门被推开。","action":"丁推门走进","audience":"新人物到场","evidence_from":"action"}
    ]});
    script(&mut doc, "他按住她的手腕。油污贴近脸颊。住手！他松开了手。门被推开。", 18).unwrap();

    // 1. 缺可证分界状态 boundary_state 的裸拆分边界必须拒拆，严禁复制整场初态与终态
    let bare_split_plan = json!({
        "lighting_color_bible": {"one_line_style_anchor": "冷白工业灯"},
        "tasks": [
            {
                "scene_type": "action", "shot_size": "近景", "beat_goal": "制腕与喝止解除",
                "continuity_mode": "independent", "opening_frame_mode": "in_medias_res",
                "entry_state": {"characters": ["脸尚未贴进油污", "甲正伸手制腕"]},
                "exit_state": {"characters": ["丙已喝止", "制腕已解除"]},
                "allowed_split_after_shot": [{"after_shot": 2, "next_continuity_mode": "continue_tail"}],
                "camera_shots": [
                    {"frame": "甲按住乙手腕", "purpose": "控制", "visible": ["甲", "乙"], "beat_ids": [1], "shows": [1], "duration_ms": 3300},
                    {"frame": "油污贴近乙脸颊", "purpose": "危急", "visible": ["乙"], "beat_ids": [2], "shows": [2], "duration_ms": 2700},
                    {"frame": "丙门口大喝", "purpose": "喝止", "visible": ["丙"], "beat_ids": [3], "shows": [3], "duration_ms": 5000, "voices": [{"line_id": 1, "mode": "sync"}]},
                    {"frame": "甲松手后退", "purpose": "解除", "visible": ["甲", "乙"], "beat_ids": [4], "shows": [4], "duration_ms": 4800}
                ]
            },
            {
                "scene_type": "transition", "shot_size": "中景", "beat_goal": "丁推门入场",
                "continuity_mode": "continue_tail", "opening_frame_mode": "relay_tail", "relay_from_block_index": 1,
                "entry_state": {"characters": ["制腕已解除"]}, "exit_state": {"characters": ["丁进门"]},
                "camera_shots": [
                    {"frame": "丁推门走进修理厂", "purpose": "接续", "visible": ["丁"], "beat_ids": [5], "shows": [5], "duration_ms": 4000}
                ]
            }
        ]
    });
    let err = projection::project(&doc, bare_split_plan.clone(), &ScriptCompileConfig::default(), 4, 15).unwrap_err();
    assert!(err.contains("boundary_state"), "缺分界状态应明确退回导演: {err}");

    // 2. 提供可证 boundary_state 后：左段终态 == 右段初态 != 整场终态，且后续第 3 段父任务号重映射为 2
    let mut good_split_plan = bare_split_plan;
    good_split_plan["tasks"][0]["allowed_split_after_shot"] = json!([{
        "after_shot": 2,
        "next_continuity_mode": "continue_tail",
        "boundary_state": {"characters": ["甲仍按住乙手腕", "乙脸贴近油污", "尚未喝止"]}
    }]);
    let (ep, _) = projection::project(&doc, good_split_plan, &ScriptCompileConfig::default(), 4, 15).unwrap();
    let blks = ep["video_15s_blocks"].as_array().unwrap();
    assert_eq!(blks.len(), 3);
    assert_ne!(blks[0]["entry_state"], blks[1]["entry_state"]);
    assert_ne!(blks[0]["exit_state"], blks[1]["exit_state"]);
    assert_eq!(blks[0]["exit_state"], blks[1]["entry_state"]);
    assert_eq!(blks[1]["relay_from_block_index"], 1);
    assert_eq!(blks[2]["relay_from_block_index"], 2, "原任务2接力原任务1，拆分后应重映射到新任务2");
}

#[test]
fn fix40_a3_export_rejects_unknown_or_mixed_version_and_forbids_unadapted_generator_node() {
    let root = tmp_dir("export_gate");
    let proj = root.join("projects/demo");
    fs::create_dir_all(proj.join("chapters")).unwrap();
    fs::create_dir_all(proj.join("drama")).unwrap();
    fs::write(proj.join("chapters/ch_001.md"), "# 第1章\n甲站在雨巷。").unwrap();
    fs::write(proj.join("story_bible.json"), json!({"series_title": "导出门禁测试"}).to_string()).unwrap();
    fs::write(proj.join("drama/styled_assets.json"), json!({"character_sheets":[],"scene_sheets":[],"prop_sheets":[]}).to_string()).unwrap();

    let make_pack = |ep_ver: &str, blk_ver: &str| json!({
        "schema_version": "nw-drama-pack/2.0",
        "episodes": [{
            "episode_num": 1, "episode_id": "ep-001", "title": "第1集",
            "compile_status": "completed", "director_version": ep_ver, "target_video_model": "minimax_h3",
            "episode_script": "甲：走。",
            "video_15s_blocks": [{
                "block_index": 1, "row_id": "shot-ep01-01", "director_version": blk_ver,
                "prompt_dialect": "minimax_h3", "generation_duration_sec": 6, "target_duration_sec": 6.0,
                "prompt": "subject_definitions: No external visual references.\nsummary: Walk.\nretention_analysis: keep.\ndetailed_description:\n[Shot 1] Rain.\noverall_soundscape: rain.\nnon_diegetic_music: N/A",
                "prompt_variants": {"minimax_h3": "subject_definitions: No external visual references.\nsummary: Walk.\nretention_analysis: keep.\ndetailed_description:\n[Shot 1] Rain.\noverall_soundscape: rain.\nnon_diegetic_music: N/A"}
            }]
        }]
    });

    // 1. 整集未知版本 screenplay/99 -> 拒绝导出
    fs::write(proj.join("drama/drama_pack.json"), make_pack("screenplay/99", VERSION_V2).to_string()).unwrap();
    assert!(export_ai_canvas_bundle(&root, "demo", None).is_err(), "整集未知版本不得导出可执行包");

    // 2. 单任务未知版本 screenplay/99 -> 拒绝导出
    fs::write(proj.join("drama/drama_pack.json"), make_pack(VERSION_V2, "screenplay/99").to_string()).unwrap();
    assert!(export_ai_canvas_bundle(&root, "demo", None).is_err(), "单任务未知版本不得导出可执行包");

    // 3. 集与任务版本不一致 (v2 vs v1) -> 拒绝导出
    fs::write(proj.join("drama/drama_pack.json"), make_pack(VERSION_V2, "screenplay/1").to_string()).unwrap();
    assert!(export_ai_canvas_bundle(&root, "demo", None).is_err(), "集与任务版本不一致不得导出");

    // 4. 合法 v2 但目标方言缺失 -> 仅导出非生成文本编辑节点，包内不得有 ai-video 生成节点
    fs::write(proj.join("drama/drama_pack.json"), make_pack(VERSION_V2, VERSION_V2).to_string()).unwrap();
    let opts = AiCanvasExportOptions { target_video_prompt_dialect: "seedance_2_0".into(), ..Default::default() };
    let receipt = export_ai_canvas_bundle(&root, "demo", Some(opts)).unwrap();
    let gz = fs::File::open(&receipt.aicanvas_path).unwrap();
    let mut ar = Archive::new(GzDecoder::new(gz));
    let mut ai_video_count = 0usize;
    let mut draft_text_nodes = 0usize;
    for entry in ar.entries().unwrap() {
        let mut e = entry.unwrap();
        let path = e.path().unwrap().to_string_lossy().to_string();
        if path.ends_with(".json") {
            let mut s = String::new();
            let _ = e.read_to_string(&mut s);
            if let Ok(v) = serde_json::from_str::<Value>(&s) {
                for ent in v.pointer("/revisions/0/snapshot/entities").and_then(Value::as_array).into_iter().flatten() {
                    if ent["kind"] == "node" && ent.pointer("/data/type") == Some(&json!("ai-video")) {
                        ai_video_count += 1;
                    }
                    if ent["kind"] == "node" && ent.pointer("/data/type") == Some(&json!("source-text"))
                        && ent.pointer("/data/data/label").and_then(Value::as_str).is_some_and(|l| l.contains("待适配"))
                    {
                        draft_text_nodes += 1;
                    }
                }
            }
        }
    }
    assert_eq!(ai_video_count, 0, "缺目标方言的锁稿绝不可导出 ai-video 生成节点");
    assert_eq!(draft_text_nodes, 1, "缺目标方言应导出非生成 source-text 编辑稿节点");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn fix40_b2_soundscape_leak_short_cjk_reads_false_negative_and_english_word_boundary() {
    let blk = json!({
        "dialogue_lines": [
            {"line": "快走！"},
            {"line": "快离开这里！"},
            {"line": "Still"}
        ],
        "camera_shots": []
    });
    // 1. overall_soundscape 漏检
    let sound_leak = "subject_definitions: none.\nsummary: s.\nretention_analysis: r.\ndetailed_description:\n[Shot 1] <d>[Chinese] 快离开这里！</d>\noverall_soundscape: Echo of 快离开这里！ in hall.\nnon_diegetic_music: N/A";
    assert!(!detect_bare_duplicate_dialogue(&blk, sound_leak).is_empty(), "overall_soundscape 裸复写必须检出");

    // 2. 短句 “快走！” 紧跟复写
    let short_dup = "detailed_description:\n[Shot 1] <d>[Chinese] 快走！</d> He yells 快走！\noverall_soundscape: footsteps.";
    assert!(!detect_bare_duplicate_dialogue(&blk, short_dup).is_empty(), "短句 快走！ 裸复写必须检出");

    // 3. "She reads his face." 后裸复写不得被误豁免为道具文字
    let reads_face = "detailed_description:\n[Shot 1] She reads his face. 快离开这里！ <d>[Chinese] 快离开这里！</d>\noverall_soundscape: wind.";
    assert!(!detect_bare_duplicate_dialogue(&blk, reads_face).is_empty(), "She reads his face 不应豁免后续裸复写");

    // 4. 英文单词 Still 与 Stillness 不得误报
    let stillness = "detailed_description:\n[Shot 1] Stillness envelops him. <d>[English] Still</d>\noverall_soundscape: Still air.";
    assert!(detect_bare_duplicate_dialogue(&blk, stillness).is_empty(), "Stillness / Still air 不得误报 Still");
}

#[test]
fn fix40_b4_custom_storyboard_skill_excluded_from_writer_and_budget_audit_accurate() {
    let root = tmp_dir("skills_b4");
    let proj = root.join("projects/demo");
    fs::create_dir_all(&proj).unwrap();
    let imp = import_skill_markdown(
        &root,
        "custom-camera-only.md",
        "---\nname: 自定义纯分镜机位规范\nscopes: [storyboard]\n---\n只给导演用的机位推轨规范。",
        Some("demo"),
    ).unwrap();
    set_project_enabled_skills(&root, "demo", &[imp.summary.id.clone()]).unwrap();
    let (_, w_man) = build_role_skills_prompt_block(&root, &proj, SkillRole::Writer, &[]);
    let (_, d_man) = build_role_skills_prompt_block(&root, &proj, SkillRole::Director, &[]);
    assert!(!w_man.injected_ids.contains(&imp.summary.id), "仅 storyboard 作用域的自定义技能不得注入编剧");
    assert!(d_man.injected_ids.contains(&imp.summary.id), "仅 storyboard 作用域的自定义技能应注入导演");

    // B4 同场中段节选上下文恢复与缺地点显式标记未知
    let full_ch = "# 第1章\n旧海港仓库内潮湿阴冷，甲把箱子放在铁桌旁。\n\n***\n\n他低声说：“别开灯。”\n她摇了摇头。";
    let mid_excerpt = "他低声说：“别开灯。”\n她摇了摇头。";
    let ctx_after_cut = crate::drama::screenplay::source_scope::extract_same_scene_preceding_context(full_ch, mid_excerpt);
    assert!(ctx_after_cut.preceding_same_scene.is_empty(), "切场分隔符 *** 之前不应混入同场");
    assert!(ctx_after_cut.location_unknown, "切场后未交代地点必须标未知，不得靠资产猜");

    let full_same = "旧海港仓库内潮湿阴冷，甲把箱子放在铁桌旁。\n他低声说：“别开灯。”\n她摇了摇头。";
    let ctx_same = crate::drama::screenplay::source_scope::extract_same_scene_preceding_context(full_same, mid_excerpt);
    assert!(ctx_same.preceding_same_scene.contains("旧海港仓库"), "同场中段应找回只读同场上文");
    assert!(!ctx_same.location_unknown);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn fix40_a1_b1_b3_strict_v2_batch_multi_evidence_and_stage_reuse() {
    use crate::drama::screenplay::{cache, v2_guard};

    // A1: v2 严格拒绝纯 prompt、混合 prompt+shots、禁入对象与锁稿外引用
    let mut pure_v1 = json!({"blocks":[{"block_index":1,"prompt":"detailed_description: [Shot 1] hi"}]});
    assert!(v2_guard::validate_v2_batch_response(&mut pure_v1).is_err());
    let mut mixed = json!({"blocks":[{"block_index":1,"prompt":"old","shots":[{"shot":1,"segments":["hi"]}]}]});
    assert!(v2_guard::validate_v2_batch_response(&mut mixed).is_err());

    let locked_blk = json!({
        "block_index": 1, "director_version": VERSION_V2, "no_sub_no_bgm_lock": true,
        "forbid_entities": ["char-009"], "entry_scene_ids": ["scene-001"],
        "referenced_assets": ["@drama{char-001:甲}", "@drama{scene-001:雨巷}"],
        "dialogue_lines": [],
        "camera_shots": [{"shot_id":1,"start_ms":0,"duration_ms":6000,"voices":[]}]
    });
    let bad_unconfirmed = json!({"blocks":[{"block_index":1,"referenced_assets":["@drama{char-999:幽灵}"],"shots":[{"shot":1,"segments":[{"ref":"char-999"}]}]}]});
    assert!(v2_guard::assemble_v2_batch(&[locked_blk.clone()], &[0], &bad_unconfirmed, &["@drama{char-001:甲}".into(), "@drama{scene-001:雨巷}".into()], &[]).is_err());
    let bad_forbid = json!({"blocks":[{"block_index":1,"referenced_assets":["@drama{char-009:禁入}"],"shots":[{"shot":1,"segments":[{"ref":"char-001"}]}]}]});
    assert!(v2_guard::assemble_v2_batch(&[locked_blk.clone()], &[0], &bad_forbid, &["@drama{char-001:甲}".into(), "@drama{char-009:禁入}".into()], &[]).is_err());
    let good_v2 = json!({"blocks":[{"block_index":1,"referenced_assets":["@drama{char-001:甲}"],"summary":"Walk.","overall_soundscape":"Rain.","shots":[{"shot":1,"segments":[{"ref":"char-001"}," walks down ",{"ref":"scene-001"},"."]}]}]});
    let ok_batch = v2_guard::assemble_v2_batch(&[locked_blk], &[0], &good_v2, &["@drama{char-001:甲}".into(), "@drama{scene-001:雨巷}".into()], &[]).unwrap();
    assert_eq!(ok_batch.len(), 1);
    assert!(ok_batch[0].2.contains("<Subject 1> walks down <Subject 2>."));

    // B1: 多项 evidence_source（action + 两句台词）要求每条台词证据均在 shows 镜中落实
    let mut mdoc = json!({"beats":[{
        "scene":"船舱","source":"他按住表盘。","action":"甲按住表盘","audience":"停表",
        "evidence_source":[{"kind":"action"},{"kind":"line","line_index":1},{"kind":"line","line_index":2}],
        "lines":[
            {"speaker":"甲","receiver":"乙","voice_source_type":"named_character","line":"停下！"},
            {"speaker":"乙","receiver":"甲","voice_source_type":"named_character","line":"来不及了。"}
        ]
    }]});
    script(&mut mdoc, "他按住表盘。", 18).unwrap();
    let bad_multi_plan = json!({"lighting_color_bible":{"one_line_style_anchor":"暗蓝"},"tasks":[{
        "scene_type":"action","shot_size":"近景","beat_goal":"停表","continuity_mode":"independent","opening_frame_mode":"in_medias_res",
        "entry_state":{"characters":["表在走"]},"exit_state":{"characters":["表停"]},
        "camera_shots":[
            {"frame":"甲按住表盘","purpose":"动作与第一句","visible":["甲"],"beat_ids":[1],"shows":[1],"duration_ms":3000,"voices":[{"line_id":1,"mode":"sync"}]},
            {"frame":"乙回头","purpose":"第二句未标shows","visible":["乙"],"beat_ids":[1],"duration_ms":3000,"voices":[{"line_id":2,"mode":"sync"}]}
        ]
    }]});
    assert!(projection::project(&mdoc, bad_multi_plan, &ScriptCompileConfig::default(), 4, 15).is_err(), "漏掉 evidence_sources 中第二条台词证据必须拦住");

    // B3: 阶段复用 resolve_stage_reuse 实测：只改转写 -> DirectionLocked；改画幅 -> ScreenplayLocked；显式全量重编 -> None
    let tmp = tmp_dir("stage_reuse");
    let cfg = ScriptCompileConfig { screenplay_first: true, screenplay_v2: true, ..Default::default() };
    let d = [&json!({}), &json!({}), &json!({}), &json!(null)];
    let k0 = cache::stage_keys(&cfg, "原文", "演", "前", "乐", "w", "d", "t1", &d, &tmp, &tmp);
    let mut prev = json!({
        "compile_status": "completed", "quality_gate_status": "passed",
        "director_version": VERSION_V2, "stage_cache_keys": k0,
        "director_review_required": false, "director_review_tasks": [],
        "episode_script": "甲：走。",
        "screenplay": {"beats": [{"beat_id": 1, "scene": "巷", "source": "走。", "action": "甲走", "audience": "启程", "evidence_from": "action", "lines": [{"line_id": 1, "speaker": "甲", "receiver": "乙", "voice_source_type": "named_character", "line": "走。"}]}]},
        "lighting_color_bible": {"one_line_style_anchor": "暗"},
        "video_15s_blocks": [{"block_index": 1, "director_version": VERSION_V2, "dialogue_lines": [{"line_id": 1, "speaker": "甲", "line": "走。"}], "camera_shots": [{"shot_id": 1, "voices": [{"line_id": 1, "text": "走。"}]}], "prompt": "old"}]
    });
    prev["director_review_key"] = cache::review_keys(&prev);
    let k_trans = cache::stage_keys(&cfg, "原文", "演", "前", "乐", "w", "d", "t2", &d, &tmp, &tmp);
    assert!(matches!(crate::drama::screenplay::stage_reuse::resolve_stage_reuse(Some(&prev), &k_trans, &cfg).unwrap(), crate::drama::screenplay::stage_reuse::StageReuse::DirectionLocked(_, _)));
    let cfg_ratio = ScriptCompileConfig { aspect_ratio: "16:9".into(), ..cfg.clone() };
    let k_ratio = cache::stage_keys(&cfg_ratio, "原文", "演", "前", "乐", "w", "d", "t1", &d, &tmp, &tmp);
    assert!(matches!(crate::drama::screenplay::stage_reuse::resolve_stage_reuse(Some(&prev), &k_ratio, &cfg_ratio).unwrap(), crate::drama::screenplay::stage_reuse::StageReuse::ScreenplayLocked { .. }));
    let cfg_force = ScriptCompileConfig { force_full_recompile: true, ..cfg };
    assert!(matches!(crate::drama::screenplay::stage_reuse::resolve_stage_reuse(Some(&prev), &k_trans, &cfg_force).unwrap(), crate::drama::screenplay::stage_reuse::StageReuse::None));
    let _ = fs::remove_dir_all(&tmp);
}
