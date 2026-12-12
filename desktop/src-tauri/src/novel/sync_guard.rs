//! 零成本章节改写「待同步」追踪与角色增减检测器。
//!
//! 设计原则：
//! 1. 任何手改、润色、重写或恢复快照落盘后，仅作废对应章号的场记水位线，不擅自调用 LLM，把同步时机留给用户；
//! 2. 零 Token 确定性比对改写前后角色出场集合：仅当角色确实增减变化时才生成提醒，改错别字/微调文笔不打扰用户；
//! 3. 永不自动删除任何旧角色卡或已锁定定妆声纹，仅实时标出「未在当前正文出场」的角色，由作者决定去留。

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs;
use std::path::Path;

use crate::audiobook::anti_breath::is_narrator;
use crate::novel::storage::{atomic_write_json, list_chapter_numbers, read_json_opt};

/// 前端跨工作区展示的同步与角色变动快照。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSyncStatus {
    pub stale_archivist_chapters: Vec<u32>,
    pub stale_audiobook_chapters: Vec<u32>,
    pub absent_character_names: Vec<String>,
    pub role_change_notice: Option<String>,
}

const SPEAKER_STOPWORDS: &[&str] = &[
    "然后", "突然", "自己", "对方", "他们", "她们", "我们", "你们", "大家", "众人",
    "手机", "屏幕", "这里", "那里", "刚才", "现在", "已经", "其实", "不过", "因为",
    "所以", "但是", "如果", "这个", "那个", "什么", "怎么", "一声", "一句", "一边",
    "一下", "心里", "眼里", "手里", "嘴里", "门外", "屋里", "隔壁", "走廊", "客厅",
    "厨房", "阳台", "声音", "语气", "表情", "目光", "眉头", "嘴角", "脚步", "空气",
    "仿佛", "似乎", "好像", "立刻", "马上", "连忙", "赶紧", "缓缓", "轻轻", "猛地",
];

/// 计算章节正文规范化 SHA-256 指纹（用于比对有声剧本是否落后于最新正文）。
pub fn chapter_text_hash(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.trim().as_bytes()))
}

fn collect_known_characters(proj_dir: &Path, styled: &Value, voice_cast: &Value) -> Vec<(String, Vec<String>)> {
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    if let Some(sheets) = styled.get("character_sheets").and_then(Value::as_array) {
        for s in sheets {
            let nm = s.get("name").and_then(Value::as_str).unwrap_or("").trim();
            if nm.is_empty() || is_narrator(nm) || !seen.insert(nm.to_string()) {
                continue;
            }
            let als: Vec<String> = s
                .get("aliases")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect())
                .unwrap_or_default();
            out.push((nm.to_string(), als));
        }
    }
    if let Some(chars) = voice_cast.get("characters").and_then(Value::as_array) {
        for c in chars {
            let nm = c.get("name").and_then(Value::as_str).unwrap_or("").trim();
            if nm.is_empty() || is_narrator(nm) || !seen.insert(nm.to_string()) {
                continue;
            }
            out.push((nm.to_string(), Vec::new()));
        }
    }
    if let Some(bible) = read_json_opt(&proj_dir.join("story_bible.json")) {
        if let Some(chars) = bible.get("characters").and_then(Value::as_array) {
            for c in chars {
                let nm = c.get("name").and_then(Value::as_str).unwrap_or("").trim();
                if nm.is_empty() || is_narrator(nm) || !seen.insert(nm.to_string()) {
                    continue;
                }
                out.push((nm.to_string(), Vec::new()));
            }
        }
    }
    out
}

fn appears_in_text(text: &str, name: &str, aliases: &[String]) -> bool {
    text.contains(name) || aliases.iter().any(|a| !a.is_empty() && text.contains(a.as_str()))
}

fn extract_unknown_speakers(text: &str, known_tokens: &HashSet<String>) -> Vec<String> {
    let Ok(re) = Regex::new(r"(?:^|[，。！？\s“”「」『』])([\u{4e00}-\u{9fff}]{2,4})(?:冷笑|笑道|问道|喊道|说道|开口|低声|嘟囔|骂道|轻声|沉声|发来消息|打来电话|说：|道：)") else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for cap in re.captures_iter(text) {
        let Some(cand) = cap.get(1).map(|m| m.as_str().trim()) else { continue };
        if SPEAKER_STOPWORDS.contains(&cand) || known_tokens.contains(cand) {
            continue;
        }
        if known_tokens.iter().any(|k| k.contains(cand) || cand.contains(k.as_str())) {
            continue;
        }
        if !found.iter().any(|x| x == cand) {
            found.push(cand.to_string());
        }
        if found.len() >= 4 {
            break;
        }
    }
    found
}

/// 改写/保存/恢复章节后：将改动章号标为「场记待同步」，并在检测到角色增减变动时写入提示。
pub fn record_chapter_edit_and_detect_role_diff(
    proj_dir: &Path,
    changed_chapters: &[u32],
    old_combined_text: &str,
) {
    if changed_chapters.is_empty() {
        return;
    }
    // 1. 将被改写章号移出场记 synced_chapters（不擅自跑 LLM，交由用户决定同步时机）
    let ledger_path = proj_dir.join("drama").join("archivist_ledger.json");
    if let Some(mut ledger) = read_json_opt(&ledger_path) {
        if let Some(arr) = ledger.get_mut("synced_chapters").and_then(Value::as_array_mut) {
            arr.retain(|v| v.as_u64().map(|n| !changed_chapters.contains(&(n as u32))).unwrap_or(true));
        }
        let _ = atomic_write_json(&ledger_path, &ledger);
    }

    // 2. 零 Token 检测改写前后角色出场差异
    let mut new_combined = String::new();
    for &ch in changed_chapters {
        if let Ok(txt) = fs::read_to_string(proj_dir.join("chapters").join(format!("ch_{ch:03}.md"))) {
            new_combined.push_str(&txt);
            new_combined.push('\n');
        }
    }
    let styled = read_json_opt(&proj_dir.join("drama").join("styled_assets.json")).unwrap_or_else(|| json!({}));
    let voice_cast = read_json_opt(&proj_dir.join("drama").join("voice_casting.json")).unwrap_or_else(|| json!({}));
    let known = collect_known_characters(proj_dir, &styled, &voice_cast);

    let mut known_tokens: HashSet<String> = HashSet::new();
    let mut removed: Vec<String> = Vec::new();
    let mut newly_appeared: Vec<String> = Vec::new();
    for (nm, als) in &known {
        known_tokens.insert(nm.clone());
        for a in als { known_tokens.insert(a.clone()); }
        let was_in = appears_in_text(old_combined_text, nm, als);
        let now_in = appears_in_text(&new_combined, nm, als);
        if was_in && !now_in {
            removed.push(nm.clone());
        } else if !was_in && now_in {
            newly_appeared.push(nm.clone());
        }
    }
    let old_unknown: HashSet<String> = extract_unknown_speakers(old_combined_text, &known_tokens).into_iter().collect();
    let new_unknown: Vec<String> = extract_unknown_speakers(&new_combined, &known_tokens)
        .into_iter()
        .filter(|s| !old_unknown.contains(s))
        .collect();

    let notice_path = proj_dir.join("drama").join("sync_notice.json");
    if removed.is_empty() && newly_appeared.is_empty() && new_unknown.is_empty() {
        let _ = fs::remove_file(&notice_path);
        return;
    }

    let mut parts = Vec::new();
    if !new_unknown.is_empty() {
        parts.push(format!("疑似新增角色：{}", new_unknown.join("、")));
    }
    if !newly_appeared.is_empty() {
        parts.push(format!("本章新登场：{}", newly_appeared.join("、")));
    }
    if !removed.is_empty() {
        parts.push(format!("本章已减少出场：{}", removed.join("、")));
    }
    let ch_label = if changed_chapters.len() == 1 {
        format!("第 {} 章", changed_chapters[0])
    } else {
        format!("第 {}～{} 章", changed_chapters[0], changed_chapters[changed_chapters.len() - 1])
    };
    let msg = format!(
        "{ch_label}改写检测到角色变化（{}）。已标记为「待同步」，确认满意后可前往 ④ 设定中心点击「专职场记补全」同步，未出场角色不会自动删除。",
        parts.join("；")
    );
    let _ = fs::create_dir_all(proj_dir.join("drama"));
    let _ = atomic_write_json(&notice_path, &json!({ "notice": msg, "chapters": changed_chapters }));
}

/// 用户主动同步场记后清空待同步提示。
pub fn clear_role_change_notice(proj_dir: &Path) {
    let _ = fs::remove_file(proj_dir.join("drama").join("sync_notice.json"));
}

/// 实时计算项目当前的待同步章号、过期有声剧本章号、全书 0 出场角色与角色变动提醒。
pub fn compute_project_sync_status(
    proj_dir: &Path,
    styled_assets: &Value,
    voice_cast: &Value,
) -> ProjectSyncStatus {
    let all_chapters = list_chapter_numbers(proj_dir);
    if all_chapters.is_empty() {
        return ProjectSyncStatus::default();
    }

    let mut all_text = String::new();
    let mut chapter_hashes = Vec::new();
    for &n in &all_chapters {
        if crate::file_job::checkpoint(0, 1).is_err() { return ProjectSyncStatus::default(); }
        let txt = fs::read_to_string(proj_dir.join("chapters").join(format!("ch_{n:03}.md"))).unwrap_or_default();
        chapter_hashes.push((n, chapter_text_hash(&txt)));
        all_text.push_str(&txt);
        all_text.push('\n');
    }

    let ledger_path = proj_dir.join("drama").join("archivist_ledger.json");
    let has_drama_assets = ledger_path.is_file()
        || proj_dir.join("drama").join("styled_assets.json").is_file()
        || proj_dir.join("drama").join("voice_casting.json").is_file();
    let synced_set: HashSet<u32> = read_json_opt(&ledger_path)
        .and_then(|d| d.get("synced_chapters").and_then(Value::as_array).cloned())
        .map(|a| a.iter().filter_map(Value::as_u64).map(|x| x as u32).collect())
        .unwrap_or_default();
    let stale_archivist_chapters: Vec<u32> = if has_drama_assets {
        all_chapters.iter().copied().filter(|n| !synced_set.contains(n)).collect()
    } else {
        Vec::new()
    };

    let mut stale_audiobook_chapters = Vec::new();
    for (n, cur_hash) in &chapter_hashes {
        if crate::file_job::checkpoint(0, 1).is_err() { return ProjectSyncStatus::default(); }
        let script_path = proj_dir.join("audiobooks").join(format!("ch_{n:03}")).join("script.json");
        if let Some(sc) = read_json_opt(&script_path) {
            let saved_hash = sc.get("sourceChapterHash").and_then(Value::as_str).unwrap_or("").trim();
            if !saved_hash.is_empty() && saved_hash != cur_hash.as_str() {
                stale_audiobook_chapters.push(*n);
            }
        }
    }

    let mut absent_character_names = Vec::new();
    let mut seen_absent = HashSet::new();
    for (nm, als) in collect_known_characters(proj_dir, styled_assets, voice_cast) {
        if !appears_in_text(&all_text, &nm, &als) && seen_absent.insert(nm.clone()) {
            absent_character_names.push(nm);
        }
    }

    let role_change_notice = read_json_opt(&proj_dir.join("drama").join("sync_notice.json"))
        .and_then(|v| v.get("notice").and_then(Value::as_str).map(String::from));

    ProjectSyncStatus {
        stale_archivist_chapters,
        stale_audiobook_chapters,
        absent_character_names,
        role_change_notice,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_role_diff_detects_removed_and_silent_on_typo_edit() {
        let base = std::env::temp_dir().join(format!("nw_sync_guard_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("chapters")).unwrap();
        fs::create_dir_all(base.join("drama")).unwrap();
        fs::write(base.join("drama/styled_assets.json"), r#"{"character_sheets":[{"name":"陆拾","aliases":[]},{"name":"赵磊","aliases":[]}]}"#).unwrap();
        fs::write(base.join("drama/archivist_ledger.json"), r#"{"synced_chapters":[1]}"#).unwrap();

        // 1) Typo-only edit: NO role change -> NO notice!
        let old1 = "陆拾看着赵磊叹了口气。";
        fs::write(base.join("chapters/ch_001.md"), "陆拾看着赵磊轻轻叹了口气。").unwrap();
        record_chapter_edit_and_detect_role_diff(&base, &[1], old1);
        let st1 = compute_project_sync_status(&base, &read_json_opt(&base.join("drama/styled_assets.json")).unwrap(), &json!({}));
        assert!(st1.role_change_notice.is_none());
        assert_eq!(st1.stale_archivist_chapters, vec![1]);
        assert!(st1.absent_character_names.is_empty());

        // 2) Rewrite removes 赵磊 and adds 周律师 -> notice fires & 赵磊 marked absent!
        fs::write(base.join("chapters/ch_001.md"), "陆拾推开门。周律师冷笑道：“签字吧。”").unwrap();
        record_chapter_edit_and_detect_role_diff(&base, &[1], old1);
        let st2 = compute_project_sync_status(&base, &read_json_opt(&base.join("drama/styled_assets.json")).unwrap(), &json!({}));
        let msg = st2.role_change_notice.expect("should emit role change notice");
        assert!(msg.contains("赵磊") && msg.contains("周律师"));
        assert_eq!(st2.absent_character_names, vec!["赵磊"]);
        let _ = fs::remove_dir_all(&base);
    }
}
