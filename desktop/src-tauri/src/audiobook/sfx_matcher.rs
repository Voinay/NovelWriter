//! 精选物理拟音音效库（Foley SFX）检索与清单驱动精准匹配引擎。
//!
//! 优先读取 `sfx_library/manifest.json`（每种音效仅保留 1 条标准化素材，零歧义、同动作可自然复用）；
//! 若用户指向自定义目录无 manifest，则回退至严格目录扫描，宁缺毋滥绝不跨动作误配。

use serde::Deserialize;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_manifest_style_matching_no_cross_mismatch() {
        let entries = vec![
            SfxEntry {
                name: "敲木门".into(),
                rel: "01_门窗室内/敲木门.mp3".into(),
                path: PathBuf::from("敲木门.mp3"),
                kind: "oneshot".into(),
                triggers: vec!["敲门".into(), "后门敲响".into()],
            },
            SfxEntry {
                name: "木门打开".into(),
                rel: "01_门窗室内/木门打开.mp3".into(),
                path: PathBuf::from("木门打开.mp3"),
                kind: "oneshot".into(),
                triggers: vec!["开门".into(), "拉开门".into()],
            },
            SfxEntry {
                name: "深沉重音_咚".into(),
                rel: "07_奇幻悬疑/深沉重音_咚.mp3".into(),
                path: PathBuf::from("深沉重音_咚.mp3"),
                kind: "oneshot".into(),
                triggers: vec!["咚".into(), "闷响".into()],
            },
        ];
        assert_eq!(match_foley_sfx("后门敲响", &entries).unwrap().name, "敲木门");
        assert_eq!(match_foley_sfx("拉开门", &entries).unwrap().name, "木门打开");
        assert_eq!(match_foley_sfx("咚", &entries).unwrap().name, "深沉重音_咚");
        assert!(match_foley_sfx("外星飞船降落", &entries).is_none());
    }
}
