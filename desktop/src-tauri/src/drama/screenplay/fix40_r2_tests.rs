//! 第 40 轮二次复修回归测试：覆盖 B3 阶段复用门禁、A1 引用与片段防绕过、A2 拆分初态守卫、B4 同场全文加载。

use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;

use crate::drama::screenplay::{
    cache, h3_assembler::VERSION_V2, projection, revisions, script, source_scope, stage_reuse,
    v2_guard,
};
use crate::drama::shotlist_compiler::ScriptCompileConfig;

fn tmp_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("nw_fix40_r2_{tag}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

fn make_verified_prev_ep(tmp: &PathBuf, cfg: &ScriptCompileConfig) -> (Value, Value) {
    let d = [&json!({}), &json!({}), &json!({}), &json!(null)];
    let k0 = cache::stage_keys(cfg, "甲站在雨巷。快走！", "演", "前", "乐", "w1", "d1", "t1", &d, tmp, tmp);
    let mut doc = json!({"beats": [{
        "scene": "雨巷", "source": "甲站在雨巷。快走！", "action": "甲抬头催促",
        "audience": "离场危机", "evidence_from": 1,
        "lines": [{"speaker": "甲", "receiver": "乙", "voice_source_type": "named_character", "line": "快走！"}]
    }]});
    script(&mut doc, "甲站在雨巷。快走！", 18).unwrap();
    let mut ep = json!({
        "compile_status": "completed",
        "quality_gate_status": "passed",
        "director_version": VERSION_V2,
        "director_review_required": false,
        "director_review_tasks": [],
        "stage_cache_keys": k0,
        "episode_script": "甲：快走！",
        "screenplay": doc,
        "lighting_color_bible": {"one_line_style_anchor": "湿冷雨夜"},
        "video_15s_blocks": [{
            "block_index": 1, "row_id": "shot-ep01-01", "director_version": VERSION_V2,
            "dialogue_lines": [{"line_id": 1, "speaker": "甲", "line": "快走！"}],
            "camera_shots": [{"shot_id": 1, "voices": [{"line_id": 1, "text": "快走！"}]}],
            "prompt": "old"
        }]
    });
    ep["director_review_key"] = cache::review_keys(&ep);
    (ep, k0)
}

#[test]
fn r2_b3_stage_reuse_handles_director_skill_and_blocks_tampered_drafts() {
    let tmp = tmp_dir("b3_gate");
    let cfg = ScriptCompileConfig { screenplay_first: true, screenplay_v2: true, ..Default::default() };
    let (prev, _) = make_verified_prev_ep(&tmp, &cfg);
    let d = [&json!({}), &json!({}), &json!({}), &json!(null)];

    // 1. 仅改导演技能 -> ScreenplayLocked，且 verify_locked_screenplay 允许已解析的 evidence_line_id，不炸
    let k_dir = cache::stage_keys(&cfg, "甲站在雨巷。快走！", "演", "前", "乐", "w1", "d2", "t1", &d, &tmp, &tmp);
    let reused = stage_reuse::resolve_stage_reuse(Some(&prev), &k_dir, &cfg).unwrap();
    match reused {
        stage_reuse::StageReuse::ScreenplayLocked { mut doc, .. } => {
            assert!(doc["beats"][0].get("evidence_line_id").is_some(), "已落盘锁稿应含程序解析的 evidence_line_id");
            stage_reuse::verify_locked_screenplay(&mut doc, "甲站在雨巷。快走！").unwrap();
        }
        other => panic!("期望 ScreenplayLocked，实际: {:?}", std::mem::discriminant(&other)),
    }

    // 2. 改转写技能但原稿被删去 director_review_key -> 拒绝复用
    let k_tr = cache::stage_keys(&cfg, "甲站在雨巷。快走！", "演", "前", "乐", "w1", "d1", "t2", &d, &tmp, &tmp);
    let mut missing_key = prev.clone();
    missing_key.as_object_mut().unwrap().remove("director_review_key");
    assert!(stage_reuse::resolve_stage_reuse(Some(&missing_key), &k_tr, &cfg).is_err());

    // 3. 存在待复核任务 director_review_tasks -> 拒绝复用
    let mut pending = prev.clone();
    pending["director_review_tasks"] = json!(["shot-ep01-01"]);
    pending["quality_gate_status"] = json!("needs_review");
    assert!(stage_reuse::resolve_stage_reuse(Some(&pending), &k_tr, &cfg).is_err());

    // 4. 篡改 screenplay 对白使之与 blocks 不一致（即使重算了 review_key 仍被对白一致性拦住）
    let mut stale = prev.clone();
    stale["screenplay"]["beats"][0]["lines"][0]["line"] = json!("别动！");
    stale["director_review_key"] = cache::review_keys(&stale);
    assert!(stage_reuse::resolve_stage_reuse(Some(&stale), &k_tr, &cfg).is_err());

    // 5. 未知版本 screenplay/99 -> 拒绝复用
    let mut bad_ver = prev.clone();
    bad_ver["video_15s_blocks"][0]["director_version"] = json!("screenplay/99");
    assert!(stage_reuse::resolve_stage_reuse(Some(&bad_ver), &k_tr, &cfg).is_err());

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn r2_a1_blocks_smuggled_refs_in_segments_summary_critic_and_malformed_segments() {
    let locked_blk = json!({
        "block_index": 1, "director_version": VERSION_V2, "no_sub_no_bgm_lock": true,
        "forbid_entities": ["char-009"], "entry_scene_ids": ["scene-001"],
        "referenced_assets": ["@drama{char-001:甲}", "@drama{scene-001:雨巷}"],
        "dialogue_lines": [{"line_id": 1, "speaker": "甲", "line": "快走！"}],
        "camera_shots": [{"shot_id": 1, "start_ms": 0, "duration_ms": 6000, "voices": [{"line_id": 1, "text": "快走！"}]}],
        "prompt": "subject_definitions: <Subject 1> is @drama{char-001:甲}. <Subject 2> is @drama{scene-001:雨巷}.\nsummary: Rainy alley.\nretention_analysis: keep.\ndetailed_description:\n[Shot 1] <Subject 1> walks in <Subject 2> and says <d>[Chinese] 快走！</d>\noverall_soundscape: rain.\nnon_diegetic_music: N/A"
    });
    // 1. segments 字符串偷带 @drama{char-999} 或 <Subject 99>
    let mut seg_smuggle = json!({"blocks":[{"block_index":1,"summary":"Ok.","overall_soundscape":"Rain.","shots":[{"shot":1,"segments":["@drama{char-999:偷渡} walks",{"voice":"V1"}]}]}]});
    assert!(v2_guard::validate_v2_batch_response(&mut seg_smuggle).is_err());
    let mut subj_smuggle = json!({"blocks":[{"block_index":1,"summary":"Ok.","overall_soundscape":"Rain.","shots":[{"shot":1,"segments":["<Subject 99> enters",{"voice":"V1"}]}]}]});
    assert!(v2_guard::validate_v2_batch_response(&mut subj_smuggle).is_err());

    // 2. summary / overall_soundscape / retention_notes 偷带 @drama{char-999}
    let mut sum_smuggle = json!({"blocks":[{"block_index":1,"summary":"With @drama{char-999:偷渡}.","overall_soundscape":"Rain.","shots":[{"shot":1,"segments":[{"ref":"char-001"}," walks",{"voice":"V1"}]}]}]});
    assert!(v2_guard::validate_v2_batch_response(&mut sum_smuggle).is_err());

    // 3. 双键对象 {"ref": ..., "voice": ...} 必须拒收
    let mut dual = json!({"blocks":[{"block_index":1,"summary":"Ok.","overall_soundscape":"Rain.","shots":[{"shot":1,"segments":[{"ref":"char-001","voice":"V1"}]}]}]});
    assert!(v2_guard::validate_v2_batch_response(&mut dual).is_err());

    // 4. 仅含语音占位符、无任何视觉文本/主体引用的镜头必须拒收
    let mut voice_only = json!({"blocks":[{"block_index":1,"summary":"Ok.","overall_soundscape":"Rain.","shots":[{"shot":1,"segments":[{"voice":"V1"}]}]}]});
    assert!(v2_guard::validate_v2_batch_response(&mut voice_only).is_err());

    // 5. 终审 critic 改写正文带入未授权 @drama{char-999} 或未定义 <Subject 9> 必须被 revisions::apply 拒收并保留原稿
    let styled = json!({
        "character_sheets": [{"id": "char-001", "name": "甲"}],
        "scene_sheets": [{"id": "scene-001", "name": "雨巷"}],
        "prop_sheets": []
    });
    let cast = json!({"roles": []});
    let mut ep = json!({"director_version": VERSION_V2, "video_15s_blocks": [locked_blk.clone()]});
    let bad_rows = vec![json!({
        "block_index": 1, "needs_rewrite": true,
        "prompt": "subject_definitions: <Subject 1> is @drama{char-001:甲}. <Subject 2> is @drama{scene-001:雨巷}.\nsummary: Rainy alley.\nretention_analysis: keep.\ndetailed_description:\n[Shot 1] <Subject 1> meets @drama{char-999:偷渡} in <Subject 2> and says <d>[Chinese] 快走！</d>\noverall_soundscape: rain.\nnon_diegetic_music: N/A"
    })];
    let spec = crate::drama::video_prompt_adapter::resolve_video_model_spec("minimax_h3");
    let applied = revisions::apply(&mut ep, &json!({}), &bad_rows, &styled, &cast, &[], spec).unwrap();
    assert_eq!(applied, 0, "终审偷带未授权 @drama 不得被采纳");
    assert!(
        !ep["screenplay_review"]["revisions"]["issues"].as_array().unwrap().is_empty(),
        "终审偷带未授权 @drama 必须记为未采用问题"
    );
    let final_prompt = ep["video_15s_blocks"][0]["prompt"].as_str().unwrap();
    assert!(!final_prompt.contains("char-999"), "被拒终审改写不得污染原 prompt");

    // 6. 终审通过 shot_edits 或 referenced_assets 偷带未授权资产或未定义 <Subject 9> 也必须拒收
    let bad_shot_edit = vec![json!({
        "block_index": 1, "needs_rewrite": true,
        "shot_edits": [{"shot": 1, "text": "<Subject 1> meets <Subject 9> in <Subject 2> and says <d>[Chinese] 快走！</d>"}]
    })];
    let applied_se = revisions::apply(&mut ep, &json!({}), &bad_shot_edit, &styled, &cast, &[], spec).unwrap();
    assert_eq!(applied_se, 0, "shot_edits 引入未定义 <Subject 9> 不得采纳");
    let bad_ref_list = vec![json!({
        "block_index": 1, "needs_rewrite": true,
        "referenced_assets": ["@drama{char-001:甲}", "@drama{scene-001:雨巷}", "@drama{char-999:偷渡}"]
    })];
    let applied_rl = revisions::apply(&mut ep, &json!({}), &bad_ref_list, &styled, &cast, &[], spec).unwrap();
    assert_eq!(applied_rl, 0, "终审 referenced_assets 引入未登记资产不得采纳");
}

#[test]
fn r2_a2_split_rejects_stale_entry_copy_unless_attested_static_hold() {
    let mut doc = json!({"beats":[
        {"scene":"修理厂","source":"他按住她的手腕。","action":"甲按住乙手腕","audience":"制腕","evidence_from":"action"},
        {"scene":"修理厂","source":"她挣脱后退。","action":"乙挣脱并后退","audience":"脱身","evidence_from":"action"}
    ]});
    script(&mut doc, "他按住她的手腕。她挣脱后退。", 18).unwrap();

    // 1. 无静态证明时直接照抄 orig_entry 作为 boundary_state（与 orig_exit 不同）必须拒拆
    let stale_entry_plan = json!({
        "lighting_color_bible": {"one_line_style_anchor": "冷白灯"},
        "tasks": [{
            "scene_type": "action", "shot_size": "近景", "beat_goal": "制腕与脱身",
            "continuity_mode": "independent", "opening_frame_mode": "in_medias_res",
            "entry_state": {"characters": ["甲尚未碰到乙"]},
            "exit_state": {"characters": ["乙已挣脱后退"]},
            "allowed_split_after_shot": [{
                "after_shot": 1,
                "next_continuity_mode": "continue_tail",
                "boundary_state": {"characters": ["甲尚未碰到乙"]}
            }],
            "camera_shots": [
                {"frame": "甲扑上去按住乙手腕", "purpose": "制腕", "visible": ["甲","乙"], "beat_ids": [1], "shows": [1], "duration_ms": 9000},
                {"frame": "乙用力挣脱后退", "purpose": "脱身", "visible": ["甲","乙"], "beat_ids": [2], "shows": [2], "duration_ms": 8000}
            ]
        }]
    });
    let err = projection::project(&doc, stale_entry_plan.clone(), &ScriptCompileConfig::default(), 4, 15).unwrap_err();
    assert!(err.contains("照抄整场 entry_state"), "未证明静止时照抄原初态必须被拦: {err}");

    // 2. 显式声明 boundary_unchanged=true + 左半无已完成物理事件 -> 允许合法静止/回位拆分
    let mut static_ok = stale_entry_plan;
    static_ok["tasks"][0]["allowed_split_after_shot"][0]["boundary_unchanged"] = json!(true);
    let (ep, _) = projection::project(&doc, static_ok, &ScriptCompileConfig::default(), 4, 15).unwrap();
    assert_eq!(ep["video_15s_blocks"].as_array().unwrap().len(), 2);
}

#[test]
fn r2_b4_load_chapter_with_source_recovers_same_scene_and_handles_ambiguity() {
    let tmp = tmp_dir("b4_source");
    fs::create_dir_all(tmp.join("chapters")).unwrap();
    let excerpt = "他低声说：“别开灯。”\n她摇了摇头。";
    let full = format!("旧海港仓库铁门紧锁，雨声敲打铁皮顶。\n{excerpt}\n门外传来警笛与脚步声。");
    fs::write(tmp.join("chapters/ch_001.full.md"), &full).unwrap();

    // 1. 唯一命中伴随全文：找回同场上文，绝不泄漏节选后文
    let ctx = source_scope::load_chapter_with_source(&tmp, 1, excerpt);
    assert_eq!(ctx.scope_status, "same_scene_preceding_recovered");
    assert!(ctx.preceding_same_scene.contains("旧海港仓库"));
    assert!(!ctx.preceding_same_scene.contains("警笛"), "绝不能泄漏节选后的剧情");
    assert!(!ctx.location_unknown);

    // 2. 节选在全文重复出现多次：拒绝猜测位置
    let dup_full = format!("旧海港仓库。\n{excerpt}\n***\n山顶木屋。\n{excerpt}");
    fs::write(tmp.join("chapters/ch_002.full.md"), &dup_full).unwrap();
    let amb = source_scope::load_chapter_with_source(&tmp, 2, excerpt);
    assert!(amb.scope_status.starts_with("ambiguous_excerpt_in_source"));
    assert!(amb.preceding_same_scene.is_empty());
    assert!(amb.location_unknown);

    // 3. 无伴随全文时标记 full_or_excerpt_only_no_separate_source，且缺地点时显式标未知
    let only = source_scope::load_chapter_with_source(&tmp, 3, excerpt);
    assert_eq!(only.scope_status, "full_or_excerpt_only_no_separate_source");
    assert!(only.location_unknown);

    // 4. “站起来”与“桌面”不应误判为已明确地点
    let stand = source_scope::extract_same_scene_preceding_context("乙站起来。甲把铁钥匙推过桌面。", "乙站起来。甲把铁钥匙推过桌面。");
    assert!(stand.location_unknown, "“站起来”不应单凭“站”判定地点已明确");

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn r3_subject_binding_blocks_swap_fake_alias_variant_split_tag_and_both_manual_edits() {
    use crate::drama::screenplay::{h3_assembler, subject_binding};
    let styled = json!({
        "character_sheets": [
            {"asset_id": "char-001", "name": "甲", "aliases": ["老甲"]},
            {"asset_id": "char-002", "name": "乙"}
        ],
        "scene_sheets": [{"asset_id": "scene-001", "name": "旧屋"}],
        "prop_sheets": []
    });
    let cast = json!({"characters": [{"character_id": "char-001", "name": "甲"}, {"character_id": "char-002", "name": "乙"}]});
    let orig_prompt = "subject_definitions: <Subject 1> is @drama{char-001:甲}; <Subject 2> is @drama{char-002:乙}.\nsummary: Key handoff.\nretention_analysis: keep.\ndetailed_description:\n[Shot 1] <Subject 1> slides the key toward <Subject 2> across the wooden desk.\noverall_soundscape: rain.\nnon_diegetic_music: N/A";
    let locked_blk = json!({
        "block_index": 1, "director_version": VERSION_V2, "no_sub_no_bgm_lock": true,
        "generation_duration_sec": 6, "camera_cut_points": [],
        "referenced_assets": ["@drama{char-001:甲}", "@drama{char-002:乙}"],
        "subject_bindings": [
            {"subject": 1, "asset_id": "char-001", "name": "甲", "token": "@drama{char-001:甲}"},
            {"subject": 2, "asset_id": "char-002", "name": "乙", "token": "@drama{char-002:乙}"}
        ],
        "dialogue_lines": [],
        "camera_shots": [{"shot_id": 1, "start_ms": 0, "duration_ms": 6000, "voices": []}],
        "prompt": orig_prompt
    });
    let spec = crate::drama::video_prompt_adapter::resolve_video_model_spec("minimax_h3");

    // 1. critic_swap 互换 <Subject 1> 与 <Subject 2> 必须拒收
    let mut ep = json!({"director_version": VERSION_V2, "video_15s_blocks": [locked_blk.clone()]});
    let swap_prompt = orig_prompt.replace("char-001:甲", "TMP").replace("char-002:乙", "char-001:甲").replace("TMP", "char-002:乙");
    let applied = revisions::apply(&mut ep, &json!({}), &[json!({"block_index":1,"needs_rewrite":true,"prompt":swap_prompt})], &styled, &cast, &[], spec).unwrap();
    assert_eq!(applied, 0, "终审互换主体编号必须拒收");

    // 2. critic_alias 虚假别名 ZZZ 必须拒收；合法登记别名“老甲”允许通过并由程序规范重建为“甲”
    let fake_alias = orig_prompt.replace("char-001:甲", "char-001:ZZZ");
    assert_eq!(revisions::apply(&mut ep, &json!({}), &[json!({"block_index":1,"needs_rewrite":true,"prompt":fake_alias})], &styled, &cast, &[], spec).unwrap(), 0);
    let valid_alias = orig_prompt.replace("char-001:甲", "char-001:老甲").replace("wooden desk", "oak desk");
    let ok_n = revisions::apply(&mut ep, &json!({}), &[json!({"block_index":1,"needs_rewrite":true,"prompt":valid_alias})], &styled, &cast, &[], spec).unwrap();
    assert_eq!(ok_n, 1, "合法别名应允许并通过规范重建: {:?}", ep["screenplay_review"]["revisions"]["issues"]);
    assert!(ep["video_15s_blocks"][0]["prompt"].as_str().unwrap().contains("<Subject 1> is @drama{char-001:甲}"), "合法别名须由程序重建为规范显示名");

    // 3. critic_variant / critic_refs 不存在的变体 char-001__outfit-99 严禁回退基础 ID 放行
    let mut ep2 = json!({"director_version": VERSION_V2, "video_15s_blocks": [locked_blk.clone()]});
    let bad_refs = json!({"block_index":1,"needs_rewrite":true,"prompt":orig_prompt.replace("wooden desk","oak desk"),"referenced_assets":["@drama{char-001:甲}","@drama{char-002:乙}","@drama{char-001__outfit-99:ZZZ}"]});
    assert_eq!(revisions::apply(&mut ep2, &json!({}), &[bad_refs], &styled, &cast, &[], spec).unwrap(), 0);

    // 4. split_tag 跨相邻 segments 拼出 @drama{char-999:ZZZ} 必须在 Pass-2B 拼装后被拦
    let split_spec = json!({"block_index":1,"referenced_assets":["@drama{char-001:甲}","@drama{char-002:乙}"],"summary":"ok","overall_soundscape":"rain","shots":[{"shot":1,"segments":["@dra","ma{char-999:ZZZ} ",{"ref":"char-001"}," slides to ",{"ref":"char-002"}]}]});
    assert!(h3_assembler::assemble_h3_block(&locked_blk, &split_spec).is_err(), "跨段拼接机器标记必须在组装后被拦");

    // 5. 导出前复核拦截磁盘被篡改主体映射的 v2 分镜块
    let mut tampered_blk = locked_blk.clone();
    tampered_blk["prompt"] = json!(swap_prompt);
    assert!(subject_binding::verify_export_v2_block(&tampered_blk, &styled, &cast).is_err());

    // 6. both：整集重审 + 单任务待审同时成立时，普通重编必须保护人工稿（不覆写）
    let tmp = tmp_dir("both_guard");
    let cfg = ScriptCompileConfig { screenplay_first: true, screenplay_v2: true, ..Default::default() };
    let (mut prev, k0) = make_verified_prev_ep(&tmp, &cfg);
    prev["director_review_required"] = json!(true);
    prev["director_review_tasks"] = json!(["shot-ep01-01"]);
    prev["quality_gate_status"] = json!("needs_review");
    prev["video_15s_blocks"][0]["camera_shots"][0]["frame"] = json!("人工改过的镜头");
    assert!(stage_reuse::resolve_stage_reuse(Some(&prev), &k0, &cfg).is_err(), "both 组合人工稿不得被普通重编静默覆盖");
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn r4_backup_error_aborts_persisted_cfg_clears_force_and_variants_align_with_compiler() {
    use crate::drama::screenplay::subject_binding;
    // 1. 备份路径被目录占用时必须返回错误；正常备份旋转历史副本；persisted_compile_config 剥离 force_full_recompile
    let tmp = tmp_dir("r4_backup");
    fs::create_dir_all(tmp.join("drama/ep001_manual_backup.json")).unwrap();
    assert!(stage_reuse::backup_episode_before_force(&tmp, 1, &json!({"episode_num":1})).is_err());
    fs::remove_dir(tmp.join("drama/ep001_manual_backup.json")).unwrap();
    stage_reuse::backup_episode_before_force(&tmp, 1, &json!({"episode_num":1,"tag":"first"})).unwrap();
    stage_reuse::backup_episode_before_force(&tmp, 1, &json!({"episode_num":1,"tag":"second"})).unwrap();
    assert!(fs::read_to_string(tmp.join("drama/ep001_manual_backup_prev.json")).unwrap().contains("first"));
    let persisted = stage_reuse::persisted_compile_config(&ScriptCompileConfig { force_full_recompile: true, ..Default::default() });
    assert!(!persisted.force_full_recompile);
    let _ = fs::remove_dir_all(&tmp);

    // 2. 精确登记角色 outfit_variants（含省略 asset_id 派生与别称）和场景 state_variants，同时继续拒绝未登记变体
    let styled = json!({
        "character_sheets": [{"asset_id":"char-001","name":"甲","aliases":["老甲"],"outfit_variants":[{"asset_id":"char-001__outfit-01","variant_name":"雨衣"},{"variant_name":"夜行衣"}]}],
        "scene_sheets": [{"asset_id":"scene-001","name":"旧屋","state_variants":[{"asset_id":"scene-001__state-01","variant_name":"夜雨"}]}],
        "prop_sheets": []
    });
    let cast = json!({"characters":[{"character_id":"char-001","name":"甲"}]});
    let outfit_blk = json!({
        "director_version": VERSION_V2,
        "referenced_assets": ["@drama{char-001__outfit-01:甲·雨衣}", "@drama{char-001__outfit-02:老甲·夜行衣}", "@drama{scene-001__state-01:旧屋·夜雨}"],
        "subject_bindings": [
            {"subject":1,"asset_id":"char-001__outfit-01","name":"甲·雨衣"},
            {"subject":2,"asset_id":"scene-001__state-01","name":"旧屋·夜雨"}
        ],
        "prompt": "subject_definitions: <Subject 1> is @drama{char-001__outfit-01:甲·雨衣}; <Subject 2> is @drama{scene-001__state-01:旧屋·夜雨}.\nsummary: Rain.\nretention_analysis: keep.\ndetailed_description:\n[Shot 1] <Subject 1> enters <Subject 2>.\noverall_soundscape: rain.\nnon_diegetic_music: N/A"
    });
    assert!(subject_binding::verify_export_v2_block(&outfit_blk, &styled, &cast).is_ok());
    let unreg_blk = json!({
        "director_version": VERSION_V2,
        "referenced_assets": ["@drama{char-001__outfit-99:甲·假衣}"],
        "prompt": "subject_definitions: <Subject 1> is @drama{char-001__outfit-99:甲·假衣}.\nsummary: Bad.\nretention_analysis: keep.\ndetailed_description:\n[Shot 1] <Subject 1>.\noverall_soundscape: rain.\nnon_diegetic_music: N/A"
    });
    assert!(subject_binding::verify_export_v2_block(&unreg_blk, &styled, &cast).is_err());
}
