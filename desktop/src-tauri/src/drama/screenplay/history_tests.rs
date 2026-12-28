//! 用本机历史文本回包验证边界。不构建模型客户端，不回写输入项目。
use super::*;
use crate::drama::{
    video_prompt_adapter::resolve_video_model_spec, voice_requirements::VoiceRoster,
};

fn replay(c: &Value) -> Result<Value, String> {
    let mut doc = c["writer"].clone();
    writer_input::prepare(&mut doc)?;
    script(&mut doc, c["source"].as_str().unwrap(), 40)?;
    contract::writing(&doc)?;
    let mut plan = c["director"].clone();
    director_input::prepare(&mut plan)?;
    let cfg = ScriptCompileConfig {
        screenplay_first: true,
        target_episode_sec: c["target"].as_u64().unwrap() as u32,
        ..Default::default()
    };
    let (mut ep, bp) = projection::project(&doc, plan, &cfg, 4, 15)?;
    let spec = resolve_video_model_spec("minimax_h3");
    let roster = VoiceRoster::new(&c["styled"], &c["cast"]);
    contract::check_budget(&ep, spec, &roster)?;
    timeline::align(&mut ep)?;
    ep["director_version"] = json!(VERSION);
    ep["director_target_sec"] = c["target"].clone();
    let mut warnings = vec![];
    boundaries::review(&ep, &mut warnings);
    println!("{} review {:?}", c["id"], warnings);
    let blocks = ep["video_15s_blocks"].as_array().unwrap();
    let shots: Vec<_> = blocks
        .iter()
        .flat_map(|b| b["camera_shots"].as_array().unwrap())
        .collect();
    let timings: Vec<_> = shots.iter().map(|s| &s["duration_ms"]).collect();
    let raw = c["director"]
        .as_array()
        .or_else(|| c["director"]["tasks"].as_array())
        .unwrap();
    let original: Vec<_> = raw
        .iter()
        .flat_map(|b| b["camera_shots"].as_array().unwrap())
        .map(|s| &s["duration_ms"])
        .collect();
    assert_eq!(timings, original);
    println!(
        "{} tasks={} ms={:?} shows={} relay={} music={}",
        c["id"],
        blocks.len(),
        timings
            .iter()
            .map(|d| d.as_u64().unwrap())
            .collect::<Vec<_>>(),
        shots
            .iter()
            .filter(|s| s["shows_normalized_from"].is_array())
            .count(),
        blocks
            .iter()
            .filter(|b| b.get("opening_normalized_from").is_some())
            .count(),
        bp["music_source_task"]
    );
    if let Some(finals) = c["finals"].as_array() {
        assert_eq!(blocks.len(), finals.len());
        let fixture = std::path::PathBuf::from(std::env::var("NW_DIRECTION_CASES").unwrap());
        // 回包目录没有项目媒体。用正式白名单逻辑重建资产表，关闭音频加载。
        let library = crate::files::archive_assets::build_whitelisted_assets_and_media(
            fixture.parent().unwrap(),
            "replay",
            &c["styled"],
            &c["cast"],
            false,
        )
        .unwrap()
        .drama_library;
        let mut result = json!({"blocks":c["drafts"]});
        crate::drama::output_rows::prompts(&mut result)?;
        let rows = crate::drama::output_rows::ordered(&result, blocks, true, 25)?;
        let mut work = ep.clone();
        work["screenplay"] = doc;
        crate::drama::director_plan::lint_and_enrich_episode_blocks(&mut work, Some(&bp));
        crate::drama::episode_verifier::assign_dynamic_clip_timings(&mut work, 1, 4, 15);
        for (t, (row, p)) in work["video_15s_blocks"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .zip(rows)
        {
            assert!(crate::drama::subshot_compiler::delivery::apply(
                t,
                row,
                p,
                &c["cast"],
                &[],
                spec
            ));
            native::check(t)?;
        }
        let res = &c["critic"];
        let edits =
            crate::drama::critic_output::reviewed(res, blocks.len()).map_err(|e| e.message)?;
        let gaps = causality::gaps(&work, c["source"].as_str().unwrap());
        review::record(&mut work, res, c["source"].as_str().unwrap()).map_err(|e| e.message)?;
        let count = revisions::apply(&mut work, res, edits, &c["styled"], &c["cast"], &[], spec)
            .map_err(|e| e.message)?;
        causality::record(&mut work, &gaps, res);
        println!(
            "{} revisions={} issues={}",
            c["id"], count, work["screenplay_review"]["revisions"]["issues"]
        );
        assert_eq!(count, edits.len());
        crate::drama::director_plan::lint_and_enrich_episode_blocks(&mut work, Some(&bp));
        review::check_clocks(&mut work, c["source"].as_str().unwrap());
        let report = crate::drama::episode_verifier::sync_and_verify_episode_refs(
            &mut work,
            fixture.parent().unwrap(),
            &c["styled"],
            &c["cast"],
            spec,
        );
        println!(
            "{} quality={} ready={} missing={} overload={}",
            c["id"],
            report["quality_gate_status"],
            report["technical_render_ready"],
            report["missing_locked_images"]
                .as_array()
                .map_or(0, Vec::len),
            report["load_summary"]["overloaded_blocks"]
        );
        assert_eq!(report["quality_gate_status"], "passed");
        for field in [
            "director_issues",
            "h3_subject_binding_issues",
            "slot_limit_violations",
            "unknown_assets",
        ] {
            assert_eq!(report[field], json!([]), "{field}");
        }
        for (i, locked) in work["video_15s_blocks"]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
        {
            assert_eq!(locked["camera_cut_points"], finals[i]["camera_cut_points"]);
            assert_eq!(locked["prompt"], locked["prompt_variants"][spec.id]);
            let before = finals[i]["prompt"].as_str().unwrap().to_owned();
            let after = locked["prompt"].as_str().unwrap();
            assert_eq!(
                before.split_once("detailed_description:").unwrap().1,
                after.split_once("detailed_description:").unwrap().1
            );
            assert!(after.chars().count() <= spec.max_prompt_chars);
            assert_eq!(
                before.matches("@drama{").count(),
                after.matches("@drama{").count()
            );
            native::check(locked)?;
            let metrics =
                |p: &str| crate::drama::prompt_metrics::compute_prompt_metrics(p, spec.id, 15);
            assert_eq!(
                metrics(after).camera_cut_count,
                metrics(&before).camera_cut_count
            );
            assert_eq!(
                metrics(after).subject_def_ref_count,
                metrics(&before).subject_def_ref_count
            );
            let exported = crate::files::archive_video_refs::enrich_video_block_prompt(
                after,
                &locked,
                &library,
                &c["styled"],
                spec,
            );
            assert!(exported.chars().count() <= spec.max_prompt_chars);
            assert_eq!(
                exported.matches("@drama{").count(),
                after.matches("@drama{").count()
            );
            println!(
                "{} final {} {} -> {} chars",
                c["id"],
                i + 1,
                before.chars().count(),
                after.chars().count()
            );
            if std::env::var_os("NW_PRINT_REPLAY").is_some() {
                println!(
                    "NW_PROMPT {}",
                    json!({"id":c["id"],"index":i+1,"prompt":exported})
                );
            }
        }
    }
    Ok(ep)
}

#[test]
#[ignore = "用 NW_DIRECTION_CASES 指定本机 JSON 回包清单"]
fn replay_direction_cases() {
    let cases: Value = serde_json::from_slice(
        &std::fs::read(std::env::var("NW_DIRECTION_CASES").unwrap()).unwrap(),
    )
    .unwrap();
    let mut failed = vec![];
    for case in cases.as_array().unwrap() {
        let result = replay(case);
        if let Err(e) = &result {
            println!("{} {e}", case["id"]);
        }
        if result.is_ok() != case["ok"] {
            failed.push(case["id"].clone());
        }
    }
    assert!(failed.is_empty(), "{failed:?}");
}
