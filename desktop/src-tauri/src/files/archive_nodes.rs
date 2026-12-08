//! AI-Canvas 预连线画布节点构造器 —— 1:1 对齐 `AI-Canvas-tauri` 节点 Schema。
//!
//! 严格对齐 `source-text`、`ai-shotlist`、`ai-video`、`ai-image`、`ai-audio` 五类节点必填字段：
//! 1. `source-text` 使用 `data.output` 与 `role: "source"`；
//! 2. `ai-shotlist` 挂载 `shotlistRows`、`shotlistColumns` 与 `shotlistScriptSource`；
//! 3. `ai-video` 挂载 `seedanceRatio`、`seedanceDuration` 与 `shotlistProductionSource` 自动回填分镜表。

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::drama::video_prompt_adapter::resolve_video_model_spec;
use crate::files::archive_video_refs::enrich_video_block_prompt;

fn default_true() -> bool { true }

/// AI-Canvas 专区导出可调选项。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AiCanvasExportOptions {
    pub bgm_direction_choice: String,
    pub video_aspect_ratio: String,
    pub include_local_voice_clips: bool,
    #[serde(default = "default_true")]
    pub include_illustrated_audiobook: bool,
}

impl Default for AiCanvasExportOptions {
    fn default() -> Self {
        Self {
            bgm_direction_choice: "AB".into(),
            video_aspect_ratio: "9:16".into(),
            include_local_voice_clips: true,
            include_illustrated_audiobook: true,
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

    let model_spec = resolve_video_model_spec(
        ep.get("target_video_model").and_then(Value::as_str).unwrap_or("minimax_h3"),
    );
    let blocks = ep.get("video_15s_blocks").and_then(Value::as_array).cloned().unwrap_or_default();
    let shot_rows: Vec<Value> = blocks
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let row_id = format!("shot-ep{ep_num:02}-{:02}", i + 1);
            let dur = b.get("duration_sec").and_then(Value::as_u64).unwrap_or(15);
            let summary = b.get("beat_summary").or_else(|| b.get("summary")).and_then(Value::as_str).unwrap_or("");
            let prompt = b.get("prompt").or_else(|| b.get("video_prompt_15s")).and_then(Value::as_str).unwrap_or("");
            let dlg = b
                .get("dialogue_lines")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|d| {
                            let spk = d.get("speaker")?.as_str()?;
                            let ln = d.get("line")?.as_str()?;
                            Some(format!("{spk}：{ln}"))
                        })
                        .collect::<Vec<_>>()
                        .join("\n")
                })
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "（本段按分镜提示词发声）".into());
            let audio_label = if prompt.contains("无配乐") || prompt.contains("无BGM") {
                "无配乐；同期人声与真实环境声"
            } else {
                "同期人声、真实环境声与克制配乐"
            };
            json!({
                "id": row_id,
                "shotNo": (i + 1).to_string(),
                "frame": Value::Null,
                "shotSize": "中景",
                "camera": "运动跟拍",
                "content": if summary.is_empty() { prompt } else { summary },
                "dialogue": dlg,
                "audio": audio_label,
                "transition": "切",
                "duration": dur,
                "note": format!("{}（≤{}图/≤{}音）", model_spec.display_name, model_spec.max_images, model_spec.max_audios)
            })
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
        let grp_label = format!("SH{shot_no:02} · EP{ep_num:02}·第{shot_no}段");
        let vid_nid = format!("node-{ep_id}-video-{shot_no:02}");
        let row_id = format!("shot-ep{ep_num:02}-{shot_no:02}");
        let dur = b.get("duration_sec").and_then(Value::as_u64).unwrap_or(15);
        let ratio = b.get("aspect_ratio").and_then(Value::as_str).unwrap_or(&opts.video_aspect_ratio);
        let raw_v_prompt = b.get("prompt").or_else(|| b.get("video_prompt_15s")).and_then(Value::as_str).unwrap_or("");
        let v_prompt = enrich_video_block_prompt(raw_v_prompt, b, drama_lib, styled, model_spec);
        // xyflow 要求 group 节点必须排在子节点之前；标准 SHxx 分组框可让 AI Canvas 逐镜工作台开箱即亮
        nodes.push(json!({
            "id": grp_id,
            "type": "group",
            "position": { "x": 80 + (idx as i32) * 430, "y": 740 },
            "style": { "width": 396, "height": 500 },
            "data": {
                "type": "comment",
                "label": grp_label,
                "groupId": grp_id,
                "color": "#6366f1"
            }
        }));
        groups.push(json!({
            "id": grp_id,
            "name": grp_label,
            "nodeIds": [vid_nid],
            "color": "#6366f1"
        }));
        nodes.push(json!({
            "id": vid_nid,
            "type": "ai-video",
            "parentId": grp_id,
            "position": { "x": 28, "y": 56 },
            "data": {
                "type": "ai-video",
                "displayId": disp_id,
                "label": format!("EP{ep_num:02}·第{shot_no}段 [{}·{dur}s]", model_spec.display_name),
                "role": "generator",
                "status": "idle",
                "prompt": v_prompt,
                "seedanceRatio": ratio,
                "seedanceResolution": model_spec.default_resolution,
                "seedanceDuration": dur,
                "generateAudio": true,
                "shotlistProductionSource": {
                    "nodeId": shotlist_nid,
                    "rowId": row_id,
                    "kind": "video",
                    "durationSync": "auto"
                },
                "nodeWidth": 340,
                "nodeHeight": 420
            }
        }));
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
