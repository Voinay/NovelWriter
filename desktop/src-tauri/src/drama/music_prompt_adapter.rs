//! 按目标音乐模型家族自动转译提示词编译器。
//!
//! 底层保持一份统一的音乐意图（风格、乐器、BPM、调式、纯音乐/歌词），
//! 发送前自动按模型 ID / 本地引擎识别家族（Suno / MiniMax / Lyria / ACE-Step / YuE / DiffRhythm / HeartMuLa）并编译最对味语法。

use regex::Regex;
use serde::{Deserialize, Serialize};

/// 与具体厂商解耦的统一音乐创作意图。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct MusicPromptIntent {
    pub title: String,
    pub style_description: String,
    pub instruments: Vec<String>,
    pub mood: String,
    pub bpm: Option<u32>,
    pub key_and_mode: String,
    pub is_instrumental: bool,
    pub lyrics: String,
    pub vocal_persona: String,
    pub duration_sec: Option<u32>,
    #[serde(default)]
    pub vocal_language: String,
    #[serde(default)]
    pub reference_audio_rel_path: String,
}

/// 经模型家族转译后的最终发送载荷预览。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompiledMusicPrompt {
    pub family: String,
    pub family_label: String,
    pub style_prompt: String,
    pub lyrics: String,
    pub is_instrumental: bool,
    pub notes: String,
}

/// 根据模型 ID、协议或本地引擎名自动识别模型家族。
pub fn detect_music_family(model_id: &str, protocol_or_engine: &str) -> &'static str {
    let m = model_id.trim().to_ascii_lowercase();
    let p = protocol_or_engine.trim().to_ascii_lowercase();
    if m.contains("suno") || m.contains("chirp") || p.starts_with("suno") {
        "suno"
    } else if m.contains("minimax") || m.starts_with("music-2") || m.starts_with("music-0") || m.starts_with("music-1") || p == "minimax" {
        "minimax"
    } else if m.contains("lyria") || m.contains("flowmusic") || p.starts_with("lyria") {
        "lyria"
    } else if m.contains("ace") || m.contains("acestep") || p.contains("ace") || p == "mlx_serve" || p == "mlx-serve" {
        "ace_step"
    } else if m.contains("yue") || p == "yue" {
        "yue"
    } else if m.contains("diffrhythm") || p == "diffrhythm" {
        "diffrhythm"
    } else if m.contains("heartmula") || p == "heartmula" {
        "heartmula"
    } else {
        "generic"
    }
}

fn family_display_label(family: &str) -> &'static str {
    match family {
        "suno" => "Suno（精炼逗号标签 + [Verse]/[Chorus] 元标签）",
        "minimax" => "MiniMax Music（自然语言质感 + (演奏提示)）",
        "lyria" => "Google Lyria（完整自然语言编曲指导段）",
        "ace_step" => "ACE-Step 1.5（双段蓝图 Caption + 结构化 Lyrics）",
        "yue" => "YuE / YuE2（[Genre] 分词标签 + 分段歌词块）",
        "diffrhythm" => "DiffRhythm（DiT 风格描述 + 段落歌词）",
        "heartmula" => "HeartMuLa（多语种强对齐结构化歌词）",
        _ => "通用音乐提示词",
    }
}

fn normalize_key_mode(raw: &str) -> String {
    let head = raw.split(['；', ';', '，', ',', '。', '\n']).next().unwrap_or("").trim();
    if head.is_empty() { return String::new(); }
    head.replace("多利亚", " Dorian").replace("小调", " minor").replace("大调", " major").replace("  ", " ").trim().to_string()
}

fn clean_comma_tags(intent: &MusicPromptIntent) -> String {
    let mut tags: Vec<String> = Vec::new();
    if !intent.style_description.trim().is_empty() {
        tags.push(intent.style_description.trim().replace('。', ", ").replace('，', ", "));
    }
    for inst in &intent.instruments {
        if !inst.trim().is_empty() && !tags.iter().any(|t| t.contains(inst.trim())) { tags.push(inst.trim().to_string()); }
    }
    if !intent.mood.trim().is_empty() && intent.mood.chars().count() <= 32 && !tags.iter().any(|t| t.contains(intent.mood.trim())) {
        tags.push(intent.mood.trim().to_string());
    }
    if !intent.is_instrumental && !intent.vocal_persona.trim().is_empty() { tags.push(format!("vocals: {}", intent.vocal_persona.trim())); }
    if let Some(bpm) = intent.bpm { tags.push(format!("{bpm} bpm")); }
    let key_clean = normalize_key_mode(&intent.key_and_mode);
    if !key_clean.is_empty() && !tags.iter().any(|t| t.to_ascii_lowercase().contains(&key_clean.to_ascii_lowercase())) { tags.push(key_clean); }
    tags.join(", ")
}

fn translate_cn_cue_to_english_tag(inner: &str) -> Option<String> {
    let s = inner.trim();
    let low = s.to_ascii_lowercase();
    let inst = if s.contains("口簧琴") { "jaw harp" }
        else if s.contains("电吉他") { "electric guitar" }
        else if s.contains("吉他") { "guitar" }
        else if s.contains("钢琴") { "piano" }
        else if s.contains("古筝") { "guzheng" }
        else if s.contains("二胡") { "erhu" }
        else if s.contains("笛") || s.contains("箫") { "bamboo flute" }
        else if s.contains("弦乐") || s.contains("小提琴") || s.contains("大提琴") { "strings" }
        else if s.contains("贝斯") { "bass" }
        else if s.contains("鼓") || s.contains("节奏") { "drums" }
        else if s.contains("合成器") || s.contains("电子") { "synth" }
        else { "" };

    if s.contains("突然静音") || s.contains("骤停") || s.contains("静音") || low.contains("silence") {
        return Some("[Sudden silence pause]".into());
    }
    if s.contains("渐弱") || s.contains("渐隐") || s.contains("淡出") || low.contains("fade out") {
        return Some(if inst.is_empty() { "[Outro - soft fade out]".into() } else { format!("[Outro - {inst} fade out]") });
    }
    if s.contains("渐强") || s.contains("推起") || s.contains("爆发") || low.contains("swell") || low.contains("build") {
        return Some(if inst.is_empty() { "[Build-up]".into() } else { format!("[Build-up - {inst} swell]") });
    }
    if s.contains("引入") || s.contains("切入") || s.contains("进入") || s.contains("加入") {
        return Some(if inst.is_empty() { "[Intro]".into() } else { format!("[{inst} enters]") });
    }
    if s.contains("独奏") || s.contains("间奏") || low.contains("solo") || low.contains("instrumental") {
        return Some(if inst.is_empty() { "[Instrumental]".into() } else { format!("[Instrumental - {inst} solo]") });
    }
    if low.contains("前奏") || low.contains("intro") {
        return Some(if inst.is_empty() { "[Intro]".into() } else { format!("[Intro - {inst}]") });
    }
    if low.contains("尾奏") || low.contains("结尾") || low.contains("outro") {
        return Some(if inst.is_empty() { "[Outro]".into() } else { format!("[Outro - {inst}]") });
    }
    if low.contains("预副歌") || low.contains("导歌") || low.contains("pre-chorus") { return Some("[Pre-Chorus]".into()); }
    if low.contains("主歌") || low.contains("verse") { return Some("[Verse]".into()); }
    if low.contains("副歌") || low.contains("chorus") { return Some("[Chorus]".into()); }
    if low.contains("桥段") || low.contains("bridge") { return Some("[Bridge]".into()); }
    if !inst.is_empty() { return Some(format!("[Instrumental - {inst}]")); }
    None
}

/// 清洗并转译歌词里的中文演奏括号：将 `（吉他渐强）`、`（口簧琴渐弱）` 转为模型可执行且绝不误唱的英文 `[...]` 动态标签。
pub fn sanitize_lyrics_for_singing(raw: &str, keep_minimax_markers: bool) -> String {
    let re_full_paren = Regex::new(r"（([^）]*)）").unwrap();
    let re_ascii_cue = Regex::new(r"\(([^)]*)\)").unwrap();
    let re_bracket = Regex::new(r"^\s*[\[【]([^\]】]+)[\]】]\s*$").unwrap();
    let mut lines = Vec::new();
    for orig in raw.replace("\r\n", "\n").lines() {
        let trimmed = orig.trim();
        if trimmed.is_empty() {
            if lines.last().is_some_and(|l: &String| !l.is_empty()) { lines.push(String::new()); }
            continue;
        }
        if !keep_minimax_markers && trimmed == "##" { continue; }
        if let Some(cap) = re_bracket.captures(trimmed) {
            let inner = cap.get(1).map(|m| m.as_str()).unwrap_or("").trim();
            let has_cjk = inner.chars().any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c));
            if has_cjk {
                if let Some(tag) = translate_cn_cue_to_english_tag(inner) { lines.push(tag); }
            } else {
                lines.push(format!("[{inner}]"));
            }
            continue;
        }
        let mut cue_tags: Vec<String> = Vec::new();
        let mut cleaned = re_full_paren.replace_all(trimmed, |caps: &regex::Captures| {
            let inner = caps.get(1).map(|m| m.as_str()).unwrap_or("");
            if let Some(tag) = translate_cn_cue_to_english_tag(inner) { cue_tags.push(tag); }
            String::new()
        }).to_string();
        cleaned = re_ascii_cue.replace_all(&cleaned, |caps: &regex::Captures| {
            let inner = caps.get(1).map(|m| m.as_str()).unwrap_or("");
            let has_cjk = inner.chars().any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c));
            if let Some(tag) = translate_cn_cue_to_english_tag(inner) {
                if has_cjk { cue_tags.push(tag); return String::new(); }
            }
            if has_cjk { String::new() } else { caps[0].to_string() }
        }).to_string();
        let cleaned = cleaned.trim().to_string();
        if !cleaned.is_empty() { lines.push(cleaned); }
        for tag in cue_tags { lines.push(tag); }
    }
    lines.join("\n").trim().to_string()
}

fn ensure_structured_lyrics(raw: &str, is_instrumental: bool, instrumental_marker: &str, keep_minimax_markers: bool) -> String {
    if is_instrumental {
        return instrumental_marker.to_string();
    }
    let cleaned = sanitize_lyrics_for_singing(raw, keep_minimax_markers);
    if cleaned.is_empty() {
        return "[Verse]\n...\n\n[Chorus]\n...".into();
    }
    if cleaned.contains('[') {
        cleaned
    } else {
        format!("[Verse]\n{cleaned}")
    }
}

/// 将统一音乐意图编译为匹配目标模型家族的最佳提示词与歌词格式。
pub fn compile_music_prompt(
    intent: &MusicPromptIntent,
    model_id: &str,
    protocol_or_engine: &str,
) -> CompiledMusicPrompt {
    let family = detect_music_family(model_id, protocol_or_engine);
    let inst_str = intent.instruments.join(", ");
    let bpm_str = intent.bpm.map(|b| format!("{b} BPM")).unwrap_or_default();
    let key_clean = normalize_key_mode(&intent.key_and_mode);
    let base_desc = intent.style_description.trim();

    let (style_prompt, lyrics, notes) = match family {
        "suno" => {
            let mut style = clean_comma_tags(intent);
            if intent.is_instrumental && !style.to_ascii_lowercase().contains("instrumental") {
                style = format!("{style}, instrumental, no vocals");
            }
            let style: String = style.chars().take(950).collect();
            let lyr = ensure_structured_lyrics(&intent.lyrics, intent.is_instrumental, "[Instrumental]\n[Intro]\n[Main Theme]\n[Outro]", false);
            (style, lyr, "已按 Suno 语法压成逗号风格标签，并自动清洗中文括号演奏提示防误唱".into())
        }
        "minimax" => {
            let mut parts = Vec::new();
            if !base_desc.is_empty() { parts.push(base_desc.to_string()); }
            if !inst_str.is_empty() { parts.push(format!("Featured instruments: {inst_str}")); }
            if !bpm_str.is_empty() { parts.push(bpm_str.clone()); }
            if !key_clean.is_empty() { parts.push(key_clean.clone()); }
            if intent.is_instrumental {
                parts.push("pure instrumental cinematic underscore, no vocals, clean stereo mix".into());
            } else if !intent.vocal_persona.trim().is_empty() {
                parts.push(format!("vocals: {}", intent.vocal_persona.trim()));
            }
            let prompt: String = parts.join(", ").chars().take(1950).collect();
            let lyr = ensure_structured_lyrics(&intent.lyrics, intent.is_instrumental, "(Instrumental intro)\n[Intro]\n##\n[Main Theme]\n##\n(Fade out)\n[Outro]", true);
            (prompt, lyr, "已按 MiniMax Music 精炼制作提示词 + 演奏提示结构生成".into())
        }
        "lyria" => {
            let mut segs = Vec::new();
            if !base_desc.is_empty() { segs.push(base_desc.to_string()); }
            if !inst_str.is_empty() { segs.push(format!("Featured instrumentation: {inst_str}.")); }
            if !bpm_str.is_empty() || !key_clean.is_empty() {
                segs.push(format!("Tempo {bpm_str} {key_clean}.").trim().to_string());
            }
            if intent.is_instrumental {
                segs.push("Pure instrumental score only, no vocals, cinematic stereo mix.".into());
            } else if !intent.vocal_persona.trim().is_empty() {
                segs.push(format!("Vocal delivery: {}.", intent.vocal_persona.trim()));
            }
            let prompt = segs.join(" ");
            let lyr = if intent.is_instrumental { String::new() } else { sanitize_lyrics_for_singing(&intent.lyrics, false) };
            (prompt, lyr, "已按 Google Lyria 自然语言编曲段落格式生成（纯音乐自动锁 no vocals）".into())
        }
        "ace_step" => {
            let mut cap = Vec::new();
            if !base_desc.is_empty() { cap.push(base_desc.to_string()); }
            if !inst_str.is_empty() { cap.push(format!("featuring {inst_str}")); }
            if !bpm_str.is_empty() { cap.push(format!("at {bpm_str}")); }
            if !key_clean.is_empty() { cap.push(format!("in {key_clean}")); }
            if intent.is_instrumental {
                cap.push("pure instrumental film underscore, gradual emotional build, low-profile dialogue bed with subtle silence pause before ending tail, original score, no vocals".into());
            } else if !intent.vocal_persona.trim().is_empty() {
                cap.push(format!("with {} vocals, rich stereo clarity", intent.vocal_persona.trim()));
            }
            let caption = cap.join(", ");
            let lyr = ensure_structured_lyrics(&intent.lyrics, intent.is_instrumental, "[Instrumental]", false);
            (caption, lyr, "已按 ACE-Step 1.5 官方语法编译（英文 [Verse]/[Chorus] 结构标签，已清除中文演奏括号防误唱）".into())
        }
        "yue" => {
            let genre_tokens = clean_comma_tags(intent).replace(',', " ");
            let genre = if intent.is_instrumental {
                format!("[Genre]\n{genre_tokens} instrumental no-vocal soundtrack")
            } else {
                format!("[Genre]\n{genre_tokens}")
            };
            let lyr = ensure_structured_lyrics(&intent.lyrics, intent.is_instrumental, "[Intro]\n[Instrumental]\n[Outro]", false);
            (genre, lyr, "已按 YuE / YuE2 的 [Genre] 分词标签与段落块格式编译".into())
        }
        _ => {
            let style = clean_comma_tags(intent);
            let lyr = ensure_structured_lyrics(&intent.lyrics, intent.is_instrumental, "[Instrumental]", false);
            (style, lyr, "已按结构化风格描述 + 段落歌词格式编译".into())
        }
    };

    CompiledMusicPrompt {
        family: family.to_string(),
        family_label: family_display_label(family).to_string(),
        style_prompt,
        lyrics,
        is_instrumental: intent.is_instrumental,
        notes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_family_detection_and_prompt_adaptation() {
        assert_eq!(detect_music_family("suno-v6-wild", "auto"), "suno");
        assert_eq!(detect_music_family("chirp-v5", "auto"), "suno");
        assert_eq!(detect_music_family("music-2.6", "auto"), "minimax");
        assert_eq!(detect_music_family("lyria-3-pro-preview", "auto"), "lyria");
        assert_eq!(detect_music_family("ace-step-1.5", "auto"), "ace_step");
        assert_eq!(detect_music_family("custom", "yue"), "yue");

        let intent = MusicPromptIntent {
            title: "午夜试睡".into(),
            style_description: "悬疑冷幽默爵士".into(),
            instruments: vec!["低音大提琴".into(), "拨弦小提琴".into()],
            mood: "悬疑轻喜".into(),
            bpm: Some(96),
            key_and_mode: "D minor".into(),
            is_instrumental: true,
            ..Default::default()
        };
        let suno = compile_music_prompt(&intent, "suno-v5", "auto");
        assert!(suno.style_prompt.contains("instrumental"));
        assert!(suno.lyrics.contains("[Instrumental]"));

        let yue = compile_music_prompt(&intent, "", "yue");
        assert!(yue.style_prompt.starts_with("[Genre]"));

        // 验证中文演奏括号（如 `（口簧琴渐弱）`/`（吉他渐强）`）被转译为英文动态标签而非删除或误唱
        let cleaned = sanitize_lyrics_for_singing(
            "[前奏]\n（口簧琴引入）\n[主歌1]\n风吹过旧街口（吉他渐强）\n[副歌]\n逆风奔跑不回头\n（口簧琴渐弱）",
            false,
        );
        assert!(!cleaned.contains("口簧琴"));
        assert!(!cleaned.contains("吉他渐强"));
        assert!(cleaned.contains("[jaw harp enters]"));
        assert!(cleaned.contains("[Build-up - guitar swell]"));
        assert!(cleaned.contains("[Outro - jaw harp fade out]"));
        assert!(cleaned.contains("风吹过旧街口"));
    }
}
