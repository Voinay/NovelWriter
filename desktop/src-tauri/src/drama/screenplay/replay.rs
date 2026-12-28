//! 可选本地回放。仅读人工指定的工作稿，在内存中验证，不重编、不写项目、不请求模型。
use super::*;
use std::path::Path;

fn read(root: &Path, path: &str) -> Value {
    serde_json::from_slice(&std::fs::read(root.join(path)).unwrap()).unwrap()
}

#[test]
#[ignore = "需通过 NW_REPLAY 指定本地隔离工作稿目录"]
fn replay_workprint() {
    let dir = std::env::var("NW_REPLAY").unwrap();
    let root = Path::new(&dir);
    let chapter = std::fs::read_to_string(root.join("chapters/ch_001.md")).unwrap();
    let mut doc = read(root, "logs/screenplay_raw.json");
    let cfg = ScriptCompileConfig {
        screenplay_first: true,
        target_episode_sec: 120,
        ..Default::default()
    };
    script(&mut doc, &chapter, cfg.max_line_chars as usize).unwrap();
    let mut plan = read(root, "logs/director_raw.json");
    let project = |p| projection::project(&doc, p, &cfg, 4, 15);
    let raw = project(plan.clone());
    let mut patch = json!({});
    if let Ok(path) = std::env::var("NW_REPLAY_PATCH") {
        patch = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        for (pointer, v) in patch["annotations"].as_object().unwrap() {
            let voice = plan.pointer_mut(pointer).expect("工作稿路径无效");
            assert_eq!(voice["mode"], "offscreen");
            assert!(voice.get("reveal").is_none());
            voice["reveal"] = v.clone();
        }
    }
    println!("原稿投影 {:?}", raw.as_ref().err());
    if let Some(expected) = patch["rejection"].as_str() {
        assert!(raw.as_ref().unwrap_err().contains(expected));
    }
    let pending = "drama/ep001_audit_pending_draft.json";
    if root.join(pending).is_file() {
        let mut draft = read(root, pending);
        let issues = native::conflicts(&mut draft);
        println!("原稿提示词检查 {issues:?}");
        assert!(issues.is_empty());
    }
    let (mut ep, bp) = project(plan).unwrap();
    ep["director_version"] = json!(VERSION);
    ep["screenplay"] = doc;
    let context = source_context(&ep, &chapter);
    if let Ok(text) = std::env::var("NW_REPLAY_QUOTE") {
        assert!(context.contains(&text), "终审缺少预期原文");
        println!("原稿关键引文核对通过");
    }
    timeline::align(&mut ep).unwrap();
    crate::drama::director_plan::lint_and_enrich_episode_blocks(&mut ep, Some(&bp));
    let seconds = crate::drama::episode_verifier::assign_dynamic_clip_timings(&mut ep, 1, 4, 15);
    let tasks = ep["video_15s_blocks"].as_array().unwrap();
    let shots = tasks
        .iter()
        .flat_map(|t| t["camera_shots"].as_array().unwrap())
        .count();
    let lines = tasks
        .iter()
        .flat_map(|t| t["dialogue_lines"].as_array().unwrap())
        .count();
    println!(
        "{} tasks / {shots} shots / {lines} lines / {seconds}s",
        tasks.len()
    );
    for task in tasks {
        let context = crate::drama::staging::with_openings(
            tasks,
            task["block_index"].as_u64().unwrap() as usize - 1,
            json!({}),
        );
        assert_eq!(context["direction_review"], task["direction_review"]);
        for (i, shot) in context["camera_shots"]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
        {
            assert_eq!(shot["shot_id"], i + 1);
            assert!(shot.get("episode_start_ms").is_none());
            assert_eq!(shot["start_ms"], task["camera_shots"][i]["start_ms"]);
        }
        if let Some(notes) = task.get("direction_review") {
            println!("T{} {notes}", task["block_index"]);
        }
    }
}

/// 两次独立检查。先读原稿，再在内存中应用明确列出的对照项，不把后者当原稿验收。
#[test]
#[ignore = "需 NW_REPLAY 和 NW_CONTRACT_CASE，仅读取指定文字稿"]
fn replay_contract() {
    let root = std::env::var("NW_REPLAY").unwrap();
    let root = Path::new(&root);
    let case = read(Path::new(""), &std::env::var("NW_CONTRACT_CASE").unwrap());
    let chapter = std::fs::read_to_string(root.join("chapters/ch_001.md")).unwrap();
    let mut input = json!({"doc":read(root,"logs/screenplay_raw.json"),"plan":read(root,"logs/director_raw.json")});
    let cfg = ScriptCompileConfig {
        screenplay_first: true,
        target_episode_sec: 120,
        ..Default::default()
    };
    let spec = crate::drama::video_prompt_adapter::resolve_video_model_spec("minimax_h3");
    let roster = crate::drama::voice_requirements::VoiceRoster::new(
        &read(root, "drama/styled_assets.json"),
        &read(root, "drama/voice_casting.json"),
    );
    let check = |key: &str, result: Result<(), String>| {
        let reason = result.err().unwrap_or_default();
        println!("{key} {reason}");
        if case[key].is_null() {
            assert!(reason.is_empty(), "{key} {reason}");
        } else {
            for s in case[key].as_array().unwrap() {
                assert!(reason.contains(s.as_str().unwrap()), "{reason}");
            }
        }
    };
    check(
        "writer",
        script(&mut input["doc"].clone(), &chapter, 18).map(|_| ()),
    );
    check(
        "director",
        contract::planning(&input["doc"], &input["plan"], true),
    );
    for (path, new) in case["changes"].as_object().unwrap() {
        let (parent, key) = path.rsplit_once('/').unwrap();
        let obj = input.pointer_mut(parent).expect("无此工作稿路径");
        assert!(obj.is_object());
        obj[key] = new.clone();
    }
    script(&mut input["doc"], &chapter, 18).unwrap();
    let (mut ep, bp) =
        projection::project(&input["doc"], input["plan"].clone(), &cfg, 4, 15).unwrap();
    ep["director_version"] = json!(VERSION);
    ep["screenplay"] = input["doc"].clone();
    timeline::align(&mut ep).unwrap();
    check("budget", contract::check_budget(&ep, spec, &roster));
    crate::drama::director_plan::lint_and_enrich_episode_blocks(&mut ep, Some(&bp));
    let seconds = crate::drama::episode_verifier::assign_dynamic_clip_timings(&mut ep, 1, 4, 15);
    let tasks = ep["video_15s_blocks"].as_array().unwrap();
    let mut shots = 0;
    let mut lines = 0;
    for t in tasks {
        let mut ctx = json!({});
        add_context(t, &mut ctx);
        for (i, s) in ctx["camera_shots"].as_array().unwrap().iter().enumerate() {
            assert_eq!(s["shot_id"], i + 1);
            assert!(s.get("episode_start_ms").is_none());
            shots += 1;
        }
        lines += t["dialogue_lines"].as_array().unwrap().len();
    }
    assert_eq!(json!([tasks.len(), shots, lines, seconds]), case["counts"]);
    println!(
        "对照组 {} tasks {shots} cameras {lines} lines {seconds}s",
        tasks.len()
    );
    let pending = "drama/ep001_audit_pending_draft.json";
    if root.join(pending).is_file() {
        let mut draft = read(root, pending);
        let issues = native::conflicts(&mut draft);
        check("draft", Err(issues.join(" ")));
        for i in case["reconstruct"].as_array().into_iter().flatten() {
            let t = &mut draft["video_15s_blocks"][i.as_u64().unwrap() as usize - 1];
            let raw = native::reconstruct(t);
            t["prompt"] = json!(native::expand(t, raw));
            if std::env::var_os("NW_PRINT_TEST_FIXTURE").is_some() {
                println!("REPLAY_BLOCK={t}");
            }
        }
        let issues = native::conflicts(&mut draft);
        assert!(issues.iter().all(|s| !s.contains("切点漂移")), "{issues:?}");
        check("remaining", Err(issues.join(" ")));
    }
}

/// 真实工作稿按已到达阶段回放。旧提示词不重新生成，不把旧稿失败伪装成修复。
#[test]
#[ignore = "指定 NW_REPLAY 项目与 NW_EXPECT 计数；仅读文字和锁图文件名"]
fn replay_stages() {
    let dir = std::env::var("NW_REPLAY").unwrap();
    let root = Path::new(&dir);
    let expected: Value = serde_json::from_str(&std::env::var("NW_EXPECT").unwrap()).unwrap();
    let chapter = std::fs::read_to_string(root.join("chapters/ch_001.md")).unwrap();
    let mut doc = read(root, "logs/screenplay_raw.json");
    let cfg = ScriptCompileConfig {
        screenplay_first: true,
        target_episode_sec: 120,
        ..Default::default()
    };
    let old = doc.clone();
    script(&mut doc, &chapter, cfg.max_line_chars as usize).unwrap();
    let beats = doc["beats"].as_array().unwrap();
    let mut quotes = 0;
    for (i, b) in beats.iter().enumerate() {
        assert!(chapter.contains(b["source"].as_str().unwrap()));
        if old["beats"][i]["source"] != b["source"] {
            let span = b["source_utf16"].as_array().unwrap();
            let text = chapter.encode_utf16().collect::<Vec<_>>();
            assert_eq!(
                String::from_utf16(
                    &text[span[0].as_u64().unwrap() as usize..span[1].as_u64().unwrap() as usize]
                )
                .unwrap(),
                b["source"].as_str().unwrap()
            );
            quotes += 1;
        }
    }
    assert_eq!(expected["beats"], beats.len());
    assert_eq!(expected["quotes"], quotes);
    println!("剧本 {} 拍，等价引号定位 {quotes} 处", beats.len());
    if !root.join("logs/director_raw.json").is_file() {
        assert!(expected.get("tasks").is_none());
        println!("没有导演稿，验证到剧本止");
        return;
    }
    let (mut ep, mut plan) =
        projection::project(&doc, read(root, "logs/director_raw.json"), &cfg, 4, 15).unwrap();
    let styled = read(root, "drama/styled_assets.json");
    scenes::select(&mut ep, &mut plan, &styled, &root.join("drama"));
    contract::check_budget(
        &ep,
        crate::drama::video_prompt_adapter::resolve_video_model_spec("minimax_h3"),
        &crate::drama::voice_requirements::VoiceRoster::new(
            &styled,
            &read(root, "drama/voice_casting.json"),
        ),
    )
    .unwrap();
    timeline::align(&mut ep).unwrap();
    ep["director_version"] = json!(VERSION);
    ep["screenplay"] = doc;
    crate::drama::director_plan::lint_and_enrich_episode_blocks(&mut ep, Some(&plan));
    let tasks = ep["video_15s_blocks"].as_array().unwrap();
    let mut times = vec![];
    let mut changes = 0;
    for (i, b) in tasks.iter().enumerate() {
        let mut item = json!({});
        add_context(b, &mut item);
        assert_eq!(item["entry_scene_ids"], b["planned_scene_ids"]);
        for note in b["direction_review"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            if note.contains("对白紧") {
                times.push(i + 1);
                println!("T{} {note}", i + 1);
            }
        }
        changes += b["scene_selection"].as_array().unwrap().len();
    }
    let gaps = scenes::gaps(&ep);
    let bad = crate::drama::scene_state_guard::detect_scene_state_temporal_conflicts(&ep, &styled);
    println!(
        "新计划 {} 任务，调整场景{changes}，入场缺口{}，时序冲突{}，对白紧{}",
        tasks.len(),
        gaps.len(),
        bad.len(),
        times.len()
    );
    assert!(bad.is_empty());
    let mut draft = read(root, "drama/ep001_audit_pending_draft.json");
    let before =
        crate::drama::scene_state_guard::detect_scene_state_temporal_conflicts(&draft, &styled);
    review::check_clocks(&mut draft, &chapter);
    let errors = native::conflicts(&mut draft);
    println!(
        "旧提示词场景冲突{}，钟点 {:?}，原有和新增复核项共{}",
        before.len(),
        draft["clock_review"],
        errors.len()
    );
    assert!(errors
        .iter()
        .all(|s| s.contains("原文归属") || s.contains("钟点")));
    assert_eq!(expected["tasks"], tasks.len());
    assert_eq!(
        expected["results"],
        json!([
            changes,
            gaps.len(),
            times.len(),
            before.len(),
            draft["clock_review"].as_array().unwrap().len()
        ])
    );
}
