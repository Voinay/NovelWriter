//! 确定性去重呼吸与自然语调防线 —— 完整模式整句合成（去 AI 断句感）、0 台词龙套剔除与 4 重拟声词锁。

use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::audiobook::catalog::load_presets;
use crate::audiobook::sfx_matcher::{normalize_sfx_position, pick_clause_for_sfx};
use crate::audiobook::{AudiobookCharacter, AudiobookLine, AudiobookScript};

pub fn is_narrator(speaker: &str) -> bool {
    let s = speaker.trim().to_ascii_lowercase();
    matches!(
        s.as_str(),
        "旁白" | "叙述" | "叙述者" | "解说" | "narrator" | "narration"
    )
}

fn spoken_char_count(text: &str) -> usize {
    text.chars()
        .filter(|c| c.is_alphanumeric() || ('\u{4e00}'..='\u{9fff}').contains(c))
        .count()
}

fn strip_brackets(text: &str) -> (String, Vec<String>) {
    let re = Regex::new(r"\[([^\]]+)\]").expect("valid bracket regex");
    let tags: Vec<String> = re
        .captures_iter(text)
        .filter_map(|c| c.get(1).map(|m| m.as_str().trim().to_ascii_lowercase()))
        .filter(|s| !s.is_empty())
        .collect();
    let plain = re
        .replace_all(text, " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    (plain.trim().to_string(), tags)
}

fn split_by_delims(s: &str, delims: &[char]) -> Vec<String> {
    let mut parts = Vec::new();
    let mut cur = String::new();
    for ch in s.chars() {
        cur.push(ch);
        if delims.contains(&ch) {
            let t = cur.trim();
            if !t.is_empty() {
                parts.push(t.to_string());
            }
            cur.clear();
        }
    }
    let tail = cur.trim();
    if !tail.is_empty() {
        parts.push(tail.to_string());
    }
    parts
}

/// 第 2/4 重锁校验：仅允许独立短拟声词（<=6 字且全为常见拟声字+标点，绝不误伤叙事正文）。
pub fn is_pure_onomatopoeia_line(text: &str) -> bool {
    let clean: String = text
        .chars()
        .filter(|c| !matches!(c, '。' | '！' | '？' | '!' | '?' | '…' | '—' | '-' | '，' | ',' | '、' | ' ' | '　' | '“' | '”' | '"'))
        .collect();
    let len = clean.chars().count();
    if len == 0 || len > 6 {
        return false;
    }
    const ONOMATOPOEIA_CHARS: &str = "咚砰嘭咔哒嚓哐咣哗啦咕嘟叮咚铛嘀嗒轰隆呼啸嘶呜吱呀啪噼里啪啦噗通咯噔滋刷嘎吱叮铃嗡";
    clean.chars().all(|c| ONOMATOPOEIA_CHARS.contains(c))
}

/// 将超长旁白按自然标点切分为 `<= max_chars`（精编模式短切；完整模式传 68 字仅按句号整句切分，杜绝逗号断句机械感）。
pub fn split_narrator_text(text: &str, max_chars: usize) -> Vec<String> {
    let (plain, _) = strip_brackets(text);
    if plain.is_empty() {
        return Vec::new();
    }
    if spoken_char_count(&plain) <= max_chars {
        return vec![plain];
    }
    let strong = split_by_delims(&plain, &['。', '！', '？', '!', '?', '；', ';', '…']);
    let mut clauses = Vec::new();
    for c in strong {
        if spoken_char_count(&c) <= max_chars {
            clauses.push(c);
        } else {
            for sub in split_by_delims(&c, &['，', ',', '、', '：', ':']) {
                if spoken_char_count(&sub) <= max_chars {
                    clauses.push(sub);
                } else {
                    let mut buf = String::new();
                    for ch in sub.chars() {
                        buf.push(ch);
                        if spoken_char_count(&buf) >= max_chars {
                            clauses.push(buf.trim().to_string());
                            buf.clear();
                        }
                    }
                    if !buf.trim().is_empty() {
                        clauses.push(buf.trim().to_string());
                    }
                }
            }
        }
    }
    let mut merged: Vec<String> = Vec::new();
    for seg in clauses {
        let can_merge = merged.last().is_some_and(|prev| {
            spoken_char_count(prev) + spoken_char_count(&seg) <= max_chars
                && !prev.ends_with(['。', '！', '？', '!', '?'])
        });
        if can_merge {
            if let Some(last) = merged.last_mut() {
                last.push_str(&seg);
            }
        } else {
            merged.push(seg);
        }
    }
    merged.into_iter().filter(|s| !s.trim().is_empty()).collect()
}

/// 剥离标签并按角色/旁白规则过滤（旁白强制零标签；角色支持标准清单 + 用户自定义英文表演标签）。
pub fn sanitize_line_tags(
    speaker: &str,
    raw_text: &str,
    raw_tags: &[String],
    allowed_char_tags: &HashSet<String>,
) -> (String, Vec<String>) {
    let (plain, inline_tags) = strip_brackets(raw_text);
    if is_narrator(speaker) {
        return (plain, Vec::new());
    }
    let mut kept = Vec::new();
    for t in raw_tags
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .chain(inline_tags)
    {
        let valid_custom = !t.is_empty()
            && t.len() <= 24
            && t.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '_' | '-'));
        if (allowed_char_tags.contains(&t) || valid_custom) && !kept.contains(&t) {
            kept.push(t);
        }
        if kept.len() >= 2 {
            break;
        }
    }
    (plain, kept)
}

/// 按目标 TTS 引擎生成最终朗读文本（旁白永远不带任何方括号标签）。
pub fn format_tts_text(plain_text: &str, tags: &[String], provider: &str, speaker: &str) -> String {
    let clean = plain_text.trim();
    if is_narrator(speaker) || tags.is_empty() {
        return clean.to_string();
    }
    let mapped: Vec<String> = tags
        .iter()
        .map(|t| {
            let low = t.trim().to_ascii_lowercase();
            let norm = if provider == "doubao" {
                match low.as_str() {
                    "whispering" => "whisper",
                    "laughing" => "laugh",
                    "soft tone" => "calm",
                    other => other,
                }
            } else {
                match low.as_str() {
                    "whisper" => "whispering",
                    "laugh" => "laughing",
                    other => other,
                }
            };
            format!("[{norm}]")
        })
        .collect();
    format!("{} {}", mapped.join(" "), clean)
}

pub fn looks_like_third_person_narration(speaker: &str, text: &str) -> bool {
    if is_narrator(speaker) { return false; }
    let trimmed = text.trim();
    let chars = spoken_char_count(trimmed);
    let third_cues = [
        "他把", "她把", "他低头", "她低头", "他抬头", "她抬头", "他转身", "她转身",
        "他开始", "她开始", "他攥", "她攥", "他看了", "她看了", "他伸手", "她伸手",
        "他站", "她站", "他走", "她走", "他坐", "她坐", "他深呼吸", "她深呼吸",
        "他决定", "她决定", "他认了", "她认了",
    ];
    let named_cues = [
        format!("{speaker}把"), format!("{speaker}低头"), format!("{speaker}抬头"),
        format!("{speaker}转身"), format!("{speaker}攥"), format!("{speaker}伸手"),
        format!("{speaker}深呼吸"), format!("{speaker}看"),
    ];
    if third_cues.iter().any(|c| trimmed.contains(c)) || named_cues.iter().any(|c| trimmed.contains(c)) {
        return true;
    }
    if !trimmed.contains('我') && (trimmed.starts_with('他') || trimmed.starts_with('她') || trimmed.starts_with(speaker)) {
        return true;
    }
    chars > 65 && (trimmed.contains('他') || trimmed.contains('她') || trimmed.contains(speaker))
}

/// 对有声剧本执行去重呼吸、第三人称串戏拦截、超长台词切分与 0 台词龙套剔除。
pub fn enforce_anti_breath_rules(workspace_root: &Path, mut script: AudiobookScript) -> AudiobookScript {
    let presets = load_presets(workspace_root);
    let is_full = !script.mode.eq_ignore_ascii_case("teaser");
    let max_chars = if is_full { presets.anti_breath_rules.full_narrator_sentence_chars.clamp(45, 85) } else { presets.anti_breath_rules.max_narrator_clause_chars.max(12) };
    let allowed: HashSet<String> = presets.anti_breath_rules.allowed_character_tags.into_iter().map(|s| s.to_ascii_lowercase()).collect();

    let mut clean_lines = Vec::new();
    let mut speaking_set: HashSet<String> = HashSet::new();
    let mut seen_speakers = Vec::new();

    for ln in script.lines {
        let sp = if ln.speaker.trim().is_empty() { "旁白".to_string() } else { ln.speaker.trim().to_string() };
        let mut norm_sp = if is_narrator(&sp) { "旁白".to_string() } else { sp };
        let mut inner_thought = ln.inner_thought;
        let cue = match ln.bgm_cue.trim() {
            "climax_mute" | "scene_break_silence" | "ending_return" => ln.bgm_cue.trim().to_string(),
            _ => "normal".to_string(),
        };
        let gap_ms = ln.gap_after_ms.clamp(45, 1400);
        let sfx = ln.sfx_cue.trim().to_string();
        let (plain, mut clean_tags) = sanitize_line_tags(&norm_sp, &ln.text, &ln.tags, &allowed);
        if plain.is_empty() { continue; }
        if inner_thought && looks_like_third_person_narration(&norm_sp, &plain) {
            norm_sp = "旁白".to_string();
            inner_thought = false;
            clean_tags.clear();
        }
        let verified_sfx_only = ln.sfx_only && !sfx.is_empty()
            && (is_pure_onomatopoeia_line(&plain) || plain == sfx || plain.starts_with("（音效") || plain.starts_with("[音效"));
        if !verified_sfx_only && speaking_set.insert(norm_sp.clone()) {
            seen_speakers.push(norm_sp.clone());
        }

        let safe_speed = if ln.speed <= 0.1 { 1.0 } else { ln.speed.clamp(0.75, 1.35) };
        let sfx_pos = normalize_sfx_position(&ln.sfx_position);
        let sfx_anchor = ln.sfx_anchor.trim().to_string();
        if verified_sfx_only {
            clean_lines.push(AudiobookLine {
                index: clean_lines.len(), scene: ln.scene.max(1), speaker: "旁白".to_string(),
                text: plain, tags: Vec::new(), bgm_cue: cue, sfx_cue: sfx, sfx_position: sfx_pos,
                sfx_anchor, sfx_only: true, inner_thought: false, speed: 1.0, gap_after_ms: gap_ms.max(420),
            });
        } else {
            let split_limit = if is_narrator(&norm_sp) && !inner_thought { max_chars } else { max_chars.max(60) };
            let clauses = split_narrator_text(&plain, split_limit);
            let total = clauses.len();
            let sfx_target_idx = if sfx.is_empty() { 0 } else { pick_clause_for_sfx(&clauses, &sfx, &sfx_pos, &sfx_anchor) };
            for (idx, cl) in clauses.into_iter().enumerate() {
                let attach_sfx = !sfx.is_empty() && idx == sfx_target_idx;
                clean_lines.push(AudiobookLine {
                    index: clean_lines.len(), scene: ln.scene.max(1), speaker: norm_sp.clone(),
                    text: cl, tags: if is_narrator(&norm_sp) { Vec::new() } else { clean_tags.clone() },
                    bgm_cue: if idx == 0 || cue == "scene_break_silence" { cue.clone() } else { "normal".to_string() },
                    sfx_cue: if attach_sfx { sfx.clone() } else { String::new() },
                    sfx_position: sfx_pos.clone(), sfx_anchor: if attach_sfx { sfx_anchor.clone() } else { String::new() },
                    sfx_only: false, inner_thought, speed: safe_speed,
                    gap_after_ms: if idx + 1 == total { gap_ms.max(180) } else { 145 },
                });
            }
        }
    }

    if clean_lines.len() >= 5 {
        if !clean_lines.iter().any(|l| l.bgm_cue == "climax_mute") {
            if let Some(pos) = clean_lines.iter().position(|l| {
                !is_narrator(&l.speaker) && !l.sfx_only && (l.tags.iter().any(|t| t == "shouting" || t == "angry") || l.text.contains('！'))
            }) {
                clean_lines[pos].bgm_cue = "climax_mute".to_string();
                clean_lines[pos].gap_after_ms = clean_lines[pos].gap_after_ms.max(420);
            }
        }
        if !clean_lines.iter().any(|l| l.bgm_cue == "ending_return") {
            let tail_idx = clean_lines.len().saturating_sub(2);
            clean_lines[tail_idx].bgm_cue = "ending_return".to_string();
        }
    }

    // 仅保留“旁白”和真正开口说话的角色（自动剔除全章 0 台词龙套，不浪费音色槽位）
    let mut chars_map: HashMap<String, AudiobookCharacter> = script
        .characters
        .into_iter()
        .filter(|c| {
            let n = c.name.trim();
            !n.is_empty() && (is_narrator(n) || speaking_set.contains(n))
        })
        .map(|c| (c.name.trim().to_string(), c))
        .collect();
    chars_map.entry("旁白".to_string()).or_insert_with(|| AudiobookCharacter {
        name: "旁白".to_string(),
        gender: "male".to_string(),
        role: "narrator".to_string(),
        persona: "温润沉稳的长篇有声书讲书人".to_string(),
    });
    for sp in seen_speakers {
        chars_map.entry(sp.clone()).or_insert_with(|| AudiobookCharacter {
            name: sp,
            gender: "male".to_string(),
            role: "supporting".to_string(),
            persona: "自然贴合角色性格的声线".to_string(),
        });
    }

    script.lines = clean_lines;
    script.characters = chars_map.into_values().collect();
    if script.mood.trim().is_empty() {
        script.mood = "suspense_tension".to_string();
    }
    script
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_split_narrator_and_onomatopoeia_guard() {
        let clauses = split_narrator_text(
            "[serious] 林响攥紧裤袋里的金属小方块，心跳如鼓，他只想借支笔却触发了怪物的力量。",
            22,
        );
        assert!(clauses.len() >= 2);
        assert!(clauses.iter().all(|c| !c.contains('[')));
        assert_eq!(format_tts_text("卧槽！", &["whispering".to_string()], "doubao", "贺鸣"), "[whisper] 卧槽！");
        assert_eq!(format_tts_text("林响停下脚步。", &["serious".to_string()], "doubao", "旁白"), "林响停下脚步。");
        assert!(is_pure_onomatopoeia_line("咚。"));
        assert!(is_pure_onomatopoeia_line("咚、咚、咚。"));
        assert!(!is_pure_onomatopoeia_line("他听见咚的一声倒地。"));
        assert!(looks_like_third_person_narration("陆拾", "没事没事没事。他把胶带卷揣回兜里，开始检查柜子。"));
        assert!(!looks_like_third_person_narration("陆拾", "我得赶紧算算这单能挣多少钱。"));
    }
}
