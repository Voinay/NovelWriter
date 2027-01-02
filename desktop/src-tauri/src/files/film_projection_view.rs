//! 短片统一只读投影视图 —— 供 ④ 资产台、⑥ 总览台与 ⑦ 导出中心共用同一份派生结果。
//!
//! 关键不变量：
//! 1. 绝不写盘、不建卡、不改 `drama_pack.json` 或 `styled_assets.json`、不调用任何 LLM；
//! 2. 分两层读取：即使资产/时码校验失败，仍完整返回底层原始分镜与定位诊断，绝不静默归零或降级到小说章节；
//! 3. 禁止泄露密钥、媒体二进制或宿主机绝对路径，仅返回受限的可读业务视图与相对资源路径。

use super::film_delivery::{self, FilmDeliveryInput, FilmOptions};
use crate::drama::short_film::prod_store_state::get_film_production_state;
use crate::drama::short_film::store::read_latest_commission_strict;
use crate::response::AppResult;
use crate::security::path_policy::resolve_project_dir;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

/// 只读短片投影入参（仅接收版本与交付偏好，绝不接收正文或任意磁盘路径）。
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FilmProjectionInput {
    pub slug: String, pub dialect: Option<String>, pub aspect: Option<String>,
    pub resolution: Option<String>, pub assets: Option<bool>, pub voices: Option<bool>,
    pub music: Option<bool>, pub visual_style: Option<String>, pub include_prompts: Option<bool>,
}

/// 投影来源版本指纹。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilmSourceStamp {
    pub commission_rev: Option<u32>, pub script_rev: Option<u32>, pub script_sha: Option<String>,
    pub storyboard_rev: Option<u32>, pub storyboard_sha: Option<String>,
    pub stale: bool, pub staleness_reasons: Vec<String>,
}

/// 生效后的视觉风格摘要。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilmStyleSummary { pub anchor: String, pub source: String, pub locked: bool }

/// 本片所需资产卡只读视图（区分项目已定妆卡、待定妆卡与派生状态变体）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilmProjectedAssetCard {
    pub id: String, pub name: String, pub kind: String, pub origin: String, pub has_image: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_rel_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_asset_id: Option<String>,
    pub prompt: String, pub used_in_shots: Vec<String>,
}

/// 单个视频生成任务的只读投影视图。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilmProjectedTask {
    pub block_index: usize, pub shots: Vec<String>, pub time_range: String,
    pub target_sec: f64, pub requested_sec: u64, pub trim_policy: String,
    pub images: Vec<String>, pub pending_images: Vec<String>,
    pub audio: Vec<String>, pub audio_ms: u64, pub text_only: Vec<String>,
    pub prompt_stage: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
}

/// 跨台统一的短片统计汇总。
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilmProjectionCounts {
    pub shot_count: usize, pub task_count: usize, pub target_sec: f64, pub requested_sec: u64,
    pub card_count: usize, pub caption_count: usize, pub character_count: usize,
    pub scene_count: usize, pub prop_count: usize, pub bound_image_count: usize,
    pub pending_image_count: usize, pub voice_count: usize, pub locked_voice_count: usize,
}

/// 短片统一只读投影结果（供 ④ 资产、⑥ 总览、⑦ 导出共用）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilmProjectionView {
    pub slug: String,
    pub status: String,
    pub source_stamp: FilmSourceStamp,
    pub plan_hash: Option<String>,
    pub dialect: String,
    pub aspect: String,
    pub resolution: String,
    pub style: FilmStyleSummary,
    pub asset_cards: Vec<FilmProjectedAssetCard>,
    pub tasks: Vec<FilmProjectedTask>,
    pub counts: FilmProjectionCounts,
    pub diagnostics: Vec<String>,
}

fn clean_opt(v: Option<&str>, default: &str) -> String {
    v.map(str::trim).filter(|s| !s.is_empty()).unwrap_or(default).to_string()
}

fn default_res_for(dialect: &str) -> &'static str {
    if dialect == "minimax_h3" { "768P" } else { "1080p" }
}

fn extract_card_image(card: &Value) -> Option<String> {
    card.pointer("/local_reference_image/rel_path")
        .or_else(|| card.pointer("/reference_image/rel_path"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with('/') && !s.contains(".."))
        .map(String::from)
}

fn collect_asset_cards(
    styled: &Value,
    bound_ids: &HashSet<String>,
    used_ids: &HashSet<String>,
    shot_usage: &BTreeMap<String, Vec<String>>,
) -> Vec<FilmProjectedAssetCard> {
    let mut cards = Vec::new();
    let mut push_card = |kind: &str, item: &Value, parent_id: Option<String>| {
        let id = item.get("asset_id").or_else(|| item.get("id")).and_then(Value::as_str).unwrap_or("").trim();
        let name = item.get("name").and_then(Value::as_str).unwrap_or(id).trim();
        if id.is_empty() && name.is_empty() { return; }
        let key = if id.is_empty() { name.to_string() } else { id.to_string() };
        if !used_ids.contains(&key) { return; }
        let img = extract_card_image(item);
        let has_image = bound_ids.contains(&key);
        let is_short_film_card = item.get("short_film_card").and_then(Value::as_bool) == Some(true);
        let state_parent = item.get("state_parent_asset_id").and_then(Value::as_str).map(String::from);
        let parent_ref = parent_id.or(state_parent);
        let origin = if parent_ref.is_some() {
            "derived_variant"
        } else if has_image {
            "project_bound"
        } else if is_short_film_card {
            "pending_card"
        } else {
            "project_pending"
        };
        let prompt = item.get("primary_sheet_prompt")
            .or_else(|| item.get("four_view_prompt"))
            .or_else(|| item.get("image_generation_prompt"))
            .or_else(|| item.get("prompt"))
            .and_then(Value::as_str).unwrap_or("").trim().to_string();
        cards.push(FilmProjectedAssetCard {
            id: key.clone(),
            name: name.to_string(),
            kind: kind.to_string(),
            origin: origin.to_string(),
            has_image,
            image_rel_path: if has_image { img } else { None },
            parent_asset_id: parent_ref,
            prompt,
            used_in_shots: shot_usage.get(&key).cloned().unwrap_or_default(),
        });
    };
    for (field, kind, var_field) in [
        ("character_sheets", "character", "outfit_variants"),
        ("scene_sheets", "scene", "state_variants"),
        ("prop_sheets", "prop", "state_variants"),
    ] {
        for item in styled.get(field).and_then(Value::as_array).into_iter().flatten() {
            let pid = item.get("asset_id").or_else(|| item.get("id")).and_then(Value::as_str).map(String::from);
            push_card(kind, item, None);
            for var in item.get(var_field).and_then(Value::as_array).into_iter().flatten() {
                push_card(kind, var, pid.clone());
            }
        }
    }
    cards
}

/// 纯只读构建短片投影视图（两层降级保护：无分镜或校验失败均返回清晰状态和原始镜数）。
pub fn build_film_projection_view(root: &Path, input: &FilmProjectionInput) -> AppResult<FilmProjectionView> {
    let dir = resolve_project_dir(root, &input.slug, true)?;
    let dialect = clean_opt(input.dialect.as_deref(), "minimax_h3");
    let aspect = clean_opt(input.aspect.as_deref(), "16:9");
    let resolution = clean_opt(input.resolution.as_deref(), default_res_for(&dialect));
    let include_prompts = input.include_prompts.unwrap_or(true);

    let prod = get_film_production_state(root, &input.slug)?;
    let comm = read_latest_commission_strict(&dir)?;
    let comm_rev = comm.as_ref().map(|c| c.revision);
    let script = prod.active_script.as_ref();
    let board = prod.active_storyboard.as_ref();
    let stale = prod.staleness.brief_outdated
        || prod.staleness.selection_missing_or_revoked
        || prod.staleness.selection_stale_for_commission
        || prod.staleness.script_stale_for_selection
        || prod.staleness.storyboard_stale_for_script;

    let stamp = FilmSourceStamp {
        commission_rev: comm_rev,
        script_rev: script.map(|s| s.script_rev),
        script_sha: script.map(|s| s.content_sha256.clone()),
        storyboard_rev: board.map(|b| b.storyboard_rev),
        storyboard_sha: board.map(|b| b.content_sha256.clone()),
        stale,
        staleness_reasons: prod.staleness.reasons.clone(),
    };
    let mut counts = FilmProjectionCounts {
        shot_count: board.map_or(0, |b| b.shots.len()),
        target_sec: board.and_then(|b| b.shots.last()).map_or(0.0, |s| s.end_sec),
        ..Default::default()
    };
    let empty_style = FilmStyleSummary { anchor: String::new(), source: "none".into(), locked: false };
    let mut diagnostics = prod.staleness.reasons.clone();

    if !prod.enabled || comm_rev.is_none() {
        return Ok(FilmProjectionView {
            slug: input.slug.clone(), status: "not_enabled".into(), source_stamp: stamp, plan_hash: None,
            dialect, aspect, resolution, style: empty_style, asset_cards: vec![], tasks: vec![], counts, diagnostics,
        });
    }
    let (Some(sc), Some(sb)) = (script, board) else {
        let status = if script.is_none() { "no_script" } else { "no_storyboard" };
        return Ok(FilmProjectionView {
            slug: input.slug.clone(), status: status.into(), source_stamp: stamp, plan_hash: None,
            dialect, aspect, resolution, style: empty_style, asset_cards: vec![], tasks: vec![], counts, diagnostics,
        });
    };

    let use_assets = input.assets.unwrap_or(true);
    let delivery_input = FilmDeliveryInput {
        slug: input.slug.clone(),
        commission_rev: comm_rev.unwrap(),
        script_rev: sc.script_rev,
        script_sha: sc.content_sha256.clone(),
        storyboard_rev: Some(sb.storyboard_rev),
        storyboard_sha: Some(sb.content_sha256.clone()),
        format: "canvas".into(),
        aspect: aspect.clone(),
        dialect: dialect.clone(),
        assets: use_assets,
        voices: use_assets && input.voices.unwrap_or(true),
        music: input.music.unwrap_or(true),
        adapt: false,
        options: FilmOptions {
            visual_style: input.visual_style.clone().unwrap_or_default(),
            resolution: resolution.clone(),
            local_sound: false,
            expected_plan_hash: None,
        },
    };

    let material = match film_delivery::prepare(root, &delivery_input) {
        Ok(m) => m,
        Err(err) => {
            diagnostics.push(err.message);
            return Ok(FilmProjectionView {
                slug: input.slug.clone(), status: "needs_fix".into(), source_stamp: stamp, plan_hash: None,
                dialect, aspect, resolution, style: empty_style, asset_cards: vec![], tasks: vec![], counts, diagnostics,
            });
        }
    };

    let preview = material.preview(&delivery_input)?;
    let blocks = material.pack["episodes"][0]["video_15s_blocks"].as_array().cloned().unwrap_or_default();
    let mut shot_usage: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut used_ids: HashSet<String> = HashSet::new();
    for b in &blocks {
        for cam in b["camera_shots"].as_array().into_iter().flatten() {
            let sid = cam["id"].as_str().unwrap_or("").trim();
            for tag in cam["visual_tags"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                if let Some((id, _)) = tag.strip_prefix("@drama{").and_then(|s| s.split_once(':')) {
                    used_ids.insert(id.to_string());
                    if !sid.is_empty() {
                        let entry = shot_usage.entry(id.to_string()).or_default();
                        if !entry.iter().any(|x| x == sid) { entry.push(sid.to_string()); }
                    }
                }
            }
        }
        for tag in b["referenced_assets"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            if !tag.contains("#voice/") {
                if let Some((id, _)) = tag.strip_prefix("@drama{").and_then(|s| s.split_once(':')) {
                    used_ids.insert(id.to_string());
                }
            }
        }
    }

    let bound_ids: HashSet<String> = material.assets.as_ref().map(|a| {
        a.flat_transfer_assets.iter()
            .filter(|c| c.pointer("/referenceImages/0/imageUrl").and_then(Value::as_str).is_some())
            .filter_map(|c| c["id"].as_str().map(String::from))
            .collect()
    }).unwrap_or_default();

    let asset_cards = collect_asset_cards(&material.styled, &bound_ids, &used_ids, &shot_usage);
    let voices_arr = material.voices.get("characters").and_then(Value::as_array).cloned().unwrap_or_default();
    counts.task_count = blocks.len();
    counts.requested_sec = preview.requested_sec;
    counts.card_count = preview.card_count;
    counts.caption_count = preview.caption_count;
    counts.character_count = asset_cards.iter().filter(|c| c.kind == "character").count();
    counts.scene_count = asset_cards.iter().filter(|c| c.kind == "scene").count();
    counts.prop_count = asset_cards.iter().filter(|c| c.kind == "prop").count();
    counts.bound_image_count = asset_cards.iter().filter(|c| c.has_image).count();
    counts.pending_image_count = asset_cards.iter().filter(|c| !c.has_image).count();
    counts.voice_count = voices_arr.len();
    counts.locked_voice_count = voices_arr.iter().filter(|v| v.pointer("/local_reference_audio/rel_path").and_then(Value::as_str).is_some()).count();

    let mut tasks = Vec::with_capacity(blocks.len());
    for (idx, b) in blocks.iter().enumerate() {
        let r = preview.references.get(idx);
        let prompt_str = b["prompt"].as_str().unwrap_or("").to_string();
        tasks.push(FilmProjectedTask {
            block_index: idx + 1,
            shots: r.map(|x| x.shots.clone()).unwrap_or_default(),
            time_range: b["time_range"].as_str().unwrap_or("").to_string(),
            target_sec: b["target_duration_sec"].as_f64().unwrap_or(0.0),
            requested_sec: b["generation_duration_sec"].as_u64().unwrap_or(0),
            trim_policy: b.pointer("/trim_hint/policy").and_then(Value::as_str).unwrap_or("keep_full").to_string(),
            images: r.map(|x| x.images.clone()).unwrap_or_default(),
            pending_images: r.map(|x| x.pending_images.clone()).unwrap_or_default(),
            audio: r.map(|x| x.audio.clone()).unwrap_or_default(),
            audio_ms: r.map_or(0, |x| x.audio_ms),
            text_only: r.map(|x| x.text_only.clone()).unwrap_or_default(),
            prompt_stage: "draft_local".into(),
            prompt: include_prompts.then_some(prompt_str),
        });
    }
    diagnostics.extend(material.warnings);
    diagnostics.extend(preview.warnings);

    let style = FilmStyleSummary {
        anchor: material.styled["visual_style_anchor"].as_str().unwrap_or("").to_string(),
        source: material.styled["visual_style_source"].as_str().unwrap_or("none").to_string(),
        locked: material.styled["visual_style_locked"].as_bool().unwrap_or(false),
    };
    Ok(FilmProjectionView {
        slug: input.slug.clone(),
        status: "ready".into(),
        source_stamp: stamp,
        plan_hash: Some(preview.plan_hash),
        dialect,
        aspect,
        resolution: preview.resolution,
        style,
        asset_cards,
        tasks,
        counts,
        diagnostics,
    })
}
