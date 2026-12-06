//! 精选物理拟音音效库（Foley SFX）检索与清单驱动精准匹配引擎。
//!
//! 优先读取 `sfx_library/manifest.json`（每种音效仅保留 1 条标准化素材，零歧义、同动作可自然复用）；
//! 若用户指向自定义目录无 manifest，则回退至严格目录扫描，宁缺毋滥绝不跨动作误配。

use serde::Deserialize;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

use crate::audiobook::catalog::load_presets;

const SFX_EXTS: &[&str] = &["mp3", "wav", "m4a", "flac", "ogg"];

#[derive(Debug, Clone)]
pub struct SfxEntry {
    pub name: String,
    pub rel: String,
    pub path: PathBuf,
    pub kind: String,
    pub triggers: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct ManifestFile {
    #[serde(default)]
    items: Vec<ManifestItem>,
}

#[derive(Debug, Deserialize)]
struct ManifestItem {
    name: String,
    file: String,
    #[serde(default = "default_kind")]
    kind: String,
    #[serde(default)]
    triggers: Vec<String>,
}

fn default_kind() -> String {
    "oneshot".to_string()
}

fn collect_sfx_files(dir: &Path, root: &Path, banned: &[String], out: &mut Vec<SfxEntry>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let p = entry.path();
        let Some(fname) = p.file_name().and_then(|s| s.to_str()) else { continue };
        if fname.starts_with('.') { continue; }
        let rel = p.strip_prefix(root).unwrap_or(&p).to_string_lossy().replace('\\', "/");
        if banned.iter().any(|b| rel.contains(b.as_str())) { continue; }
        if p.is_dir() {
            collect_sfx_files(&p, root, banned, out);
            continue;
        }
        let ext = p.extension().and_then(|s| s.to_str()).map(|s| s.to_ascii_lowercase()).unwrap_or_default();
        if SFX_EXTS.contains(&ext.as_str()) {
            let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or(fname).to_string();
            out.push(SfxEntry {
                name: stem.clone(),
                rel,
                path: p,
                kind: "oneshot".to_string(),
                triggers: vec![stem],
            });
        }
    }
}

/// 扫描物理拟音音效库（优先读取 `manifest.json` 精准清单，支持无缝回退自定义目录）。
pub fn scan_foley_sfx_library(workspace_root: &Path, sfx_dir: &Path) -> Vec<SfxEntry> {
    if !sfx_dir.is_dir() {
        return Vec::new();
    }
    let manifest_path = sfx_dir.join("manifest.json");
    if let Ok(raw) = fs::read_to_string(&manifest_path) {
        if let Ok(parsed) = serde_json::from_str::<ManifestFile>(&raw) {
            let mut out = Vec::new();
            for it in parsed.items {
                let p = sfx_dir.join(&it.file);
                if p.is_file() {
                    out.push(SfxEntry {
                        name: it.name,
                        rel: it.file,
                        path: p,
                        kind: it.kind,
                        triggers: it.triggers,
                    });
                }
            }
            if !out.is_empty() {
                return out;
            }
        }
    }
    let presets = load_presets(workspace_root);
    let mut out = Vec::new();
    collect_sfx_files(sfx_dir, sfx_dir, &presets.sfx_banned_keywords, &mut out);
    out.sort_by(|a, b| a.rel.cmp(&b.rel));
    out
}

/// 生成供 LLM 标注器直接选用的标准音效名清单（零编造、零错配）。
pub fn format_sfx_catalog_for_prompt(entries: &[SfxEntry]) -> String {
    if entries.is_empty() {
        return String::new();
    }
    entries
        .iter()
        .take(90)
        .map(|e| e.name.as_str())
        .collect::<Vec<_>>()
        .join("、")
}

/// 高置信度精准匹配本地 Foley 音效（同动作允许复用；无精准命中返回 None，绝不乱凑数）。
pub fn match_foley_sfx(cue: &str, entries: &[SfxEntry]) -> Option<SfxEntry> {
    let clean = cue.trim();
    if clean.is_empty() || clean.eq_ignore_ascii_case("none") || entries.is_empty() {
        return None;
    }

    let mut best: Option<(i32, &SfxEntry)> = None;
    for e in entries {
        let mut score = 0i32;
        if e.name == clean {
            score = 100;
        } else if e.triggers.iter().any(|t| t == clean) {
            score = 90;
        } else if clean.contains(&e.name) || e.name.contains(clean) {
            score = 70;
        } else {
            for t in &e.triggers {
                if !t.is_empty() && (clean.contains(t.as_str()) || (clean.chars().count() >= 2 && t.contains(clean))) {
                    score = score.max(if t.chars().count() >= 2 { 60 } else { 40 });
                }
            }
        }
        if score >= 40 && best.map(|(bs, _)| score > bs).unwrap_or(true) {
            best = Some((score, e));
        }
    }
    best.map(|(_, e)| e.clone())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SfxPlacement {
    pub offset_ms: u64,
    pub pre_roll_ms: u64,
    pub position_label: String,
}

/// 规范化音效落点模式：`auto`（默认智能对齐）/ `start` / `middle` / `end`。
pub fn normalize_sfx_position(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "start" => "start".to_string(),
        "middle" | "mid" => "middle".to_string(),
        "end" => "end".to_string(),
        _ => "auto".to_string(),
    }
}

/// 解析 LLM 输出的 `sfx_cues` 条目：兼容纯字符串 `"敲木门"` 与结构化 `{"cue":"猫叫","pos":"middle","anchor":"野猫叫"}`。
pub fn parse_sfx_cue_value(val: Option<&Value>) -> (String, String, String) {
    let Some(v) = val else {
        return (String::new(), "auto".to_string(), String::new());
    };
    if let Some(s) = v.as_str() {
        return (s.trim().to_string(), "auto".to_string(), String::new());
    }
    if let Some(obj) = v.as_object() {
        let cue = obj.get("cue").or_else(|| obj.get("name")).and_then(Value::as_str).unwrap_or("").trim().to_string();
        let pos = obj.get("pos").or_else(|| obj.get("position")).and_then(Value::as_str).map(normalize_sfx_position).unwrap_or_else(|| "auto".to_string());
        let anchor = obj.get("anchor").and_then(Value::as_str).unwrap_or("").trim().to_string();
        return (cue, pos, anchor);
    }
    (String::new(), "auto".to_string(), String::new())
}

fn fallback_action_keywords(cue: &str) -> Vec<&'static str> {
    let mut out = Vec::new();
    if cue.contains('门') { out.extend(["推门", "开门", "关门", "拉门", "敲门", "叩门", "拍门", "摔门", "合上门", "门响", "门开", "门关"]); }
    if cue.contains('锁') || cue.contains("钥匙") { out.extend(["钥匙", "拧开", "开锁", "反锁", "门锁", "咔哒", "磕了一下", "磕"]); }
    if cue.contains('钟') { out.extend(["\"当\"", "“当”", "报时", "钟声", "响了一声", "滴答", "当"]); }
    if cue.contains('猫') { out.extend(["野猫叫", "猫叫", "野猫", "喵"]); }
    if cue.contains('狗') || cue.contains('犬') { out.extend(["狗叫", "狂吠", "汪"]); }
    if cue.contains('灯') || cue.contains("开关") { out.extend(["关灯", "开灯", "按开关", "开关", "熄灯"]); }
    if cue.contains('杯') || cue.contains('碗') { out.extend(["叮叮当当", "杯子", "碗筷", "碰杯", "摔杯", "砸一地"]); }
    if cue.contains("拉链") { out.extend(["拉链", "刺啦", "拉开", "拉上"]); }
    if cue.contains("手机") || cue.contains("消息") || cue.contains("提示") { out.extend(["亮了", "提示音", "消息", "震动", "响了", "叮", "手机"]); }
    if cue.contains('水') || cue.contains('雨') { out.extend(["水管", "水滴", "烧水", "滴答", "流水", "下雨", "雨声", "咣"]); }
    if cue.contains("脚步") || cue.contains('走') || cue.contains('跑') { out.extend(["弹射", "冲出", "脚步", "迈", "跑", "走", "踩", "踏"]); }
    if cue.contains("金属") || cue.contains('撞') || cue.contains('坠') || cue.contains("重物") || cue.contains('拍') || cue.contains('敲') {
        out.extend(["一屁股坐", "拍在", "坐上", "磕在", "撞翻", "砸一地", "撞", "摔", "砸", "磕", "拍", "咣", "砰", "咚"]);
    }
    if cue.contains('纸') || cue.contains('书') || cue.contains('撕') || cue.contains("胶带") { out.extend(["撕开", "翻页", "翻书", "胶带", "纸"]); }
    if cue.contains('风') || cue.contains('雷') { out.extend(["打雷", "惊雷", "呼啸", "雷声", "狂风", "风吹"]); }
    out
}

fn match_char_ratio(text: &str, needle: &str) -> Option<f64> {
    let n = needle.trim();
    if n.is_empty() { return None; }
    let byte_idx = text.find(n)?;
    let char_idx = text[..byte_idx].chars().count();
    let total = text.trim_end_matches(['。', '！', '？', '!', '?', '…', '—', '”', '"', ' ']).chars().count().max(1);
    Some((char_idx as f64 / total as f64).clamp(0.0, 0.94))
}

/// 在台词文本中查找音效触发词对应的字符位置比例（0.0 = 句首，0.5 = 句中，0.85+ = 句末）。
pub fn find_sfx_trigger_ratio(text: &str, cue: &str, entry: Option<&SfxEntry>, anchor: &str) -> Option<f64> {
    if text.trim().is_empty() { return None; }
    if let Some(r) = match_char_ratio(text, anchor) {
        return Some(r);
    }
    let mut terms: Vec<&str> = Vec::new();
    if let Some(e) = entry {
        terms.push(e.name.as_str());
        for part in e.name.split('_') { if part.chars().count() >= 2 { terms.push(part); } }
        for t in &e.triggers { terms.push(t.as_str()); }
    }
    terms.push(cue.trim());
    for part in cue.split('_') { if part.chars().count() >= 2 { terms.push(part); } }
    terms.sort_by(|a, b| b.chars().count().cmp(&a.chars().count()));
    for t in terms {
        if let Some(r) = match_char_ratio(text, t) {
            return Some(r);
        }
    }
    for kw in fallback_action_keywords(cue) {
        if let Some(r) = match_char_ratio(text, kw) {
            return Some(r);
        }
    }
    None
}

/// 长句切分时，选择真正包含音效动作词的子句索引（防止音效误挂到不相关的第一句）。
pub fn pick_clause_for_sfx(clauses: &[String], cue: &str, pos: &str, anchor: &str) -> usize {
    if clauses.len() <= 1 { return 0; }
    match pos {
        "start" => 0,
        "end" => clauses.len() - 1,
        "middle" => clauses.len() / 2,
        _ => clauses
            .iter()
            .position(|cl| find_sfx_trigger_ratio(cl, cue, None, anchor).is_some())
            .unwrap_or(0),
    }
}

/// 根据显式位置模式与动作词占比计算精准音效落点毫秒偏移。
pub fn resolve_sfx_placement(
    text: &str,
    cue: &str,
    pos: &str,
    anchor: &str,
    entry: &SfxEntry,
    line_dur_ms: u64,
) -> SfxPlacement {
    let norm_pos = normalize_sfx_position(pos);
    let ratio_opt = find_sfx_trigger_ratio(text, cue, Some(entry), anchor);
    match norm_pos.as_str() {
        "start" => SfxPlacement { offset_ms: 0, pre_roll_ms: 90, position_label: "句首".into() },
        "middle" => {
            let r = ratio_opt.filter(|v| (0.15..=0.80).contains(v)).unwrap_or(0.46);
            SfxPlacement {
                offset_ms: ((line_dur_ms as f64) * r).round() as u64,
                pre_roll_ms: 60,
                position_label: format!("句中{}%", (r * 100.0).round() as u32),
            }
        }
        "end" => {
            let r = ratio_opt.filter(|v| *v >= 0.55).unwrap_or(0.86);
            let raw_off = ((line_dur_ms as f64) * r).round() as u64;
            let off = raw_off.min(line_dur_ms.saturating_sub(100));
            SfxPlacement {
                offset_ms: off,
                pre_roll_ms: 40,
                position_label: format!("句尾{}%", (r * 100.0).round() as u32),
            }
        }
        _ => {
            if let Some(r) = ratio_opt {
                let pct = (r * 100.0).round() as u32;
                let (pre_roll, lbl) = if r <= 0.14 {
                    (80, if pct == 0 { "句首".into() } else { format!("句首{pct}%") })
                } else if r >= 0.72 {
                    (50, format!("句尾{pct}%"))
                } else {
                    (60, format!("句中{pct}%"))
                };
                SfxPlacement {
                    offset_ms: ((line_dur_ms as f64) * r).round() as u64,
                    pre_roll_ms: pre_roll,
                    position_label: lbl,
                }
            } else {
                SfxPlacement { offset_ms: 0, pre_roll_ms: 80, position_label: "句首".into() }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_manifest_style_matching_no_cross_mismatch() {
        let entries = vec![
            SfxEntry { name: "敲木门".into(), rel: "01_门窗室内/敲木门.mp3".into(), path: PathBuf::from("敲木门.mp3"), kind: "oneshot".into(), triggers: vec!["敲门".into(), "后门敲响".into()] },
            SfxEntry { name: "木门打开".into(), rel: "01_门窗室内/木门打开.mp3".into(), path: PathBuf::from("木门打开.mp3"), kind: "oneshot".into(), triggers: vec!["开门".into(), "拉开门".into()] },
            SfxEntry { name: "深沉重音_咚".into(), rel: "07_奇幻悬疑/深沉重音_咚.mp3".into(), path: PathBuf::from("深沉重音_咚.mp3"), kind: "oneshot".into(), triggers: vec!["咚".into(), "闷响".into()] },
        ];
        assert_eq!(match_foley_sfx("后门敲响", &entries).unwrap().name, "敲木门");
        assert_eq!(match_foley_sfx("拉开门", &entries).unwrap().name, "木门打开");
        assert_eq!(match_foley_sfx("咚", &entries).unwrap().name, "深沉重音_咚");
        assert!(match_foley_sfx("外星飞船降落", &entries).is_none());
    }

    #[test]
    fn test_sfx_auto_placement_start_middle_end() {
        let cat = SfxEntry { name: "猫叫".into(), rel: "猫叫.mp3".into(), path: PathBuf::from("猫叫.mp3"), kind: "oneshot".into(), triggers: vec!["猫叫".into(), "野猫".into()] };
        let lamp = SfxEntry { name: "电灯开关".into(), rel: "灯.mp3".into(), path: PathBuf::from("灯.mp3"), kind: "oneshot".into(), triggers: vec!["关灯".into()] };
        assert_eq!(resolve_sfx_placement("关灯。睡袋铺在客厅地板上。", "电灯开关", "auto", "", &lamp, 4000).offset_ms, 0);
        let mid = resolve_sfx_placement("安静了十分钟。窗外有野猫叫了两声，然后也没了。", "猫叫", "auto", "", &cat, 4000);
        assert!(mid.offset_ms >= 1500 && mid.offset_ms <= 2400 && mid.position_label.starts_with("句中"));
        let end = resolve_sfx_placement("前面全是铺垫，最后一声猫叫。", "猫叫", "auto", "", &cat, 4000);
        assert!(end.offset_ms >= 2800 && end.position_label.starts_with("句尾"));
        assert_eq!(parse_sfx_cue_value(Some(&serde_json::json!({"cue": "猫叫", "pos": "middle", "anchor": "野猫"}))), ("猫叫".into(), "middle".into(), "野猫".into()));
    }
}
