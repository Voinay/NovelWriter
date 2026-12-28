//! 多模型视频提示词适配规格（MiniMax H3 / Seedance 2.0 / Seedance 2.5 / Alibaba HappyWan）。
//!
//! 融合「电影小说化分镜规范（Realman 6 支柱）」与各模型原生多模态参考上限：
//! - MiniMax H3：4–15s，图 ≤ 9、音频 ≤ 3、混合总数 ≤ 12，本地交付预算 6800 字符；
//! - Seedance 2.0：4–15s，图 ≤ 9、音频 ≤ 3、混合总数 ≤ 12；
//! - Seedance 2.5：4–30s，图 ≤ 30、音频 ≤ 10、混合总数 ≤ 30；
//! - Alibaba HappyWan：2–45s 单次连贯多镜直出，图 ≤ 50、视频 ≤ 10、音频 ≤ 10、总参考 ≤ 70，支持时间戳局部精编。

use serde_json::Value;
use std::fs;
use std::path::Path;

/// 单个目标视频模型的硬性能力边界与提示词格式合同。
#[derive(Debug, Clone, Copy)]
pub struct VideoModelSpec {
    pub id: &'static str,
    pub display_name: &'static str,
    pub min_sec: u32,
    pub max_sec: u32,
    pub max_images: usize,
    pub max_audios: usize,
    pub max_total_refs: usize,
    pub max_prompt_chars: usize,
    pub default_resolution: &'static str,
}

/// 根据配置 ID 解析目标视频模型规格（未知值安全回落到 `minimax_h3`）。
pub fn resolve_video_model_spec(raw: &str) -> VideoModelSpec {
    match raw.trim().to_ascii_lowercase().as_str() {
        "seedance_2_0" | "seedance-2.0" | "seedance20" => VideoModelSpec {
            id: "seedance_2_0", display_name: "Seedance 2.0", min_sec: 4, max_sec: 15,
            max_images: 9, max_audios: 3, max_total_refs: 12, max_prompt_chars: 7000, default_resolution: "1080p",
        },
        "seedance_2_5" | "seedance-2.5" | "seedance25" => VideoModelSpec {
            id: "seedance_2_5", display_name: "Seedance 2.5", min_sec: 4, max_sec: 30,
            max_images: 30, max_audios: 10, max_total_refs: 30, max_prompt_chars: 16000, default_resolution: "1080p",
        },
        "happywan" | "happy-wan" | "alibaba/happy-wan" | "happywan-prime" => VideoModelSpec {
            id: "happywan", display_name: "Alibaba HappyWan", min_sec: 2, max_sec: 45,
            max_images: 50, max_audios: 10, max_total_refs: 70, max_prompt_chars: 20000, default_resolution: "1080p",
        },
        _ => VideoModelSpec {
            id: "minimax_h3", display_name: "MiniMax H3", min_sec: 4, max_sec: 15,
            max_images: 9, max_audios: 3, max_total_refs: 12, max_prompt_chars: 6800, default_resolution: "2K",
        },
    }
}

use crate::drama::video_prompt_dialects::{build_dialect_prompt_directive, sanitize_dialect_prompt};

/// 生成注入给编译 LLM 的目标视频模型原生方言指令（融合 `@drama` 多模态锚点与 9:16/16:9 导演调度）。
pub fn build_video_model_prompt_directive(
    spec: VideoModelSpec,
    blk_sec: u32,
    aspect_ratio: &str,
    no_sub_no_bgm_lock: bool,
    dialogue_mode: &str,
) -> String {
    build_dialect_prompt_directive(spec, blk_sec, aspect_ratio, no_sub_no_bgm_lock, dialogue_mode)
}

/// 按本章字数与时长模式生成弹性/固定分块指导（`target_episode_sec == 0` 表示按戏量弹性出块）。
pub fn build_episode_pacing_directive(
    target_episode_sec: u32,
    blk_sec: u32,
    aspect_ratio: &str,
    chapter_chars: usize,
) -> String {
    if target_episode_sec == 0 {
        let (min_sec, max_sec) = if chapter_chars < 1500 {
            (60u32, 120u32)
        } else if chapter_chars < 2600 {
            (90, 180)
        } else if chapter_chars < 4000 {
            (135, 225)
        } else {
            (180, 270)
        };
        let step = blk_sec.max(4);
        let min_b = (min_sec / step).max(2);
        let max_b = max_sec.div_ceil(step).max(min_b + 1);
        format!(
            "采用【按戏量弹性分段模式】（不锁死固定秒数，画幅 `{aspect_ratio}`）：请按本章真实有效戏剧事件自主决定输出 **{min_b}~{max_b} 个** `{blk_sec}秒` 视频块。宁可多出 1~3 个块也要把开篇动机、逻辑因果链、关键对话与前后呼应伏笔完整拍透，严禁为凑短时长腰斩剧情，也严禁无信息量注水"
        )
    } else {
        let target_sec = target_episode_sec.clamp(30, 480);
        let blk_count = (target_sec / blk_sec.max(4)).clamp(2, 32);
        format!("总长约 {target_sec} 秒（共 {blk_count} 个 `{blk_sec}秒` 视频块，画幅 `{aspect_ratio}`）")
    }
}

/// 读取上一集尾镜/上章尾段与下章开头摘要，保证跨集剧情与动作无缝衔接且不提前剧透。
pub fn build_neighbor_continuity_hint(
    proj_dir: &Path,
    ep_num: u32,
    prev_ep_last_beat: Option<&str>,
) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(tail) = prev_ep_last_beat.map(str::trim).filter(|s| !s.is_empty()) {
        let clipped: String = tail.chars().take(260).collect();
        parts.push(format!("【上集尾镜衔接锚点（本集第 1 块须自然承接，不断戏）】：{clipped}"));
    } else if ep_num > 1 {
        let prev_path = proj_dir.join("chapters").join(format!("ch_{:03}.md", ep_num - 1));
        if let Ok(raw) = fs::read_to_string(prev_path) {
            let tail: String = raw.trim().chars().rev().take(260).collect::<String>().chars().rev().collect();
            if !tail.is_empty() {
                parts.push(format!("【上章结尾衔接参考（本集开篇自然承接）】：{tail}"));
            }
        }
    }
    let next_path = proj_dir.join("chapters").join(format!("ch_{:03}.md", ep_num + 1));
    if let Ok(raw) = fs::read_to_string(next_path) {
        let head: String = raw.trim().chars().take(260).collect();
        if !head.is_empty() {
            parts.push(format!("【下章开头走势参考（仅用于本集尾镜自然留钩，严禁提前剧透下章内容）】：{head}"));
        }
    }
    if parts.is_empty() { String::new() } else { format!("\n\n{}", parts.join("\n")) }
}

/// 提取已在 ④ 角色音色库锁定本地参考音的角色 `@drama{cid#voice/clip-cid-ref:name}` 胶囊列表。
pub fn collect_locked_voice_tokens(voice_cast: &Value) -> Vec<String> {
    voice_cast
        .get("characters")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|c| {
                    let cid = c.get("character_id").and_then(Value::as_str)?.trim();
                    let name = c.get("name").and_then(Value::as_str)?.trim();
                    let rel = c.pointer("/local_reference_audio/rel_path").and_then(Value::as_str)?.trim();
                    if cid.is_empty() || name.is_empty() || rel.is_empty() {
                        return None;
                    }
                    Some(format!("@drama{{{cid}#voice/clip-{cid}-ref:{name}}}"))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// 轻度清洗视频提示词中的换行与重复标点（零语义损伤）。
pub fn sanitize_film_novel_prompt(raw: &str) -> String {
    let mut cleaned = raw.replace("\r\n", "\n").trim().to_string();
    while cleaned.contains("。。") {
        cleaned = cleaned.replace("。。", "。");
    }
    while cleaned.contains("\n\n\n") {
        cleaned = cleaned.replace("\n\n\n", "\n\n");
    }
    cleaned
}

/// 确定性清除器物发声角色被误写的“嘴部清楚/口型同步”字样，防止视频模型给家具长嘴。
pub fn strip_object_speaker_mouths(block: &mut Value, object_names: &[String]) {
    let Some(raw) = block.get("prompt").and_then(Value::as_str) else { return };
    if object_names.is_empty() || raw.is_empty() { return; }
    let mut out = raw.to_string();
    for nm in object_names {
        if nm.trim().is_empty() { continue; }
        for bad in [format!("{nm}嘴部清楚（"), format!("{nm}嘴部清楚，"), format!("{nm}嘴部清楚")] {
            if out.contains(&bad) {
                let rep = if bad.ends_with('（') { format!("{nm}保持原物外观不长嘴（") } else { format!("{nm}保持原物外观不长嘴、本体微震传声，") };
                out = out.replace(&bad, &rep);
            }
        }
    }
    if out != raw { block["prompt"] = serde_json::json!(out); }
}

/// 规整单块时长与正文；禁止上游静默裁剪 `referenced_assets`，仅去重保留全量并记录 `ref_limit_overflow`。
pub fn enforce_video_block_limits(block: &mut Value, spec: VideoModelSpec) {
    if let Some(dur) = block.get("duration_sec").and_then(Value::as_u64) {
        block["duration_sec"] = serde_json::json!((dur as u32).clamp(spec.min_sec, spec.max_sec));
    }
    let mut overflow_meta: Option<Value> = None;
    if let Some(refs) = block.get_mut("referenced_assets").and_then(Value::as_array_mut) {
        let mut kept: Vec<Value> = Vec::with_capacity(refs.len());
        let mut seen = std::collections::HashSet::new();
        let (mut visual_n, mut audio_n) = (0usize, 0usize);
        let mut excess: Vec<String> = Vec::new();
        for item in refs.iter() {
            let s = item.as_str().unwrap_or("").trim().to_string();
            if s.is_empty() || !seen.insert(s.clone()) { continue; }
            let is_aud = s.contains("#voice/");
            let would_over = kept.len() >= spec.max_total_refs
                || (is_aud && audio_n >= spec.max_audios)
                || (!is_aud && visual_n >= spec.max_images);
            if is_aud { audio_n += 1; } else { visual_n += 1; }
            if would_over { excess.push(s); }
            kept.push(item.clone());
        }
        *refs = kept;
        if visual_n > spec.max_images || audio_n > spec.max_audios || visual_n + audio_n > spec.max_total_refs {
            overflow_meta = Some(serde_json::json!({
                "raw_visual": visual_n, "raw_audio": audio_n,
                "max_images": spec.max_images, "max_audios": spec.max_audios,
                "max_total": spec.max_total_refs, "excess_assets": excess,
            }));
        }
    }
    if let Some(meta) = overflow_meta {
        block["ref_limit_overflow"] = meta;
    } else if let Some(obj) = block.as_object_mut() {
        obj.remove("ref_limit_overflow");
    }
    if let Some(prompt) = block.get("prompt").and_then(Value::as_str) {
        let mut normalized = sanitize_dialect_prompt(prompt, spec);
        if !normalized.contains("@drama{") {
            let ref_tokens: Vec<&str> = block.get("referenced_assets").and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).filter(|s| s.starts_with("@drama{")).collect()).unwrap_or_default();
            if !ref_tokens.is_empty() {
                let anchor_line = if spec.id == "minimax_h3" {
                    format!("References: {}.", ref_tokens.join(", "))
                } else {
                    format!("参考锚定：{}。", ref_tokens.join("、"))
                };
                normalized = if let Some(idx) = normalized.find("【镜头与时间轴】") {
                    format!("{}\n{anchor_line}\n{}", normalized[..idx].trim_end(), &normalized[idx..])
                } else {
                    format!("{anchor_line}\n{normalized}")
                };
            }
        }
        // 保留完整声音、对白与控制符。以最终绑定后的实际长度决定是否放行。
        block["prompt"] = serde_json::json!(normalized);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_h3_slot_and_duration_clamps() {
        let spec = resolve_video_model_spec("minimax_h3");
        let mut blk = json!({
            "duration_sec": 25,
            "prompt": "故事围绕谈判展开。。\r\n\r\n\r\n【声音】无配乐、无旁白、无字幕、无水印。。",
            "referenced_assets": [
                "@drama{char-001:甲}", "@drama{char-002:乙}", "@drama{char-003:丙}",
                "@drama{char-004:丁}", "@drama{char-005:戊}", "@drama{scene-001:景1}",
                "@drama{scene-002:景2}", "@drama{prop-001:剑}", "@drama{prop-002:灯}",
                "@drama{prop-003:超限图}",
                "@drama{char-001#voice/clip-char-001-ref:甲}",
                "@drama{char-002#voice/clip-char-002-ref:乙}",
                "@drama{char-003#voice/clip-char-003-ref:丙}",
                "@drama{char-004#voice/clip-char-004-ref:超限音}"
            ]
        });
        enforce_video_block_limits(&mut blk, spec);
        assert_eq!(blk["duration_sec"], 15);
        let p = blk["prompt"].as_str().unwrap();
        assert!(!p.contains("。。"));
        assert!(!p.contains("\r\n"));
        let refs = blk["referenced_assets"].as_array().unwrap();
        assert_eq!(refs.len(), 14);
        assert_eq!(refs.iter().filter(|v| v.as_str().unwrap().contains("#voice/")).count(), 4);
        assert_eq!(refs.iter().filter(|v| !v.as_str().unwrap().contains("#voice/")).count(), 10);
        assert_eq!(blk["ref_limit_overflow"]["raw_visual"], 10);
        assert_eq!(blk["ref_limit_overflow"]["raw_audio"], 4);
        let excess = blk["ref_limit_overflow"]["excess_assets"].as_array().unwrap();
        assert!(excess.iter().any(|v| v.as_str().unwrap().contains("prop-003")));
        assert!(excess.iter().any(|v| v.as_str().unwrap().contains("char-004#voice")));
    }

    #[test]
    fn test_film_novel_directive_structure_and_bgm_lock() {
        let s20 = resolve_video_model_spec("seedance_2_0");
        let s20_locked = build_video_model_prompt_directive(s20, 15, "9:16", true, "audio_video_sync");
        assert!(s20_locked.contains("9:16 竖屏专属构图"));
        assert!(s20_locked.contains("严禁出现 `【` 或 `】`"));
        assert!(s20_locked.contains("镜头1："));
        assert!(s20_locked.contains("无背景音乐，无字幕叠加"));

        let s25 = resolve_video_model_spec("seedance_2_5");
        let s25_dir = build_video_model_prompt_directive(s25, 15, "9:16", true, "audio_video_sync");
        assert!(s25_dir.contains("半空不出现悬浮弹窗"));
        assert!(s25_dir.contains("镜头 1 [0:00-0:04]："));

        let h3 = resolve_video_model_spec("minimax_h3");
        let h3_dir = build_video_model_prompt_directive(h3, 15, "9:16", true, "audio_video_sync");
        assert!(h3_dir.contains("subject_definitions:") && h3_dir.contains("retention_analysis:"));
        assert!(h3_dir.contains("<d>[Chinese]") && h3_dir.contains("non_diegetic_music: N/A"));

        let hw = resolve_video_model_spec("happywan");
        let hw_dir = build_video_model_prompt_directive(hw, 15, "9:16", false, "audio_video_sync");
        assert!(hw_dir.contains("说道：「逐字台词」") && hw_dir.contains("克制配乐"));

        let mut s20_blk = json!({
            "referenced_assets": ["@drama{char-001:陆拾}"],
            "prompt": "【镜头与时间轴】\n[00.0-03.0s] @drama{char-001:陆拾}低头看手机。\n【声音】无背景音乐。"
        });
        enforce_video_block_limits(&mut s20_blk, s20);
        let cleaned = s20_blk["prompt"].as_str().unwrap();
        assert!(!cleaned.contains('【') && !cleaned.contains('】') && !cleaned.contains("[00.0-03.0s]"));
    }

    #[test]
    fn test_adaptive_pacing_scales_with_chapter_length() {
        let rich = build_episode_pacing_directive(0, 15, "9:16", 3100);
        assert!(rich.contains("按戏量弹性分段模式") && rich.contains("9~15 个"));
        let short = build_episode_pacing_directive(0, 15, "9:16", 1100);
        assert!(short.contains("4~8 个"));
        let fixed = build_episode_pacing_directive(120, 15, "9:16", 3100);
        assert!(fixed.contains("共 8 个"));
        let hw = resolve_video_model_spec("happywan");
        assert_eq!((hw.max_sec, hw.max_images, hw.max_audios, hw.max_total_refs), (45, 50, 10, 70));
        let hw_pace = build_episode_pacing_directive(0, 45, "9:16", 3100);
        assert!(hw_pace.contains("3~5 个"));

        let mut obj_blk = json!({
            "referenced_assets": ["@drama{char-003:座钟}", "@drama{scene-001:凶宅客厅}"],
            "prompt": "室内冷灰调。\n【镜头与时间轴】\n[00.0-03.0s] 座钟嘴部清楚（钟腔震动），冷评一句。"
        });
        enforce_video_block_limits(&mut obj_blk, hw);
        strip_object_speaker_mouths(&mut obj_blk, &["座钟".to_string()]);
        let fp = obj_blk["prompt"].as_str().unwrap();
        assert!(fp.contains("参考锚定：@drama{char-003:座钟}、@drama{scene-001:凶宅客厅}。"));
        assert!(!fp.contains("座钟嘴部清楚") && fp.contains("座钟保持原物外观不长嘴"));
    }
}

/// 在最终写回点检查本地交付预算，避免截出结构损坏的提示词。
pub(super) fn length_gaps(ep: &Value, spec: VideoModelSpec) -> Vec<Value> {
    ep["video_15s_blocks"].as_array().into_iter().flatten().enumerate()
        .filter_map(|(i,b)| {
            let size = b["prompt"].as_str()?.chars().count();
            (size > spec.max_prompt_chars).then(|| serde_json::json!({"block_index":i+1,
                "reason":format!("提示词 {size} 字符超出 {} 本地预算 {}，完整保留，需精简",spec.id,spec.max_prompt_chars)}))
        }).collect()
}
