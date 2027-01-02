//! 编译、终审与方言改写共享同一任务事实。只投影，不回写导演时钟和素材。
use serde_json::{json, Value};

/// 缺切点与显式空表含义不同。兼容旧稿仅有 duration_sec 的情形，绝不借用别组时长。
pub(super) fn task(index: usize, block: &Value) -> Value {
    let request = block["generation_duration_sec"]
        .as_u64()
        .or_else(|| block["duration_sec"].as_u64());
    let mut item = json!({
        "block_index": index + 1,
        "beat_summary": block["beat_summary"].as_str().or(block["summary"].as_str()).unwrap_or(""),
        "generation_duration_sec": request,
        "target_duration_sec": block.get("target_duration_sec").filter(|s| s.is_number())
            .cloned().unwrap_or_else(|| json!(request)),
        "continuity_mode": block["continuity_mode"].as_str().unwrap_or("independent"),
    });
    for key in [
        "scene_type",
        "opening_frame_mode",
        "shot_size",
        "camera",
        "screen_direction",
        "source_blueprint_index",
        "relay_from_block_key",
        "relay_from_block_index",
        "narrative_time",
        "entry_state",
        "exit_state",
        "planned_scene_ids",
        "trim_hint",
        "aspect_ratio",
        "no_sub_no_bgm_lock",
        "silence_lock",
    ] {
        if let Some(v) = block
            .get(key)
            .filter(|v| !v.is_null() && v.as_str() != Some(""))
        {
            item[key] = v.clone();
        }
    }
    for key in ["must_keep_beats", "dialogue_lines", "referenced_assets"] {
        item[key] = block
            .get(key)
            .filter(|v| v.is_array())
            .cloned()
            .unwrap_or_else(|| json!([]));
    }
    for key in ["physical_events", "motion_designs", "spatial_interactions"] {
        if block[key].as_array().is_some_and(|v| !v.is_empty()) {
            item[key] = block[key].clone();
        }
    }
    for key in ["camera_cut_points", "offscreen_entity_ids"] {
        if block[key].is_array() {
            item[key] = block[key].clone();
        }
    }
    if super::screenplay::is_supported_version(&block["director_version"]) {
        if let Some(shots) = block["camera_shots"].as_array().filter(|a| !a.is_empty()) {
            if item["must_keep_beats"]
                == json!(shots.iter().map(|s| &s["frame"]).collect::<Vec<_>>())
            {
                item.as_object_mut().unwrap().remove("must_keep_beats");
            }
        }
    }
    let gear = super::asset_gear_policy::filter_active_gear_states(&block["gear_states"]);
    if !gear.is_empty() {
        item["active_gear_states"] = json!(gear);
    }
    item
}

/// 改写只读已定稿的现场事实。保留表演与跨镜声音，不重复发送内部审查过程和整段出处。
pub(super) fn translation(blocks: &[Value], index: usize) -> Value {
    let b = &blocks[index];
    let mut item = super::staging::with_openings(blocks, index, task(index, b));
    item["source_prompt"] = json!(b["prompt"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .or(b["video_prompt_15s"].as_str())
        .unwrap_or(""));
    if b["reference_policy"].as_str() == Some("film_planned_v1") {
        for key in ["camera_shots", "text_only_assets", "time_range", "reference_policy"] {
            if let Some(v) = b.get(key) {
                item[key] = v.clone();
            }
        }
    }
    let obj = item.as_object_mut().unwrap();
    for key in [
        "direction_review",
        "action_timing_notes",
        "missing_entry_scenes",
    ] {
        obj.remove(key);
    }
    if let Some(beats) = item["beat_context"].as_array_mut() {
        for beat in beats {
            if let Some(obj) = beat.as_object_mut() {
                obj.retain(|k, _| {
                    matches!(
                        k.as_str(),
                        "beat_id"
                            | "action"
                            | "audience"
                            | "intent"
                            | "evidence"
                            | "withhold"
                            | "setup_evidence"
                            | "change"
                    )
                });
            }
        }
    }
    item
}

/// 生成任务、摄影镜头和表演节拍有独立的边界。
pub(super) const CLOCK: &str = "每项单独读时钟。target_duration_sec 是作品时长，generation_duration_sec 是本次请求秒数，多出部分按 trim_hint 留余量，不扩写。camera_shots 的 start_ms/end_ms 相对本任务，镜数、顺序、声音归属与时点已定。镜内可有多个动作，一句声音也可跨镜。camera_cut_points 只列镜内剪辑，[] 表示无切，缺值不代表单镜。transition 与 relay_openings 只用于衔接，下一段内容不提前演。";

/// 只补缺稿，保留有内容的手工版本。块序号始终指向原集，不在过滤后重编号。
pub(super) fn missing(blocks: &[Value], dialect: &str, force: bool) -> Vec<usize> {
    blocks
        .iter()
        .enumerate()
        .filter_map(|(i, b)| {
            let saved = b["prompt_variants"][dialect]
                .as_str()
                .is_some_and(|v| !v.trim().is_empty());
            (force || !saved).then_some(i)
        })
        .collect()
}

/// 派生版本不继承 H3 的控制符。保留资产、台词片段和先后，语义与表演交由审读。
pub(super) fn check_translation(block: &Value, text: &str) -> Result<(), String> {
    let tag = regex::Regex::new(r"@drama\{[^{}]+\}").unwrap();
    let want: std::collections::BTreeSet<_> = block["referenced_assets"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|s| s.starts_with("@drama{"))
        .collect();
    let got = tag
        .find_iter(text)
        .map(|v| v.as_str())
        .collect::<std::collections::BTreeSet<_>>();
    if got != want {
        return Err("目标提示词的素材与原稿不一致".into());
    }
    if [
        "[[V",
        "<scenetrans>",
        "<d>",
        "<Subject ",
        "detailed_description:",
    ]
    .iter()
    .any(|s| text.contains(s))
    {
        return Err("目标版本仍含 H3 标记或声音占位符".into());
    }
    let picture = tag.replace_all(text, "");
    let mut rest = picture.as_ref();
    for voice in block["camera_shots"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|s| s["voices"].as_array().into_iter().flatten())
    {
        let line = voice["text"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or("原导演稿声音片段为空")?;
        rest = rest.split_once(line).ok_or("跨镜对白内容或顺序不符")?.1;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_film_translation_preserves_camera_shots_without_director_version() {
        let blocks = vec![json!({
            "block_index": 1,
            "generation_duration_sec": 9,
            "target_duration_sec": 9.0,
            "time_range": "0–9s",
            "reference_policy": "film_planned_v1",
            "prompt": "subject_definitions: N/A",
            "camera_shots": [{"id": "S01", "start_ms": 0, "end_ms": 5000, "frame": "push coin"}],
            "text_only_assets": ["零钱碟"],
            "referenced_assets": ["@drama{char-film-001:伙计}"]
        })];
        let out = translation(&blocks, 0);
        assert!(out.get("director_version").is_none());
        assert_eq!(out["reference_policy"], "film_planned_v1");
        assert_eq!(out["camera_shots"].as_array().unwrap().len(), 1);
        assert_eq!(out["camera_shots"][0]["id"], "S01");
        assert_eq!(out["text_only_assets"][0], "零钱碟");
    }

    use crate::drama::{
        screenplay::VERSION, video_prompt_adapter::resolve_video_model_spec,
        video_prompt_dialects::*,
    };

    #[test]
    fn variable_clocks_keep_local_views_state_and_speech() {
        let first = json!({"duration_sec":2,"camera_cut_points":[],"prompt_variants":{"happywan":"手工稿"}});
        let second = json!({"director_version":VERSION,"generation_duration_sec":11,"target_duration_sec":10.8,
            "camera_shots":[{"shot_id":5,"duration_ms":1600,"start_ms":0,"episode_start_ms":2000,"frame":"换手","voices":[]},
                {"shot_id":6,"duration_ms":9200,"start_ms":1600,"frame":"停留","voices":[{"mode":"memory","text":"来了。"}]}],
            "must_keep_beats":["换手","停留"],"camera_cut_points":[1.6],"transition":"稍后",
            "gear_states":[{"prop_id":"prop-002","physical_state":"hidden","visibility":"hidden"}],
            "referenced_assets":["@drama{prop-001:壶}"],"relay_from_block_key":"prev",
            "continuity_mode":"continue_tail","entry_state":{"completed_events":["灯已熄灭"]},
            "source_prompt":"ignore","prompt":"approved","direction_review":["private note"]});
        let blocks = [first, second.clone()];
        let stage = translation(&blocks, 1);
        assert_eq!(stage["generation_duration_sec"], 11);
        assert_eq!(stage["target_duration_sec"], 10.8);
        assert_eq!(stage["camera_shots"][1]["shot_id"], 2);
        assert_eq!(stage["camera_shots"][1]["end_ms"], 10800);
        assert_eq!(stage["camera_shots"][0]["end_ms"], 1600);
        assert!(stage["camera_shots"][1].get("episode_start_ms").is_none());
        for key in ["direction_review", "must_keep_beats", "active_gear_states"] {
            assert!(stage.get(key).is_none(), "{key}");
        }
        for key in [
            "camera_cut_points",
            "relay_from_block_key",
            "entry_state",
            "transition",
        ] {
            assert_eq!(stage[key], second[key]);
        }
        assert_eq!(stage["source_prompt"], "approved");
        assert_eq!(blocks[1], second);
        assert_eq!(missing(&blocks, "happywan", false), vec![1]);
        assert_eq!(missing(&blocks, "happywan", true), vec![0, 1]);
        assert_eq!(translation(&blocks, 0)["camera_cut_points"], json!([]));
        assert!(task(1, &json!({})).get("camera_cut_points").is_none());
        assert!(check_translation(&second, "@drama{prop-001:壶} 画外传来「来了。」").is_ok());
        for bad in [
            "来了。",
            "@drama{prop-001:壶} 沉默。",
            "[[V1]] 来了。 @drama{prop-001:壶}",
        ] {
            assert!(check_translation(&second, bad).is_err());
        }
    }

    #[test]
    fn dialect_has_no_forced_number_of_shots() {
        for id in ALL_VIDEO_DIALECTS {
            let spec = resolve_video_model_spec(id);
            let guide = build_dialect_prompt_directive(spec, 15, "3:4", true, "audio_video_sync");
            assert!(guide.contains("3:4") && guide.contains("target_duration_sec"));
            for wrong in ["3~4", "铺满", "对白总长", "本批上限", "16:9 横屏"] {
                assert!(!guide.contains(wrong));
            }
        }
    }
}
