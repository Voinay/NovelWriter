//! AI-Canvas 预连线画布节点构造器 —— 1:1 对齐 `AI-Canvas-tauri` 节点 Schema。
//!
//! 严格对齐 `source-text`、`ai-shotlist`、`ai-video`、`ai-image`、`ai-audio` 五类节点必填字段：
//! 1. `source-text` 使用 `data.output` 与 `role: "source"`；
//! 2. `ai-shotlist` 挂载 `shotlistRows`、`shotlistColumns` 与 `shotlistScriptSource`；
//! 3. `ai-video` 挂载 `seedanceRatio`、`seedanceDuration` 与 `shotlistProductionSource` 自动回填分镜表。

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::files::archive_shotlist::{build_ai_canvas_shotlist_row, resolve_block_export_info};
use crate::files::archive_video_refs::enrich_video_block_prompt;

fn default_true() -> bool { true }

/// AI-Canvas 专区导出可调选项。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AiCanvasExportOptions {
    /// 另存一份可原位打开的独立工程，默认只生成跨设备归档。
    pub native_project: bool,
    pub post_mode: super::post::Mode,
    pub post_episode: u32,
    pub bgm_direction_choice: String,
    pub video_aspect_ratio: String,
    pub include_local_voice_clips: bool,
    #[serde(default = "default_true")]
    pub include_illustrated_audiobook: bool,
    /// 可选：指定导出给 AI-Canvas 视频节点的提示词模型版本（空/`active` 沿用默认主稿，或 `happywan` / `minimax_h3` / `seedance_2_0` / `seedance_2_5`）。
    #[serde(default)]
    pub target_video_prompt_dialect: String,
}

impl Default for AiCanvasExportOptions {
    fn default() -> Self {
        Self {
            native_project: false,
            post_mode: super::post::Mode::Off, post_episode: 1,
            bgm_direction_choice: "AB".into(),
            video_aspect_ratio: "9:16".into(),
            include_local_voice_clips: true,
            include_illustrated_audiobook: true,
            target_video_prompt_dialect: String::new(),
        }
    }
}

/// 构造总剧集定妆主画布（8 列整齐矩阵排布，避免百件道具横向拉太长）。
pub fn build_master_setup_canvas(styled_assets: &Value) -> (Vec<Value>, Vec<Value>) {
    let mut nodes = Vec::new();
    let edges = Vec::new();
    let mut disp_id = 10u32;
    let mut cursor_y = 80i32;

    let groups = [
        ("character_sheets", "character", "4:5", "primary_sheet_prompt", 320, 400),
        ("scene_sheets", "scene", "16:9", "four_view_prompt", 360, 240),
        ("prop_sheets", "prop", "1:1", "image_generation_prompt", 280, 280),
    ];

    for (json_key, kind, default_ratio, prompt_key, nw, nh) in groups {
        if let Some(items) = styled_assets.get(json_key).and_then(Value::as_array) {
            if items.is_empty() {
                continue;
            }
            for (idx, item) in items.iter().enumerate() {
                let id = item.get("asset_id").and_then(Value::as_str).unwrap_or("asset");
                let name = item.get("name").and_then(Value::as_str).unwrap_or("资产");
                let prompt = item
                    .get(prompt_key)
                    .or_else(|| item.get("prompt"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let ratio = item.get("aspect_ratio").and_then(Value::as_str).unwrap_or(default_ratio);
                let col = (idx % 8) as i32;
                let row = (idx / 8) as i32;
                nodes.push(json!({
                    "id": format!("node-master-{kind}-{:03}", idx + 1),
                    "type": "ai-image",
                    "position": { "x": 80 + col * 390, "y": cursor_y + row * (nh + 70) },
                    "data": {
                        "type": "ai-image",
                        "displayId": disp_id,
                        "label": format!("【定妆】{name}"),
                        "role": "generator",
                        "status": "idle",
                        "dramaAssetId": id,
                        "dramaAssetKind": kind,
                        "aspectRatio": ratio,
                        "imageSize": "2K",
                        "prompt": prompt,
                        "nodeWidth": nw,
                        "nodeHeight": nh
                    }
                }));
                disp_id += 1;
            }
            let total_rows = items.len().div_ceil(8) as i32;
            cursor_y += total_rows * (nh + 70) + 100;
        }
    }
    (nodes, edges)
}

/// 构造单集一键开拍预连线画布（`source-text` -> `ai-shotlist` -> `ai-video` + `ai-audio`）。
pub fn build_episode_canvas(
    ep: &Value,
    ep_id: &str,
    music_pack: Option<&Value>,
    drama_lib: &Value,
    styled: &Value,
    ep_num: u32,
    opts: &AiCanvasExportOptions,
) -> (Vec<Value>, Vec<Value>, Vec<Value>) {
    let mut nodes = Vec::new();
    let mut edges = Vec::new();
    let mut groups = Vec::new();

    let ep_title = ep.get("title").and_then(Value::as_str).unwrap_or("本集剧本");
    let script = ep.get("episode_script").and_then(Value::as_str).unwrap_or("");
    let src_nid = format!("node-{ep_id}-script-src");
    let shotlist_nid = format!("node-{ep_id}-shotlist");

    nodes.push(json!({
        "id": src_nid,
        "type": "source-text",
        "position": { "x": 80, "y": 80 },
        "data": {
            "type": "source-text",
            "displayId": 1,
            "label": format!("第{ep_num}集《{ep_title}》剧本快照"),
            "role": "source",
            "output": script,
            "status": "success",
            "nodeWidth": 340,
            "nodeHeight": 360
        }
    }));

    let ep_model = ep.get("target_video_model").and_then(Value::as_str).unwrap_or("minimax_h3");
    let ep_locked = ep.get("director_version").and_then(Value::as_str).is_some_and(|s| !s.trim().is_empty());
    let blocks = ep.get("video_15s_blocks").and_then(Value::as_array).cloned().unwrap_or_default();
    let resolved_blocks: Vec<(String, crate::drama::video_prompt_adapter::VideoModelSpec, Option<String>)> = blocks
        .iter()
        .map(|b| {
            let (raw_p, spec, unadapted) = resolve_block_export_info(b, ep_model, &opts.target_video_prompt_dialect);
            // 短片的镜头清单已经按实际媒介和预算核定，不能由台词或环境声二次推导。
            let enriched = if ep_locked || b["reference_policy"] == "film_planned_v1" { raw_p } else { enrich_video_block_prompt(&raw_p, b, drama_lib, styled, spec) };
            (enriched, spec, unadapted)
        })
        .collect();
    let shot_rows: Vec<Value> = blocks
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let mut row = build_ai_canvas_shotlist_row(ep_num, i, b, &resolved_blocks[i].0, resolved_blocks[i].1);
            if let Some(ref req) = resolved_blocks[i].2 {
                let prev = row["note"].as_str().unwrap_or("");
                row["note"] = json!(format!("[待适配目标方言:{req} · 编辑稿] {prev}"));
            }
            row
        })
        .collect();

    nodes.push(json!({
        "id": shotlist_nid,
        "type": "ai-shotlist",
        "position": { "x": 480, "y": 80 },
        "data": {
            "type": "ai-shotlist",
            "displayId": 2,
            "label": format!("第{ep_num}集《{ep_title}》分镜表"),
            "role": "generator",
            "status": "success",
            "prompt": format!("改编自@{src_nid}的多切分镜表"),
            "shotlistRows": shot_rows,
            "shotlistColumns": [
                "shotNo", "frame", "video", "shotSize", "camera",
                "content", "dialogue", "audio", "transition", "duration", "note"
            ],
            "shotlistScriptSource": { "episodeId": ep_id, "nodeId": src_nid },
            "nodeWidth": 1880,
            "nodeHeight": 580
        }
    }));
    edges.push(json!({
        "id": format!("edge-{ep_id}-src-to-shotlist"),
        "source": src_nid,
        "target": shotlist_nid,
        "sourceHandle": "right",
        "targetHandle": "left"
    }));

    let mut disp_id = 10u32;
    for (idx, b) in blocks.iter().enumerate() {
        let shot_no = idx + 1;
        let grp_id = format!("group-{ep_id}-sh{shot_no:02}");
        let cmode = b.get("continuity_mode").and_then(Value::as_str).unwrap_or("independent");
        let rkey = b.get("relay_from_block_key").and_then(Value::as_str).unwrap_or("");
        let ntime = b.get("narrative_time").and_then(Value::as_str).unwrap_or("sequential");
        let mut badge = String::new();
        if cmode == "continue_tail" && !rkey.is_empty() {
            let snum = rkey.rsplit('-').next().and_then(|s| s.parse::<u64>().ok()).map(|n| format!("S{n:02}")).unwrap_or_else(|| rkey.to_string());
            badge.push_str(&format!(" [接力←{snum}]"));
        }
        if ntime == "simultaneous" { badge.push_str(" [平行]"); }
        let grp_label = format!("SH{shot_no:02} · EP{ep_num:02}·第{shot_no}段{badge}");
        let vid_nid = format!("node-{ep_id}-video-{shot_no:02}");
        let row_id = format!("shot-ep{ep_num:02}-{shot_no:02}");
        let dur = b.get("generation_duration_sec").or_else(|| b.get("duration_sec")).and_then(Value::as_u64).unwrap_or(15);
        let ratio = b.get("aspect_ratio").and_then(Value::as_str).unwrap_or(&opts.video_aspect_ratio);
        let (ref v_prompt, model_spec, ref unadapted_dialect) = resolved_blocks[idx];
        // xyflow 要求 group 节点必须排在子节点之前；标准 SHxx 分组框可让 AI Canvas 逐镜工作台开箱即亮
        nodes.push(json!({
            "id": grp_id, "type": "group", "position": { "x": 80 + (idx as i32) * 430, "y": 740 },
            "style": { "width": 396, "height": 500 },
            "data": { "type": "comment", "label": grp_label, "groupId": grp_id, "color": "#6366f1" }
        }));
        groups.push(json!({ "id": grp_id, "name": grp_label, "nodeIds": [vid_nid], "color": "#6366f1" }));
        if let Some(ref missing_dialect) = unadapted_dialect {
            // 缺目标方言时绝不导出 ai-video 生成节点，仅导出可编辑的非生成 source-text 文本稿节点。
            nodes.push(json!({
                "id": vid_nid, "type": "source-text", "parentId": grp_id, "position": { "x": 28, "y": 56 },
                "data": {
                    "type": "source-text", "displayId": disp_id, "role": "source", "status": "success",
                    "label": format!("EP{ep_num:02}·第{shot_no}段 [待适配:{missing_dialect} · 仅文本编辑稿]"),
                    "output": format!("[待适配目标方言:{missing_dialect} · 非可执行生成节点]\n{v_prompt}"),
                    "nodeWidth": 340, "nodeHeight": 420
                }
            }));
        } else {
            nodes.push(json!({
                "id": vid_nid, "type": "ai-video", "parentId": grp_id, "position": { "x": 28, "y": 56 },
                "data": {
                    "type": "ai-video", "displayId": disp_id, "role": "generator", "status": "idle",
                    "label": format!("EP{ep_num:02}·第{shot_no}段 [{}·{dur}s]", model_spec.display_name),
                    "prompt": v_prompt, "seedanceRatio": ratio, "seedanceResolution": model_spec.default_resolution,
                    "seedanceDuration": dur, "generateAudio": true,
                    "shotlistProductionSource": { "nodeId": shotlist_nid, "rowId": row_id, "kind": "video", "durationSync": "auto" },
                    "nodeWidth": 340, "nodeHeight": 420
                }
            }));
        }
        edges.push(json!({
            "id": format!("edge-{ep_id}-shot-to-vid-{shot_no:02}"),
            "source": shotlist_nid,
            "target": vid_nid,
            "sourceHandle": "right",
            "targetHandle": "left"
        }));
        disp_id += 1;
    }

    if let Some(dirs) = music_pack.and_then(|m| m.get("directions")).and_then(Value::as_array) {
        let mut mounted = 0i32;
        for dir in dirs {
            let dir_id = dir.get("direction_id").and_then(Value::as_str).unwrap_or("A");
            if opts.bgm_direction_choice != "AB" && opts.bgm_direction_choice != dir_id {
                continue;
            }
            let dir_name = dir.get("direction_name").and_then(Value::as_str).unwrap_or("原创配乐");
            let style_prompt = dir
                .pointer("/pure_instrumental_beds/0/suno_api/payload/style")
                .or_else(|| dir.pointer("/pure_instrumental_beds/0/minimax_music_api/payload/prompt"))
                .and_then(Value::as_str)
                .unwrap_or("Cinematic instrumental background score, 108 BPM");
            nodes.push(json!({
                "id": format!("node-{ep_id}-bgm-{}", dir_id.to_ascii_lowercase()),
                "type": "ai-audio",
                "position": { "x": 80 + mounted * 390, "y": 1310 },
                "data": {
                    "type": "ai-audio",
                    "displayId": disp_id,
                    "label": format!("[可选BGM方向{dir_id}] {dir_name}"),
                    "role": "generator",
                    "status": "idle",
                    "audioPurpose": "music",
                    "model": "music",
                    "provider": "libapi",
                    "musicTitle": format!("EP{ep_num:02}_{dir_name}"),
                    "musicLyrics": "[Intro]\n##\n[Main Theme]\n##\n[Outro]",
                    "musicBpm": 108,
                    "musicDuration": 45,
                    "autoGenerateLyrics": false,
                    "prompt": style_prompt,
                    "mode": "instrumental",
                    "version": "chirp-v6",
                    "nodeWidth": 340,
                    "nodeHeight": 230
                }
            }));
            disp_id += 1;
            mounted += 1;
        }
    }

    if let Some(cues) = ep.pointer("/bgm_cue_sheet/cues").and_then(Value::as_array) {
        let mut lines = vec![format!("【EP{ep_num:03} 后期配乐时间点建议单（松耦合参考，随时可替换音乐）】")];
        for c in cues {
            let tr = c.get("time_range").and_then(Value::as_str).unwrap_or("");
            let bid = c.get("block_id").and_then(Value::as_str).unwrap_or("");
            let act = c.get("action").and_then(Value::as_str).unwrap_or("");
            let quote = c.get("anchor_quote").and_then(Value::as_str).unwrap_or("");
            lines.push(format!("• {tr} [{bid}] {act} —— 对位：{quote}"));
        }
        nodes.push(json!({
            "id": format!("node-{ep_id}-bgm-cuesheet"),
            "type": "source-text",
            "position": { "x": 920, "y": 1310 },
            "data": {
                "type": "source-text",
                "displayId": disp_id,
                "label": format!("EP{ep_num:03} 后期配乐卡点建议单"),
                "role": "source",
                "output": lines.join("\n"),
                "status": "success",
                "nodeWidth": 460,
                "nodeHeight": 260
            }
        }));
    }

    (nodes, edges, groups)
}
