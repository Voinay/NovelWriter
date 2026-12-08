//! 多模型视频提示词适配规格（MiniMax H3 / Seedance 2.0 / Seedance 2.5）。
//!
//! 严格对齐 `skills/script-writing-studio-v2/references/06-adapter-*.md` 与 `AI-Canvas-tauri` 原生上限：
//! - MiniMax H3：4–15s，图 ≤ 9、视频 ≤ 3、音频 ≤ 3、混合总数 ≤ 12，官方 ≤ 7000 字，首尾帧与参考不混用；
//! - Seedance 2.0：4–15s，图 ≤ 9、视频 ≤ 3、音频 ≤ 3，导演轨纯净结构；
//! - Seedance 2.5：4–30s，图 ≤ 30、视频 ≤ 10、音频 ≤ 10，长段软节奏结构。

use serde_json::Value;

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
            id: "seedance_2_0",
            display_name: "Seedance 2.0",
            min_sec: 4,
            max_sec: 15,
            max_images: 9,
            max_audios: 3,
            max_total_refs: 12,
            max_prompt_chars: 7000,
            default_resolution: "1080p",
        },
        "seedance_2_5" | "seedance-2.5" | "seedance25" => VideoModelSpec {
            id: "seedance_2_5",
            display_name: "Seedance 2.5",
            min_sec: 4,
            max_sec: 30,
            max_images: 30,
            max_audios: 10,
            max_total_refs: 30,
            max_prompt_chars: 16000,
            default_resolution: "1080p",
        },
        _ => VideoModelSpec {
            id: "minimax_h3",
            display_name: "MiniMax H3",
            min_sec: 4,
            max_sec: 15,
            max_images: 9,
            max_audios: 3,
            max_total_refs: 12,
            max_prompt_chars: 6800,
            default_resolution: "2K",
        },
    }
}

/// 生成注入给编译 LLM 的目标视频模型格式指令（带 `@drama` 素材与音色职责约束）。
pub fn build_video_model_prompt_directive(spec: VideoModelSpec, blk_sec: u32) -> String {
    let slot_rule = format!(
        "目标视频模型为 **{}**（单段时长 {}~{} 秒，当前按 {} 秒切块）：单块 `referenced_assets` 视觉参考严禁超过 **{}** 个 `@drama{{id:名称}}`，音频参考严禁超过 **{}** 个 `@drama{{cid#voice/clip-cid-ref:角色名}}`，混合总数严禁超过 **{}** 个；每个素材只声明单一职责（角色外貌/场景空间/道具外观/角色音色），声明后正文只用角色名不再反复堆 `@`；严禁把首尾帧与参考图混写；纯净 `prompt` 严禁出现 `9:16`、`15秒`、`1080p`、`接下一段`、`未启用` 等平台参数与管理话术；对白字数须能在时长内自然语速说完；公共空间按需写前景/中景/远景动态人群（禁看镜头/同脸），关键道具加单实例锁防止重影。",
        spec.display_name, spec.min_sec, spec.max_sec, blk_sec, spec.max_images, spec.max_audios, spec.max_total_refs
    );
    match spec.id {
        "minimax_h3" => {
            let t1 = (blk_sec / 4).max(2);
            let t2 = (blk_sec / 2).max(t1 + 2);
            let t3 = ((blk_sec * 3) / 4).max(t2 + 2).min(blk_sec.saturating_sub(1).max(t2));
            format!(
                "{slot_rule}\n\
【MiniMax H3 时间块结构（每个视频块 `prompt` 必须严格按此纯净结构书写，220~420 字，禁止出现内部编号或平台参数）】：\n\
素材职责：用 `@drama{{...}}` 逐一写清角色外观、场景空间、道具外观与（如有锁定参考音时的）`@drama{{cid#voice/clip-cid-ref:角色名}}` 音色职责；\n\
场景与角色：一句话交代光源方向、空间左右方位与人物站位；\n\
时间线：\n\
0-{t1}秒：[建立方位/起手动作/景别运镜]\n\
{t1}-{t2}秒：[核心推进/对白或交锋接触点/受力反应]\n\
{t2}-{t3}秒：[情绪转折或主动权变化/微表情]\n\
{t3}-{blk_sec}秒：[段末定格状态与钩子]\n\
声音：无字幕，无BGM；仅写现场环境声、角色发声括号对白与同步物理音效；\n\
保持项 / 避免项 / 结尾状态：锁死人物五官服装道具单实例与光影，写清段末人物朝向与道具位置。"
            )
        }
        "seedance_2_5" => format!(
            "{slot_rule}\n\
【Seedance 2.5 长段导演轨纯净结构（每个视频块 `prompt` 控制在 260~480 字，禁止写内部编号或平台参数）】：\n\
素材锚定：用 `@drama{{...}}` 声明人物、场景、道具与（如有）音色参考，单一职责不冲突；\n\
镜头轨（按前段/中段/后段软节奏推进，每镜写清景别、运镜、可见微动作与台词语气）；\n\
声音轨：无字幕，无BGM；仅写环境声、角色对白原声与同步动作音效；\n\
硬锁与段末状态：保持人物服装道具单实例与空间连续，写清结尾站位与视线方向。"
        ),
        _ => format!(
            "{slot_rule}\n\
【Seedance 2.0 导演轨纯净结构（每个视频块 `prompt` 控制在 200~380 字，禁止写内部编号或平台参数）】：\n\
素材锚定：用 `@drama{{...}}` 声明角色外观、场景空间、关键道具与（如有）音色参考；\n\
镜头轨：按 镜头1 / 镜头2 / 镜头3 推进，写清可见动作、微表情、具体光源与摄影机运动；\n\
声音轨：无字幕，无BGM；仅写环境声、发声括号对白与同步物理音效；\n\
保持/禁止与段末状态：明确禁止项、道具单实例锁与本段结尾画面状态。"
        ),
    }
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

/// 按目标视频模型硬上限裁剪单块 `referenced_assets`（分别限制视觉图数、音色数与混合总数）。
pub fn enforce_video_block_limits(block: &mut Value, spec: VideoModelSpec) {
    if let Some(dur) = block.get("duration_sec").and_then(Value::as_u64) {
        let clamped = (dur as u32).clamp(spec.min_sec, spec.max_sec);
        block["duration_sec"] = serde_json::json!(clamped);
    }
    if let Some(prompt) = block.get("prompt").and_then(Value::as_str) {
        if prompt.chars().count() > spec.max_prompt_chars {
            let trimmed: String = prompt.chars().take(spec.max_prompt_chars).collect();
            block["prompt"] = serde_json::json!(trimmed);
        }
    }
    if let Some(refs) = block.get_mut("referenced_assets").and_then(Value::as_array_mut) {
        let mut kept = Vec::new();
        let mut visual_n = 0usize;
        let mut audio_n = 0usize;
        for item in refs.iter() {
            if kept.len() >= spec.max_total_refs {
                break;
            }
            let s = item.as_str().unwrap_or("");
            if s.contains("#voice/") {
                if audio_n < spec.max_audios {
                    audio_n += 1;
                    kept.push(item.clone());
                }
            } else if visual_n < spec.max_images {
                visual_n += 1;
                kept.push(item.clone());
            }
        }
        *refs = kept;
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
        let refs = blk["referenced_assets"].as_array().unwrap();
        assert_eq!(refs.len(), 12);
        assert_eq!(refs.iter().filter(|v| v.as_str().unwrap().contains("#voice/")).count(), 3);
        assert_eq!(refs.iter().filter(|v| !v.as_str().unwrap().contains("#voice/")).count(), 9);
    }
}
