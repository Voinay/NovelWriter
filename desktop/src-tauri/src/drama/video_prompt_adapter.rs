//! 多模型视频提示词适配规格（MiniMax H3 / Seedance 2.0 / Seedance 2.5 / Alibaba HappyWan）。
//!
//! 融合「电影小说化分镜规范（Realman 6 支柱）」与各模型原生多模态参考上限：
//! - MiniMax H3：4–15s，图 ≤ 9、音频 ≤ 3、混合总数 ≤ 12，官方 ≤ 7000 字；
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
        "happywan" | "happy-wan" | "alibaba/happy-wan" | "happywan-prime" => VideoModelSpec {
            id: "happywan", display_name: "Alibaba HappyWan", min_sec: 2, max_sec: 45,
            max_images: 50, max_audios: 10, max_total_refs: 70, max_prompt_chars: 20000, default_resolution: "1080p",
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

fn format_tenths(tenths: u32) -> String {
    format!("{:02}.{}", tenths / 10, tenths % 10)
}

fn build_timeline_slots(blk_sec: u32, numbered_shots: bool) -> String {
    let beats: u32 = if blk_sec <= 7 { 2 } else if blk_sec <= 12 { 4 } else if blk_sec <= 18 { 5 } else if blk_sec <= 32 { 6 } else { 9 };
    let total_tenths = blk_sec * 10;
    let labels = [
        "首帧抓眼起手与空间建立（承接上段或直接入戏）",
        "核心动作推进与物理因果四环（发力→接触→受力反馈→余韵）",
        "情绪转折、生理微表情或同期开口对白（开口必写“嘴部清楚”）",
        "对手反应或局势反制，顺接上一拍的人、物与光影余势",
        "留在人物脸上或关键物证上收尾，按本段情绪自然给镜头收束节奏（如缓推稳停、轻拉留白或由急转缓定格，各段按戏变化不重复同一套话术）",
    ];
    (0..beats)
        .map(|i| {
            let s = (i * total_tenths) / beats;
            let e = ((i + 1) * total_tenths) / beats;
            let lbl = if i + 1 == beats { labels[4] } else { labels[(i as usize) % 4] };
            let prefix = if numbered_shots { format!("第{}镜 ", i + 1) } else { String::new() };
            format!("{prefix}[{}-{}s] {lbl}", format_tenths(s), format_tenths(e))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// 生成注入给编译 LLM 的目标视频模型「电影小说化」格式指令（融合 `@drama` 锚点与 Realman 6 支柱）。
pub fn build_video_model_prompt_directive(
    spec: VideoModelSpec,
    blk_sec: u32,
    no_sub_no_bgm_lock: bool,
    dialogue_mode: &str,
) -> String {
    let slot_rule = format!(
        "目标视频模型为 **{}**（单段时长 {}~{} 秒，当前按 {} 秒切块）：单块 `referenced_assets` 视觉参考严禁超过 **{}** 个 `@drama{{id:名称}}`，音频参考严禁超过 **{}** 个 `@drama{{cid#voice/clip-cid-ref:角色名}}`，混合总数严禁超过 **{}** 个；每个素材只声明单一职责（外观/场景/道具/音色），首次在「人物与空间」自然引入后，正文只写角色名不再反复堆 `@`；严禁首尾帧与参考图混写；纯净 `prompt` 严禁出现 `9:16`、`15秒`、`1080p`、`接下一段`、`未启用` 等平台参数与管理话术。",
        spec.display_name, spec.min_sec, spec.max_sec, blk_sec, spec.max_images, spec.max_audios, spec.max_total_refs
    );
    let sound_tail = if no_sub_no_bgm_lock {
        "无配乐、无旁白、无字幕、无水印。"
    } else {
        "仅在台词间隙低声铺垫贴合氛围的克制配乐，人声开口时自动压低；无旁白、无字幕、无水印。"
    };
    let voice_sync_line = if dialogue_mode == "silent_post_dub" {
        "本段纯画面演绎，不写同期开口音频，只写开场近景物理声、动作接触声与结尾放开的环境底噪；"
    } else {
        "开场先给近景物理声，开口时环境声退成薄底，全部对白由本人同期开口说出、口型与台词同步、声线清楚可辨、不抢话（有方言/外语角色顺手点明语种口音），结尾环境声再自然放开；"
    };
    let is_happywan = spec.id == "happywan";
    let length_hint = match spec.id {
        "happywan" if blk_sec > 20 => "480~960 字",
        "seedance_2_5" | "happywan" => "320~620 字",
        "minimax_h3" => "280~520 字",
        _ => "260~500 字",
    };
    let extra_model_note = if is_happywan {
        "\n★ HappyWan 专项适配：支持 2~45s 单次连贯多镜直出与最多 50 图/10 音参考；每拍带“第N镜 [起-止s]”以便后期按时间戳局部精编单镜（无需整段重抽）；严禁将首尾帧与全模态参考图/参考视频混用。"
    } else {
        ""
    };
    let timeline_slots = build_timeline_slots(blk_sec, is_happywan);

    format!(
        "{slot_rule}{extra_model_note}\n\
【电影小说化分镜规范（每个视频块 `prompt` 必须 100% 是摄像机拍得到、麦克风录得到的连贯自然短句，总长 {length_hint}，严禁写成“施工单”或“剧情简介”！）】：\n\
★ 绝对禁令：\n\
- 严禁以 `故事围绕……展开：`、`本段讲述……` 等抽象总结/剧透句开头（段意摘要只写进 JSON 的 `beat_summary`，绝不塞进视频 `prompt` 浪费首句权重）；\n\
- 严禁出现 `【特写，固定】`、`（伴随音效：……）`、`段末衔接锚点：`、冗长发声解剖括号以及空洞品质词（`电影级/4K/8K/极致画质/高级感/氛围感`）；\n\
- 各段收尾运镜必须随情绪变化（如缓推定格、轻拉留白、跟移急停），严禁每段机械复制同一句模板话术！\n\
请严格按以下四段纯视听结构输出 `prompt`：\n\
1. 整体画面（开篇直接进入影像，1~2 句）：写具体可拍的成像质感与不完美真实细节——实拍/写实题材写如 35mm 胶片轻微颗粒、柔和不过曝高光、手持轻呼吸感，以及皮肤毛孔、碎发、衣物褶皱、墙面旧痕与器物磨损包浆；若项目视觉风格为二次元/国漫/水墨/科幻，则严格遵循项目风格同时落到具体线条、材质与冷暖光影。\n\
2. 人物与空间（2~3 句自然段）：在此首次嵌入 `@drama{{...}}` 锚定本段角色外观、场景空间、单实例关键道具及（有锁定参考音且本段开口时的）`@drama{{cid#voice/clip-cid-ref:角色名}}`；用自然短句锁死谁在画左、谁在画右、各自朝向、相距约几米、主光源方向，明确写出“中间没有别人或障碍”（公共空间按需写前景/中景/远景动态路人且不看镜头），并交代道具当前位置（单实例防重影）。\n\
3. 【镜头与时间轴】（按 0.1s 精度推进，每拍第一句自然承接上一拍结尾的人、物与光影余势）：\n\
{timeline_slots}\n\
（注：说话拍必须写明人物“嘴部清楚”并把该句台词连同简短自然语气/方言提示只写一次在开口那一拍；动作写清发力→接触→受力反馈→余韵；内心戏全部翻译成喉结滑动、眼神轻漂、指节发白等生理微表情。）\n\
4. 【声音】（末尾唯一一段动态声景自然段）：{voice_sync_line}{sound_tail}"
    )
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

/// 按目标视频模型硬上限裁剪单块 `referenced_assets`（分别限制视觉图数、音色数与混合总数）。
pub fn enforce_video_block_limits(block: &mut Value, spec: VideoModelSpec) {
    if let Some(dur) = block.get("duration_sec").and_then(Value::as_u64) {
        let clamped = (dur as u32).clamp(spec.min_sec, spec.max_sec);
        block["duration_sec"] = serde_json::json!(clamped);
    }
    if let Some(prompt) = block.get("prompt").and_then(Value::as_str) {
        let mut normalized = sanitize_film_novel_prompt(prompt);
        if normalized.chars().count() > spec.max_prompt_chars {
            normalized = normalized.chars().take(spec.max_prompt_chars).collect();
        }
        block["prompt"] = serde_json::json!(normalized);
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
        assert_eq!(refs.len(), 12);
        assert_eq!(refs.iter().filter(|v| v.as_str().unwrap().contains("#voice/")).count(), 3);
        assert_eq!(refs.iter().filter(|v| !v.as_str().unwrap().contains("#voice/")).count(), 9);
    }

    #[test]
    fn test_film_novel_directive_structure_and_bgm_lock() {
        let spec = resolve_video_model_spec("seedance_2_0");
        let locked = build_video_model_prompt_directive(spec, 15, true, "audio_video_sync");
        assert!(locked.contains("【镜头与时间轴】"));
        assert!(locked.contains("[00.0-03.0s]"));
        assert!(locked.contains("[12.0-15.0s]"));
        assert!(locked.contains("嘴部清楚"));
        assert!(locked.contains("【声音】"));
        assert!(locked.contains("无配乐、无旁白、无字幕、无水印。"));

        let unlocked = build_video_model_prompt_directive(spec, 15, false, "audio_video_sync");
        assert!(unlocked.contains("贴合氛围的克制配乐"));
        assert!(!unlocked.contains("无配乐、无旁白"));
        assert!(locked.contains("严禁以 `故事围绕……展开：`"));
        assert!(!locked.contains("1. 故事主线"));
    }

    #[test]
    fn test_adaptive_pacing_scales_with_chapter_length() {
        let rich = build_episode_pacing_directive(0, 15, "9:16", 3100);
        assert!(rich.contains("按戏量弹性分段模式"));
        assert!(rich.contains("9~15 个"));
        let short = build_episode_pacing_directive(0, 15, "9:16", 1100);
        assert!(short.contains("4~8 个"));
        let fixed = build_episode_pacing_directive(120, 15, "9:16", 3100);
        assert!(fixed.contains("共 8 个"));
        let hw = resolve_video_model_spec("happywan");
        assert_eq!((hw.max_sec, hw.max_images, hw.max_audios, hw.max_total_refs), (45, 50, 10, 70));
        let hw_dir = build_video_model_prompt_directive(hw, 45, true, "audio_video_sync");
        assert!(hw_dir.contains("第1镜 [00.0-05.0s]") && hw_dir.contains("第9镜 [40.0-45.0s]"));
        let hw_pace = build_episode_pacing_directive(0, 45, "9:16", 3100);
        assert!(hw_pace.contains("3~5 个"));
    }
}
