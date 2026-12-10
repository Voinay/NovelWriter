//! AI-Canvas `ai-shotlist` 分镜表行与目标模型提示词版本解析器。
//!
//! 从每段 15s 电影分镜提示词中确定性抽取真实景别链、运镜链、多切画面细节（含 `@drama` 资产胶囊）、
//! 带口音/语气括号的台词、真实物理声场与本段资产备注，彻底告别「全中景/全运动跟拍/20字梗概」占位表。

use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashSet;

use crate::drama::video_prompt_adapter::{resolve_video_model_spec, VideoModelSpec};

/// 收集单集 `present_asset_ids` 与全部视频分镜块中引用的 `@drama` 视觉资产 ID（避免单集 `assetRoster` 漏掉简称主角与道具）。
pub fn collect_episode_explicit_asset_ids(ep: &Value, drama_re: &Regex) -> HashSet<String> {
    let mut ids: HashSet<String> = ep
        .get("present_asset_ids")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
        .unwrap_or_default();
    for blk in ep.get("video_15s_blocks").and_then(Value::as_array).into_iter().flatten() {
        for tok in blk.get("referenced_assets").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
            if let Some(id) = tok.strip_prefix("@drama{").and_then(|s| s.split([':', '#']).next()).filter(|s| !s.is_empty()) {
                ids.insert(id.to_string());
            }
        }
        if let Some(p) = blk.get("prompt").and_then(Value::as_str) {
            for caps in drama_re.captures_iter(p) {
                if let Some(id) = caps.get(1).map(|m| m.as_str()).and_then(|s| s.split('#').next()).filter(|s| !s.is_empty()) {
                    ids.insert(id.to_string());
                }
            }
        }
    }
    ids
}

/// 按用户导出选项从 `video_15s_blocks[i]` 解析目标模型提示词与对应规格（缺省回退默认主稿）。
pub fn resolve_block_prompt_for_export(
    block: &Value,
    ep_default_model: &str,
    requested_dialect: &str,
) -> (String, VideoModelSpec) {
    let req = requested_dialect.trim();
    if !req.is_empty() && req != "active" && req != "default" {
        if let Some(vp) = block
            .pointer(&format!("/prompt_variants/{req}"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return (vp.to_string(), resolve_video_model_spec(req));
        }
    }
    let active_model = block
        .get("prompt_dialect")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(ep_default_model);
    let raw = block
        .get("prompt")
        .or_else(|| block.get("video_prompt_15s"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    (raw, resolve_video_model_spec(active_model))
}

fn extract_ordered_labels(text: &str, patterns: &[(&str, &str)], max_items: usize) -> Vec<String> {
    let low = text.to_ascii_lowercase();
    let mut hits: Vec<(usize, &str)> = Vec::new();
    for &(needle, label) in patterns {
        let mut search_from = 0usize;
        while let Some(rel) = low[search_from..].find(needle) {
            let pos = search_from + rel;
            hits.push((pos, label));
            search_from = pos + needle.len();
            if hits.len() >= 24 {
                break;
            }
        }
    }
    hits.sort_by_key(|(pos, _)| *pos);
    let mut out: Vec<String> = Vec::new();
    for (_, label) in hits {
        if out.last().map(String::as_str) != Some(label) && !out.iter().any(|x| x == label) {
            out.push(label.to_string());
            if out.len() >= max_items {
                break;
            }
        }
    }
    out
}

fn infer_shot_size(prompt: &str) -> String {
    const PATTERNS: &[(&str, &str)] = &[
        ("大特写", "大特写"), ("extreme close-up", "大特写"), ("macro close-up", "大特写"),
        ("特写", "特写"), ("close-up", "特写"), ("closeup", "特写"),
        ("中近景", "中近景"), ("medium close-up", "中近景"),
        ("近景", "近景"), ("close view", "近景"), ("close shot", "近景"),
        ("过肩", "过肩"), ("over-the-shoulder", "过肩"), ("ots ", "过肩"),
        ("中景", "中景"), ("medium shot", "中景"), ("mid-shot", "中景"),
        ("全景", "全景"), ("wide shot", "全景"), ("full shot", "全景"), ("establishing", "全景"),
        ("远景", "远景"), ("long shot", "远景"),
    ];
    let labels = extract_ordered_labels(prompt, PATTERNS, 3);
    if labels.is_empty() { "中景".into() } else { labels.join(" → ") }
}

fn infer_camera_move(prompt: &str) -> String {
    const PATTERNS: &[(&str, &str)] = &[
        ("固定机位", "固定"), ("固定镜头", "固定"), ("固定", "固定"), ("static", "固定"), ("locked", "固定"),
        ("缓推", "缓推"), ("慢推", "缓推"), ("slow push", "缓推"), ("dolly in", "推镜"), ("推近", "推镜"), ("push-in", "推镜"), ("push in", "推镜"),
        ("拉远", "拉镜"), ("拉镜", "拉镜"), ("pull back", "拉镜"), ("pull-out", "拉镜"),
        ("上摇", "上摇"), ("tilt up", "上摇"), ("rising", "上摇"),
        ("下摇", "下摇"), ("tilt down", "下摇"),
        ("横摇", "横摇"), ("pan ", "横摇"), ("panning", "横摇"),
        ("手持", "手持"), ("handheld", "手持"),
        ("跟拍", "跟拍"), ("tracking", "跟拍"), ("follow", "跟拍"),
        ("环绕", "环绕"), ("orbit", "环绕"),
        ("俯拍", "俯拍"), ("high-angle", "俯拍"), ("top-down", "俯拍"),
        ("仰拍", "仰拍"), ("low-angle", "仰拍"),
    ];
    let labels = extract_ordered_labels(prompt, PATTERNS, 3);
    if labels.is_empty() { "固定/自然切镜".into() } else { labels.join(" → ") }
}

fn extract_soundscape(prompt: &str) -> String {
    for line in prompt.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("overall_soundscape:") {
            let cleaned = rest.trim().trim_end_matches("No subtitles, no watermark.").trim();
            if !cleaned.is_empty() {
                return cleaned.chars().take(160).collect();
            }
        }
        for prefix in ["【声音】", "声音与约束：", "声音：", "音效："] {
            if let Some(idx) = t.find(prefix) {
                let rest = t[idx + prefix.len()..].trim();
                if !rest.is_empty() {
                    return rest.chars().take(160).collect();
                }
            }
        }
    }
    if prompt.contains("无配乐") || prompt.contains("无BGM") || prompt.contains("non_diegetic_music: N/A") {
        "无配乐；同期人声与真实环境声".into()
    } else {
        "同期人声、真实环境声与克制配乐".into()
    }
}

fn pick_readable_shot_body(block: &Value, active_prompt: &str) -> String {
    // 若当前视频节点是英文 H3，优先挑已编译的中文变体展示在分镜表里；否则从 H3 提取 detailed_description
    let prefer_cn = active_prompt.contains("detailed_description:")
        && ["happywan", "seedance_2_5", "seedance_2_0"].iter().find_map(|k| {
            block.pointer(&format!("/prompt_variants/{k}")).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
        }).is_some();
    if prefer_cn {
        for k in ["happywan", "seedance_2_5", "seedance_2_0"] {
            if let Some(s) = block.pointer(&format!("/prompt_variants/{k}")).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
                return s.chars().take(650).collect();
            }
        }
    }
    if let Some(idx) = active_prompt.find("detailed_description:") {
        let rest = active_prompt[idx + "detailed_description:".len()..].trim();
        let cut = rest.find("\noverall_soundscape:").or_else(|| rest.find("\nnon_diegetic_music:")).unwrap_or(rest.len());
        let body = rest[..cut].trim();
        if !body.is_empty() {
            return body.chars().take(650).collect();
        }
    }
    active_prompt.trim().chars().take(650).collect()
}

/// 构造一条信息饱满、真实还原多切机位与资产绑定的 AI-Canvas `shotlistRows` 行记录。
pub fn build_ai_canvas_shotlist_row(
    ep_num: u32,
    idx: usize,
    block: &Value,
    enriched_prompt: &str,
    model_spec: VideoModelSpec,
) -> Value {
    let row_id = format!("shot-ep{ep_num:02}-{:02}", idx + 1);
    let dur = block.get("duration_sec").and_then(Value::as_u64).unwrap_or(15);
    let time_range = block.get("time_range").and_then(Value::as_str).unwrap_or("");
    let summary = block.get("beat_summary").or_else(|| block.get("summary")).and_then(Value::as_str).unwrap_or("").trim();
    let drama_re = Regex::new(r"@drama\{[^}]+\}").unwrap();
    let mut asset_tags: Vec<String> = Vec::new();
    for m in drama_re.find_iter(enriched_prompt) {
        let tok = m.as_str().to_string();
        if !tok.contains("#voice/") && !asset_tags.contains(&tok) {
            asset_tags.push(tok);
        }
    }

    let detail_body = pick_readable_shot_body(block, enriched_prompt);
    let asset_line = if !asset_tags.is_empty() && !detail_body.contains("@drama{") {
        format!("参考素材：{}", asset_tags.join(" "))
    } else {
        String::new()
    };
    let mut content_parts: Vec<String> = Vec::new();
    if !summary.is_empty() { content_parts.push(format!("【{summary}】")); }
    if !asset_line.is_empty() { content_parts.push(asset_line); }
    if !detail_body.is_empty() && detail_body != summary { content_parts.push(detail_body); }
    let content = content_parts.join("\n");

    let dialogue = block
        .get("dialogue_lines")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|d| {
                    let spk = d.get("speaker")?.as_str()?.trim();
                    let ln = d.get("line")?.as_str()?.trim();
                    if spk.is_empty() && ln.is_empty() { return None; }
                    let vb = d.get("vocal_bracket").and_then(Value::as_str).unwrap_or("").trim();
                    Some(if vb.is_empty() { format!("{spk}：{ln}") } else { format!("{spk}（{vb}）：{ln}") })
                })
                .collect::<Vec<_>>()
                .join("\n")
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "（无台词 / 纯动作与环境声）".into());

    let range_prefix = if time_range.is_empty() { format!("{dur}s") } else { time_range.to_string() };
    let note = if asset_tags.is_empty() {
        format!("{range_prefix} · {}", model_spec.display_name)
    } else {
        format!("{range_prefix} · {} · {}", model_spec.display_name, asset_tags.join(" "))
    };

    json!({
        "id": row_id,
        "shotNo": (idx + 1).to_string(),
        "frame": Value::Null,
        "shotSize": infer_shot_size(enriched_prompt),
        "camera": infer_camera_move(enriched_prompt),
        "content": content,
        "dialogue": dialogue,
        "audio": extract_soundscape(enriched_prompt),
        "transition": "切",
        "duration": dur,
        "note": note
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_shotlist_row_extracts_real_shots_soundscape_dialogue_and_dialect_override() {
        let blk = json!({
            "duration_sec": 15,
            "time_range": "0-15s",
            "beat_summary": "铜环险伤记录员，薇薇安压回。",
            "prompt_dialect": "minimax_h3",
            "prompt": "subject_definitions: <Subject 1> is @drama{char-001:薇薇安}.\ndetailed_description: [Shot 1] vertical medium shot: S1 moves. [Shot 2] close-up rising to S1.\noverall_soundscape: Leather impact, copper rattle.",
            "prompt_variants": {
                "happywan": "0-5秒中景固定，@drama{char-001:薇薇安}抬手压住铜环；5-15秒缓推至特写。声音：皮革闷响，无配乐。"
            },
            "dialogue_lines": [{"speaker": "薇薇安", "vocal_bracket": "平静利落", "line": "环松了。"}]
        });
        let (p_hw, spec_hw) = resolve_block_prompt_for_export(&blk, "minimax_h3", "happywan");
        assert_eq!(spec_hw.id, "happywan");
        assert!(p_hw.contains("0-5秒中景固定"));

        let row = build_ai_canvas_shotlist_row(1, 0, &blk, &p_hw, spec_hw);
        assert_eq!(row["shotSize"], "中景 → 特写");
        assert_eq!(row["camera"], "固定 → 缓推");
        assert!(row["content"].as_str().unwrap().contains("0-5秒中景固定"));
        assert!(row["content"].as_str().unwrap().contains("@drama{char-001:薇薇安}"));
        assert_eq!(row["dialogue"], "薇薇安（平静利落）：环松了。");
        assert!(row["audio"].as_str().unwrap().contains("皮革闷响"));
        assert!(row["note"].as_str().unwrap().contains("@drama{char-001:薇薇安}"));

        // 英文 H3 变体中 detailed_description 只有 S1，也必须把 @drama 胶囊保留进 content 供 AI-Canvas 直接绑定
        let (p_h3, spec_h3) = resolve_block_prompt_for_export(&blk, "minimax_h3", "minimax_h3");
        let row_h3 = build_ai_canvas_shotlist_row(1, 0, &blk, &p_h3, spec_h3);
        assert!(row_h3["content"].as_str().unwrap().contains("@drama{char-001:薇薇安}"));
    }
}
