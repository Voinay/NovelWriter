//! v2 结构化 Pass-2B 严格批校验、共享机器标记/锁定引用守卫与全段裸复写对白检测器。
//!
//! 关键不变量：
//! 1. v2 批次严格拒绝纯 `prompt`、混合 `prompt+shots`、双类型 segment（同时含 ref+voice）、纯声音无画面镜、缺镜错镜及模型文本偷插机器标记；
//! 2. 编译与终审共用同一套授权资产表核验：非定义段禁出现 `@drama{...}`，全部 `@drama{...}` 与 `<Subject N>` 须归属已确认资产集合且不违禁入/入场场景；
//! 3. 裸复写对白检测覆盖全段（`summary`/`retention_analysis`/`detailed_description`/`overall_soundscape`），支持短中文、英文词边界与真实书写载体豁免。

pub(in crate::drama) mod visibility;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use crate::drama::episode_verifier::parse_token_id_and_kind;

fn diegetic_surface_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(concat!(
            r"(?i)(?:written|printed|carved|stamped|engraved|inscribed|typed|reads|reading|labeled|titled)",
            r"\s+(?:on|across|in|at)?\s*(?:the\s+|a\s+)?",
            r"(?:paper|sign|note|letter|contract|document|page|screen|board|card|envelope|wall|plaque|tag|book|label|receipt|ledger)\b|",
            r"(?:the\s+|a\s+)?(?:paper|sign|note|letter|contract|document|page|screen|board|card|envelope|wall|plaque|tag|book|label|receipt|ledger)\s+(?:reads|says|shows|bears)\b|",
            r"(?:纸上|字迹|写着|印着|刻着|牌子上|招牌上|便签上|合同上|文件上|屏幕显示|签字栏|纸条上|信封上|墙上写着)"
        )).unwrap()
    })
}

fn speech_framing_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"(?i)(?:says|said|whispers|whispered|shouts|shouted|yells|yelled|mutters|muttered|asks|asked|replies|replied|calls|called|speaks|spoke|murmurs|murmured|exclaims|cries|echoes|repeating|repeats)\s*[:,"'“”「」]?\s*$|[:,"'“「]\s*$"#).unwrap()
    })
}

fn strip_dialogue_and_tokens(text: &str) -> String {
    static DLG: OnceLock<Regex> = OnceLock::new();
    static TOK: OnceLock<Regex> = OnceLock::new();
    let no_dlg = DLG.get_or_init(|| Regex::new(r"(?is)<d>.*?</d>").unwrap()).replace_all(text, "");
    TOK.get_or_init(|| Regex::new(r"@drama\{[^}]*\}").unwrap()).replace_all(&no_dlg, "").into_owned()
}

fn scannable_prose_sections(prompt: &str) -> String {
    let mut kept = Vec::new();
    let mut in_defs = false;
    for line in prompt.lines() {
        let t = line.trim_start();
        if t.starts_with("subject_definitions:") { in_defs = true; continue; }
        if ["summary:", "retention_analysis:", "detailed_description:", "overall_soundscape:", "non_diegetic_music:"]
            .iter().any(|p| t.starts_with(p))
        {
            in_defs = false;
        }
        if !in_defs {
            let body = ["summary:", "retention_analysis:", "detailed_description:", "overall_soundscape:", "non_diegetic_music:"]
                .iter().find_map(|pfx| t.strip_prefix(pfx)).unwrap_or(line);
            kept.push(body);
        }
    }
    strip_dialogue_and_tokens(&kept.join("\n"))
}

/// 拦截模型自由文本字段中的机器控制标记（`@drama{`、`<Subject`、`<d>`、`</d>`、`<scenetrans>`、`[Shot`、`[[V`、`(S#)`）。
pub(in crate::drama) fn reject_embedded_machine_tags(field: &str, text: &str) -> Result<(), String> {
    static SPK: OnceLock<Regex> = OnceLock::new();
    static SUBJ: OnceLock<Regex> = OnceLock::new();
    let low = text.to_ascii_lowercase();
    if low.contains("@drama{")
        || SUBJ.get_or_init(|| Regex::new(r"(?i)<\s*subject\b").unwrap()).is_match(text)
        || low.contains("<d>") || low.contains("</d>") || low.contains("<scenetrans>")
        || low.contains("[shot") || text.contains("[[V")
        || SPK.get_or_init(|| Regex::new(r"\(S\d+\)").unwrap()).is_match(text)
    {
        return Err(format!("{field} 含非法机器控制/资产标记，须走结构化 ref/voice 字段"));
    }
    Ok(())
}

/// 全段裸复写对白检测：覆盖摘要、保持说明、动作正文与现场声段；保留合法复诵与真实书写载体文字。
pub(in crate::drama) fn detect_bare_duplicate_dialogue(block: &Value, prompt: &str) -> Vec<String> {
    let prose = scannable_prose_sections(prompt);
    if prose.trim().is_empty() { return Vec::new(); }
    let mut candidates: Vec<&str> = Vec::new();
    for line in block["dialogue_lines"].as_array().into_iter().flatten() {
        if let Some(s) = line["line"].as_str() { candidates.push(s); }
    }
    for shot in block["camera_shots"].as_array().into_iter().flatten() {
        for v in shot["voices"].as_array().into_iter().flatten() {
            if let Some(s) = v["text"].as_str() { candidates.push(s); }
        }
    }
    let mut seen = HashSet::new();
    let mut issues = Vec::new();
    for raw in candidates {
        let core = raw.trim().trim_matches(&['“', '”', '"', '\'', '「', '」', '『', '』'][..]);
        let cjk_cnt = core.chars().filter(|c| ('\u{4E00}'..='\u{9FFF}').contains(c)).count();
        let ascii_words: Vec<&str> = core.split(|c: char| !c.is_ascii_alphanumeric() && c != '\'').filter(|w| !w.is_empty()).collect();
        let is_latin_only = cjk_cnt == 0;
        if is_latin_only { if ascii_words.is_empty() || core.chars().count() < 3 { continue; } } else if cjk_cnt < 2 { continue; }
        if !seen.insert(core.to_string()) { continue; }
        let mut search_from = 0usize;
        while let Some(rel) = prose[search_from..].find(core) {
            let (at, end) = (search_from + rel, search_from + rel + core.len());
            search_from = end;
            if is_latin_only {
                let prev_ok = prose[..at].chars().next_back().is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '_'));
                let next_ok = prose[end..].chars().next().is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '_'));
                if !prev_ok || !next_ok { continue; }
            }
            let ctx_start = prose[..at].char_indices().rev().nth(55).map_or(0, |(i, _)| i);
            let ctx_before = &prose[ctx_start..at];
            if diegetic_surface_re().is_match(ctx_before) { continue; }
            if is_latin_only && ascii_words.len() == 1 {
                let quoted = matches!(prose[..at].chars().next_back(), Some('"' | '\'' | '“' | '「'))
                    && matches!(prose[end..].chars().next(), Some('"' | '\'' | '”' | '」'));
                if !quoted && !speech_framing_re().is_match(ctx_before) { continue; }
            }
            issues.push(format!("正文/声音段 <d> 之外出现裸复写对白「{core}」"));
            break;
        }
    }
    issues
}

/// 校验单个 v2 segment：纯字符串须无机器标记；对象须且仅含单一 `ref` 或 `voice` 非空字符串字段。
pub(in crate::drama) fn validate_v2_segment(seg: &Value, shot_no: u64) -> Result<bool, String> {
    if let Some(s) = seg.as_str() {
        reject_embedded_machine_tags(&format!("v2 镜 {shot_no} segments"), s)?;
        return Ok(!s.trim().is_empty());
    }
    let Some(obj) = seg.as_object() else {
        return Err(format!("v2 镜 {shot_no} 包含不支持的 segment 项"));
    };
    if obj.len() != 1 {
        return Err(format!("v2 镜 {shot_no} segment 对象只能含单一 ref 或 voice 字段，禁止双类型混写"));
    }
    if let Some(r) = obj.get("ref").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
        reject_embedded_machine_tags(&format!("v2 镜 {shot_no} ref"), r)?;
        return Ok(true);
    }
    if let Some(v) = obj.get("voice").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
        if v.contains("@drama{") || v.contains("<d>") {
            return Err(format!("v2 镜 {shot_no} voice 槽位含非法标记"));
        }
        return Ok(false);
    }
    Err(format!("v2 镜 {shot_no} segment 对象须为非空 ref 或 voice"))
}

/// Pass-2B v2 `checked_json` 严格结构守卫：拒绝纯 `prompt`、混合 `prompt+shots`、双类型 segment、纯声音无画面镜与偷插标记。
pub(in crate::drama) fn validate_v2_batch_response(doc: &mut Value) -> Result<(), String> {
    if let Some(arr) = doc.as_array_mut() {
        if arr.is_empty() { return Err("v2 Pass-2B 返回空数组".into()); }
        *doc = json!({"blocks": std::mem::take(arr)});
    } else if doc.is_object() && doc.get("blocks").is_none() && doc.get("shots").is_some() {
        *doc = json!({"blocks": [doc.take()]});
    }
    let Some(blocks) = doc.get("blocks").and_then(Value::as_array).filter(|a| !a.is_empty()) else {
        return Err("v2 Pass-2B 缺少非空 blocks 数组".into());
    };
    for (i, row) in blocks.iter().enumerate() {
        if row.get("prompt").is_some() || row.get("prompt_prefix").is_some() {
            return Err(format!("v2 第 {} 项包含旧版 prompt 字段（禁止纯 prompt 或混合 prompt+shots 回包）", i + 1));
        }
        if !row["block_index"].as_u64().is_some_and(|n| n > 0) {
            return Err(format!("v2 第 {} 项缺少正整数 block_index", i + 1));
        }
        for key in ["summary", "overall_soundscape"] {
            if let Some(s) = row.get(key).and_then(Value::as_str) {
                reject_embedded_machine_tags(&format!("v2 第 {} 项 {key}", i + 1), s)?;
            }
        }
        if let Some(notes) = row.get("retention_notes").and_then(Value::as_object) {
            for (k, v) in notes {
                if let Some(s) = v.as_str() { reject_embedded_machine_tags(&format!("v2 第 {} 项 retention_notes.{k}", i + 1), s)?; }
            }
        }
        let Some(shots) = row["shots"].as_array().filter(|a| !a.is_empty()) else {
            return Err(format!("v2 第 {} 项缺少非空 shots 数组", i + 1));
        };
        for s in shots {
            let Some(sno) = s["shot"].as_u64().filter(|&n| n > 0) else {
                return Err(format!("v2 第 {} 项含无效 shot 序号", i + 1));
            };
            let Some(segs) = s["segments"].as_array().filter(|a| !a.is_empty()) else {
                return Err(format!("v2 第 {} 项镜 {sno} 缺少非空 segments", i + 1));
            };
            let mut has_visual = false;
            for seg in segs {
                if validate_v2_segment(seg, sno)? { has_visual = true; }
            }
            if !has_visual {
                return Err(format!("v2 第 {} 项镜 {sno} 缺少视觉描述或主体引用（不可仅放声音槽）", i + 1));
            }
        }
    }
    Ok(())
}

/// 校验并合并锁定资产与模型请求引用：锁定主体必须保留，严禁引入禁入对象、越界场景或未确认资产。
pub(in crate::drama) fn resolve_v2_verified_refs(
    locked_block: &Value, row: &Value, asset_tokens: &[String], voice_tokens: &[String],
) -> Result<Vec<String>, String> {
    let mut allowed_by_id: HashMap<(bool, String), String> = HashMap::new();
    for tok in asset_tokens.iter().chain(voice_tokens.iter()) {
        if let Some(k) = parse_token_id_and_kind(tok) { allowed_by_id.entry(k).or_insert_with(|| tok.clone()); }
    }
    let locked_refs: Vec<String> = locked_block["referenced_assets"].as_array().into_iter().flatten()
        .filter_map(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect();
    for tok in &locked_refs {
        if let Some(k) = parse_token_id_and_kind(tok) { allowed_by_id.entry(k).or_insert_with(|| tok.clone()); }
    }
    let forbidden: HashSet<String> = locked_block["forbid_entities"].as_array().into_iter().flatten()
        .filter_map(Value::as_str).map(|s| s.trim().to_string()).collect();
    let entry_scenes: Option<HashSet<String>> = locked_block["entry_scene_ids"].as_array()
        .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect());
    let (mut verified, mut seen_keys) = (Vec::new(), HashSet::new());
    for tok in &locked_refs {
        if let Some(k) = parse_token_id_and_kind(tok) { if seen_keys.insert(k) { verified.push(tok.clone()); } }
    }
    if let Some(req_refs) = row["referenced_assets"].as_array() {
        for raw in req_refs.iter().filter_map(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
            let Some((is_voice, id)) = parse_token_id_and_kind(raw) else { return Err(format!("v2 返回非法资产引用格式 {raw}")); };
            if forbidden.contains(&id) { return Err(format!("v2 试图引入禁入对象 {id}")); }
            if !is_voice && id.starts_with("scene-") && entry_scenes.as_ref().is_some_and(|a| !a.contains(&id)) {
                return Err(format!("v2 试图引入超出 entry_scene_ids 的场景 {id}"));
            }
            let Some(canonical) = allowed_by_id.get(&(is_voice, id.clone())) else {
                return Err(format!("v2 引用了未确认的锁稿外资产 {raw}"));
            };
            if seen_keys.insert((is_voice, id)) { verified.push(canonical.clone()); }
        }
    }
    Ok(verified)
}

/// 终审改写共享引用与主体标签校验（委托给 `subject_binding` 统一守卫，冻结 `<Subject N>` 身份并按规范名重建定义）。
pub(in crate::drama) fn verify_prompt_machine_refs(
    orig: &Value, revised: &mut Value, styled: &Value, cast: &Value,
) -> Result<(), String> {
    super::subject_binding::verify_and_canonicalize_revision(orig, revised, styled, cast)
}

/// 整批执行 v2 严格核验与程序拼装：任何单块缺失、错镜、越权引用或拼装失败均返回错误，不放行终审。
pub(in crate::drama) fn assemble_v2_batch(
    ep_blks: &[Value], chunk: &[usize], res: &Value, asset_tokens: &[String], voice_tokens: &[String],
) -> Result<Vec<(usize, Value, String)>, Vec<String>> {
    let mut errs = Vec::new();
    let Some(rows) = res.get("blocks").and_then(Value::as_array) else { return Err(vec!["v2 批次缺少 blocks 数组".into()]); };
    let mut by_idx: HashMap<usize, &Value> = HashMap::new();
    for row in rows {
        if row.get("prompt").is_some() || row.get("prompt_prefix").is_some() { errs.push("v2 批次含旧版 prompt 字段".into()); continue; }
        let Some(id) = row["block_index"].as_u64().filter(|&n| n > 0).map(|n| n as usize) else { errs.push("v2 批次含无效 block_index".into()); continue; };
        if by_idx.insert(id, row).is_some() { errs.push(format!("v2 批次块号 S{id:02} 重复")); }
    }
    let expected_ids: HashSet<usize> = chunk.iter().map(|&i| i + 1).collect();
    for &id in by_idx.keys() { if !expected_ids.contains(&id) { errs.push(format!("v2 批次含批外块号 S{id:02}")); } }
    let mut assembled_rows = Vec::with_capacity(chunk.len());
    for &i in chunk {
        let bidx = i + 1;
        let Some(row) = by_idx.get(&bidx) else { errs.push(format!("v2 批次缺少 S{bidx:02}")); continue; };
        let Some(locked_blk) = ep_blks.get(i) else { errs.push(format!("v2 批次找不到目标任务 S{bidx:02}")); continue; };
        match resolve_v2_verified_refs(locked_blk, row, asset_tokens, voice_tokens) {
            Ok(verified_refs) => {
                let mut clean_row = (*row).clone();
                clean_row.as_object_mut().unwrap().remove("nonvisual_props");
                clean_row["referenced_assets"] = json!(verified_refs);
                visibility::select(locked_blk, &mut clean_row, verified_refs);
                match super::h3_assembler::assemble_h3_block(locked_blk, &clean_row) {
                    Ok(prompt) => assembled_rows.push((i, clean_row, prompt)),
                    Err(e) => errs.push(format!("S{bidx:02} v2 拼装失败: {e}")),
                }
            }
            Err(e) => errs.push(format!("S{bidx:02} 引用校验失败: {e}")),
        }
    }
    if errs.is_empty() { Ok(assembled_rows) } else { Err(errs) }
}
