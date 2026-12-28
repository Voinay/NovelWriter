//! 统一主体绑定锁（v2 组装 / Pass-3 终审 / 导出前核验共用同一份权威映射与精确资产登记表）。
//!
//! 关键不变量：
//! 1. 精确匹配已确认资产 ID（含完整变体后缀如 `char-001__injured`），严禁仅凭基础 ID 放行不存在的变体；
//! 2. 冻结已有逻辑 `<Subject N> -> exact_id` 映射，模型不可通过改写 `subject_definitions:` 交换角色身份；
//! 3. 显示名须为官方名或已登记别名，通过后由程序按规范名称重建 `subject_definitions:`；
//! 4. 组装后的整份提示词在 Pass-2B、Pass-3 与导出前执行同一套结构与引用检查（拦截跨段拼出的机器标记）。

use regex::Regex;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::OnceLock;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::drama) struct ParsedToken {
    pub is_voice: bool, pub exact_id: String, pub voice_suffix: String, pub display_name: String, pub raw: String,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::drama) struct SubjectDef { pub subject: u32, pub descriptor: Option<String>, pub token: ParsedToken }

/// 精确资产注册表（从 `styled_assets` 与 `voice_cast` 构造，不做基础 ID 模糊回退）。
#[derive(Debug, Default)]
pub(in crate::drama) struct AuthorizedRegistry {
    visual: HashMap<String, (String, HashSet<String>)>,
    voice: HashMap<String, (String, HashSet<String>)>,
}

fn collect_aliases(item: &Value, base_name: &str, seed: Option<&HashSet<String>>) -> HashSet<String> {
    let mut set = seed.cloned().unwrap_or_default();
    if !base_name.is_empty() { set.insert(base_name.to_string()); }
    for a in item["aliases"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        let t = a.trim();
        if !t.is_empty() { set.insert(t.to_string()); }
    }
    set
}

fn register_variants(
    visual: &mut HashMap<String, (String, HashSet<String>)>,
    pid: &str, pname: &str, paliases: &HashSet<String>, arr: Option<&Value>, tag: &str, fallback: &str,
) {
    for (vi, sv) in arr.and_then(Value::as_array).into_iter().flatten().enumerate() {
        let vid = sv["asset_id"].as_str().or_else(|| sv["id"].as_str()).map(str::trim).filter(|s| !s.is_empty())
            .map(String::from).unwrap_or_else(|| format!("{pid}__{tag}-{:02}", vi + 1));
        let vlabel = sv["variant_name"].as_str().or_else(|| sv["label"].as_str()).or_else(|| sv["name"].as_str())
            .map(str::trim).filter(|s| !s.is_empty()).unwrap_or(fallback);
        let canon = if pname.is_empty() { vlabel.to_string() } else { format!("{pname}·{vlabel}") };
        let mut set = collect_aliases(sv, &canon, None);
        set.insert(vlabel.to_string());
        for s in ["name", "variant_name", "label"].into_iter().filter_map(|k| sv[k].as_str().map(str::trim).filter(|x| !x.is_empty())) {
            set.insert(s.to_string());
            if !pname.is_empty() { set.insert(format!("{pname}·{s}")); }
        }
        for pa in paliases.iter().filter(|a| !a.is_empty()) { set.insert(format!("{pa}·{vlabel}")); }
        visual.insert(vid, (canon, set));
    }
}

impl AuthorizedRegistry {
    pub(in crate::drama) fn new(styled: &Value, cast: &Value) -> Self {
        let mut reg = Self::default();
        for key in ["character_sheets", "scene_sheets", "prop_sheets"] {
            for item in styled[key].as_array().into_iter().flatten() {
                let Some(id) = item["asset_id"].as_str().or_else(|| item["id"].as_str()).map(str::trim).filter(|s| !s.is_empty()) else { continue };
                let name = item["name"].as_str().map(str::trim).unwrap_or("").to_string();
                let aliases = collect_aliases(item, &name, None);
                reg.visual.insert(id.to_string(), (name.clone(), aliases.clone()));
                if key == "character_sheets" {
                    register_variants(&mut reg.visual, id, &name, &aliases, item.get("outfit_variants"), "outfit", "换装形态");
                }
                register_variants(&mut reg.visual, id, &name, &aliases, item.get("state_variants"), "state", "状态变体");
            }
        }
        for ch in cast["characters"].as_array().into_iter().flatten() {
            let Some(id) = ch["character_id"].as_str().or_else(|| ch["id"].as_str()).map(str::trim).filter(|s| !s.is_empty()) else { continue };
            let name = ch["name"].as_str().map(str::trim).unwrap_or("").to_string();
            let mut aliases = collect_aliases(ch, &name, None);
            if let Some((vn, va)) = reg.visual.get(id) {
                if !vn.is_empty() { aliases.insert(vn.clone()); }
                aliases.extend(va.iter().cloned());
            }
            reg.voice.insert(id.to_string(), (name, aliases));
        }
        reg
    }

    pub(in crate::drama) fn has_entries(&self) -> bool { !self.visual.is_empty() || !self.voice.is_empty() }

    fn lookup(&self, is_voice: bool, exact_id: &str) -> Option<&(String, HashSet<String>)> {
        if is_voice { self.voice.get(exact_id).or_else(|| self.visual.get(exact_id)) } else { self.visual.get(exact_id) }
    }

    pub(in crate::drama) fn verify_token(&self, tok: &ParsedToken, orig_exact: &HashMap<String, String>) -> Result<String, String> {
        if self.has_entries() {
            let (canon, aliases) = self.lookup(tok.is_voice, &tok.exact_id)
                .ok_or_else(|| format!("资产 {} 未在已确认精确资产表中登记（禁止按基础 ID 回退）", tok.raw))?;
            if !canon.is_empty() && !aliases.contains(&tok.display_name) {
                return Err(format!("资产 {} 显示名「{}」与已登记规范名称/别名「{}」不符", tok.exact_id, tok.display_name, canon));
            }
            let name = if canon.is_empty() { &tok.display_name } else { canon };
            return Ok(format!("@drama{{{}{}:{name}}}", tok.exact_id, tok.voice_suffix));
        }
        let orig_name = orig_exact.get(&tok.exact_id).ok_or_else(|| format!("资产 {} 不在当前已锁定资产集合中", tok.raw))?;
        if !orig_name.is_empty() && tok.display_name != *orig_name {
            return Err(format!("资产 {} 显示名「{}」偏离已锁定名称「{}」", tok.exact_id, tok.display_name, orig_name));
        }
        Ok(format!("@drama{{{}{}:{orig_name}}}", tok.exact_id, tok.voice_suffix))
    }
}

pub(in crate::drama) fn parse_exact_token(raw: &str) -> Option<ParsedToken> {
    let t = raw.trim();
    let (id_part, name_part) = t.strip_prefix("@drama{")?.strip_suffix('}')?.split_once(':')?;
    let display_name = name_part.trim();
    if display_name.is_empty() || display_name.contains(['{', '}', '<', '>']) { return None; }
    let (is_voice, exact_id, voice_suffix) = match id_part.find("#voice") {
        Some(pos) => (true, id_part[..pos].trim(), id_part[pos..].trim()),
        None => (false, id_part.trim(), ""),
    };
    if exact_id.is_empty() || exact_id.chars().any(|c| c.is_whitespace() || matches!(c, '{' | '}' | '<' | '>' | ':')) { return None; }
    Some(ParsedToken { is_voice, exact_id: exact_id.into(), voice_suffix: voice_suffix.into(), display_name: display_name.into(), raw: t.into() })
}

fn tok_re() -> &'static Regex { static R: OnceLock<Regex> = OnceLock::new(); R.get_or_init(|| Regex::new(r"@drama\{[^}]+\}").unwrap()) }
fn sub_re() -> &'static Regex { static R: OnceLock<Regex> = OnceLock::new(); R.get_or_init(|| Regex::new(r"<\s*Subject\s+(\d+)\s*>").unwrap()) }
fn def_pair_re() -> &'static Regex { static R: OnceLock<Regex> = OnceLock::new(); R.get_or_init(|| Regex::new(r"<Subject\s+(\d+)>(?:\s*\(([^()<>@{}]{1,180})\))?\s+is\s+(@drama\{[^}]+\})").unwrap()) }
fn section_of(trimmed: &str) -> Option<&'static str> {
    ["subject_definitions:", "summary:", "retention_analysis:", "detailed_description:", "overall_soundscape:", "non_diegetic_music:"].into_iter().find(|s| trimmed.starts_with(s))
}

/// 解析 `subject_definitions:` 中的 `<Subject N> is @drama{...}` 精确映射，拦截重复编号或孤立标签。
pub(in crate::drama) fn parse_subject_definitions(prompt: &str) -> Result<BTreeMap<u32, SubjectDef>, String> {
    let (mut defs, mut in_defs, mut def_lines) = (BTreeMap::new(), false, Vec::new());
    for line in prompt.lines() {
        let t = line.trim_start();
        if let Some(sec) = section_of(t) {
            in_defs = sec == "subject_definitions:";
            if in_defs { def_lines.push(t.strip_prefix("subject_definitions:").unwrap_or("").trim()); }
            continue;
        }
        if in_defs { def_lines.push(t); }
    }
    let (joined, mut paired_tok, mut paired_sub) = (def_lines.join(" "), Vec::new(), Vec::new());
    for cap in def_pair_re().captures_iter(&joined) {
        let num: u32 = cap[1].parse().map_err(|_| "主体编号无效".to_string())?;
        let descriptor = cap.get(2).map(|m| m.as_str().trim().to_string()).filter(|s| !s.is_empty());
        let tok = parse_exact_token(&cap[3]).ok_or_else(|| format!("subject_definitions 含非法标签 {}", &cap[3]))?;
        if tok.is_voice { return Err(format!("subject_definitions 不得将音色标签 {} 定义为视觉主体", tok.raw)); }
        if defs.insert(num, SubjectDef { subject: num, descriptor, token: tok }).is_some() { return Err(format!("subject_definitions 重复定义 <Subject {num}>")); }
        if let Some(m) = cap.get(3) { paired_tok.push((m.start(), m.end())); }
        if let Some(m) = cap.get(0) { paired_sub.push((m.start(), m.end())); }
    }
    for m in tok_re().find_iter(&joined) {
        if !paired_tok.iter().any(|&(s, e)| m.start() >= s && m.end() <= e) { return Err(format!("subject_definitions 含未绑定编号的孤立标签 {}", m.as_str())); }
    }
    for m in sub_re().find_iter(&joined) {
        if !paired_sub.iter().any(|&(s, e)| m.start() >= s && m.end() <= e) { return Err(format!("subject_definitions 含未绑定资产的孤立编号 {}", m.as_str())); }
    }
    Ok(defs)
}

/// 从已锁定的 `subject_bindings` 字段或原稿 `subject_definitions:` 提取 `<Subject N> -> (exact_id, name)`。
pub(in crate::drama) fn locked_bindings_from_block(blk: &Value) -> Result<BTreeMap<u32, (String, String)>, String> {
    let mut map = BTreeMap::new();
    for item in blk["subject_bindings"].as_array().into_iter().flatten() {
        if let (Some(num), Some(aid)) = (item["subject"].as_u64().and_then(|n| u32::try_from(n).ok()), item["asset_id"].as_str().map(str::trim).filter(|s| !s.is_empty())) {
            map.insert(num, (aid.into(), item["name"].as_str().map(str::trim).unwrap_or("").into()));
        }
    }
    if !map.is_empty() { return Ok(map); }
    if let Some(p) = blk["prompt"].as_str() {
        for (n, d) in parse_subject_definitions(p)? { map.insert(n, (d.token.exact_id, d.token.display_name)); }
    }
    Ok(map)
}

/// 序列化结构化锁定主体表，随 v2 分镜块落盘供终审与导出端共享复核。
pub(in crate::drama) fn bindings_to_json(defs: &BTreeMap<u32, SubjectDef>, reg: &AuthorizedRegistry) -> Value {
    json!(defs.iter().map(|(&num, d)| {
        let canon = reg.lookup(false, &d.token.exact_id).map(|(n, _)| n.as_str()).filter(|s| !s.is_empty()).unwrap_or(&d.token.display_name);
        json!({"subject": num, "asset_id": d.token.exact_id, "name": canon, "token": format!("@drama{{{}:{canon}}}", d.token.exact_id)})
    }).collect::<Vec<_>>())
}

/// 程序按规范显示名重建 `subject_definitions:` 行，无损保留合法括注说明，消除手写别名漂移。
pub(in crate::drama) fn rebuild_subject_definitions_line(prompt: &str, canonical_defs: &[(u32, Option<String>, String)]) -> String {
    let new_line = if canonical_defs.is_empty() { "subject_definitions: No external visual references.".to_string() } else {
        let body: Vec<String> = canonical_defs.iter().map(|(n, desc, tok)| desc.as_deref().map_or_else(|| format!("<Subject {n}> is {tok}"), |d| format!("<Subject {n}> ({d}) is {tok}"))).collect();
        format!("subject_definitions: {}.", body.join("; "))
    };
    let (mut out, mut in_defs, mut replaced) = (Vec::new(), false, false);
    for line in prompt.lines() {
        if let Some(sec) = section_of(line.trim_start()) {
            in_defs = sec == "subject_definitions:";
            if in_defs && !replaced { out.push(if line.trim().trim_end_matches('.') == new_line.trim().trim_end_matches('.') { line } else { new_line.as_str() }); replaced = true; }
            if in_defs { continue; }
        }
        if !in_defs { out.push(line); }
    }
    if !replaced { format!("{new_line}\n{prompt}") } else { out.join("\n") }
}

fn check_scope_rules(tok: &ParsedToken, forbidden: &HashSet<&str>, entry_scenes: &Option<HashSet<&str>>, ctx: &str) -> Result<(), String> {
    if forbidden.contains(tok.exact_id.as_str()) { return Err(format!("{ctx}引入禁入对象 {}", tok.exact_id)); }
    if !tok.is_voice && tok.exact_id.starts_with("scene-") && entry_scenes.as_ref().is_some_and(|a| !a.contains(tok.exact_id.as_str())) {
        return Err(format!("{ctx}引入超出入场范围的场景 {}", tok.exact_id));
    }
    Ok(())
}

/// 组装后全稿统一结构与引用复核（Pass-2B、Pass-3、导出前共用同一套规则，拦截跨段拼出的 `@drama{` / `<Subject`）。
pub(in crate::drama) fn verify_full_prompt_structure(
    prompt: &str, blk: &Value, reg: &AuthorizedRegistry, orig_exact: &HashMap<String, String>,
) -> Result<(BTreeMap<u32, SubjectDef>, Vec<(u32, Option<String>, String)>), String> {
    let defs = parse_subject_definitions(prompt)?;
    let forbidden: HashSet<&str> = blk["forbid_entities"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let entry_scenes: Option<HashSet<&str>> = blk["entry_scene_ids"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect());
    let mut canon_defs = Vec::with_capacity(defs.len());
    for (&num, def) in &defs {
        let canon_tok = reg.verify_token(&def.token, orig_exact)?;
        check_scope_rules(&def.token, &forbidden, &entry_scenes, "subject_definitions ")?;
        canon_defs.push((num, def.descriptor.clone(), canon_tok));
    }
    let mut section = "";
    for line in prompt.lines() {
        let t = line.trim_start();
        if let Some(sec) = section_of(t) { section = sec; }
        let allow_raw = matches!(section, "subject_definitions:" | "retention_analysis:");
        if !allow_raw && line.to_ascii_lowercase().contains("@drama{") {
            return Err(format!("全稿复核拦截：{section} 禁止出现原始资产标记 @drama{{...}}"));
        }
        for m in tok_re().find_iter(line) {
            let tok = parse_exact_token(m.as_str()).ok_or_else(|| format!("全稿复核拦截：含非法资产标签 {}", m.as_str()))?;
            let _ = reg.verify_token(&tok, orig_exact)?;
            check_scope_rules(&tok, &forbidden, &entry_scenes, "全稿复核拦截：")?;
        }
        if section != "subject_definitions:" {
            for cap in sub_re().captures_iter(line) {
                let num: u32 = cap[1].parse().unwrap_or(0);
                if !defs.contains_key(&num) { return Err(format!("全稿复核拦截：引用了未定义主体 <Subject {num}>")); }
            }
        }
    }
    Ok((defs, canon_defs))
}

fn orig_exact_map(orig: &Value) -> HashMap<String, String> {
    let mut m = HashMap::new();
    for tok in orig["referenced_assets"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        if let Some(p) = parse_exact_token(tok) { m.entry(p.exact_id).or_insert(p.display_name); }
    }
    if let Ok(locked) = locked_bindings_from_block(orig) {
        for (_, (id, name)) in locked { m.entry(id).or_insert(name); }
    }
    m
}

/// Pass-3 终审落盘前校验 `row.referenced_assets`（在 `prune_and_sync_unit_refs` 裁剪前执行，防非法变体被静默吞掉）。
pub(in crate::drama) fn verify_revision_refs_pre_apply(orig: &Value, row: &Value, styled: &Value, cast: &Value) -> Result<(), String> {
    let Some(arr) = row.get("referenced_assets").and_then(Value::as_array) else { return Ok(()); };
    let reg = AuthorizedRegistry::new(styled, cast);
    let orig_exact = orig_exact_map(orig);
    let is_v2 = orig["director_version"].as_str() == Some(super::VERSION_V2);
    let forbidden: HashSet<&str> = orig["forbid_entities"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let entry_scenes: Option<HashSet<&str>> = orig["entry_scene_ids"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect());
    for raw in arr.iter().filter_map(Value::as_str) {
        let tok = parse_exact_token(raw).ok_or_else(|| format!("终审 referenced_assets 含非法标签 {raw}"))?;
        let _ = reg.verify_token(&tok, &orig_exact)?;
        check_scope_rules(&tok, &forbidden, &entry_scenes, "终审 referenced_assets ")?;
        if is_v2 && !tok.is_voice && !orig_exact.contains_key(&tok.exact_id) {
            return Err(format!("v2 终审未经显式授权不得新增视觉参考 {}", tok.raw));
        }
    }
    Ok(())
}

/// Pass-3 终审全稿校验并按规范显示名重建 `subject_definitions:`：冻结 `<Subject N> -> exact_id` 映射。
pub(in crate::drama) fn verify_and_canonicalize_revision(orig: &Value, next: &mut Value, styled: &Value, cast: &Value) -> Result<(), String> {
    let reg = AuthorizedRegistry::new(styled, cast);
    let orig_exact = orig_exact_map(orig);
    let orig_bindings = locked_bindings_from_block(orig)?;
    let prompt = next["prompt"].as_str().unwrap_or("").to_string();
    let (next_defs, canon_defs) = verify_full_prompt_structure(&prompt, next, &reg, &orig_exact)?;
    let is_v2 = orig["director_version"].as_str() == Some(super::VERSION_V2);
    for (&num, (orig_id, _)) in &orig_bindings {
        let Some(cur) = next_defs.get(&num) else { return Err(format!("终审改写删除了已锁定主体 <Subject {num}> ({orig_id})")); };
        if cur.token.exact_id != *orig_id {
            return Err(format!("终审改写篡改了已锁定主体映射：<Subject {num}> 原为 {orig_id}，不得改为 {}", cur.token.exact_id));
        }
    }
    if is_v2 {
        for (&num, def) in &next_defs {
            if !orig_bindings.contains_key(&num) {
                return Err(format!("v2 终审未经显式授权不得新增主体 <Subject {num}> ({})", def.token.raw));
            }
        }
    }
    let rebuilt_val = json!(rebuild_subject_definitions_line(&prompt, &canon_defs));
    next["prompt"] = rebuilt_val.clone();
    for item in next.get_mut("referenced_assets").and_then(Value::as_array_mut).into_iter().flatten() {
        if let Some(canon) = item.as_str().and_then(parse_exact_token).and_then(|t| reg.verify_token(&t, &orig_exact).ok()) { *item = json!(canon); }
    }
    if let Some(d) = next["prompt_dialect"].as_str().map(String::from) {
        if let Some(vars) = next.get_mut("prompt_variants").and_then(Value::as_object_mut) { vars.insert(d, rebuilt_val); }
    }
    if is_v2 { next["subject_bindings"] = bindings_to_json(&next_defs, &reg); }
    Ok(())
}

/// Pass-2B v2 拼装后即时全稿复核（拦截相邻文本段拼出的 `@drama{` / `<Subject` / 未授权引用）。
pub(in crate::drama) fn verify_assembled_v2_prompt(blk: &Value, prompt: &str, expected: &[(u32, String, String)]) -> Result<Value, String> {
    let mut orig_exact = HashMap::new();
    for (_, aid, name) in expected { orig_exact.insert(aid.clone(), name.clone()); }
    for tok in blk["referenced_assets"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        if let Some(p) = parse_exact_token(tok) { orig_exact.entry(p.exact_id).or_insert(p.display_name); }
    }
    let empty_reg = AuthorizedRegistry::default();
    let (defs, _) = verify_full_prompt_structure(prompt, blk, &empty_reg, &orig_exact)?;
    for (num, aid, _) in expected {
        if defs.get(num).map(|d| d.token.exact_id.as_str()) != Some(aid.as_str()) {
            return Err(format!("v2 组装后主体映射异常：<Subject {num}> 期望 {aid}"));
        }
    }
    Ok(bindings_to_json(&defs, &empty_reg))
}

/// 导出前核验锁稿（`screenplay/1` 与 `screenplay/2`）的最终主体映射与精确资产登记，阻断已知错误稿导出为 `ai-video` 节点。
pub(crate) fn verify_export_v2_block(blk: &Value, styled: &Value, cast: &Value) -> Result<(), String> {
    if !super::is_supported_version(&blk["director_version"]) { return Ok(()); }
    let (reg, orig_exact, locked) = (AuthorizedRegistry::new(styled, cast), orig_exact_map(blk), locked_bindings_from_block(blk)?);
    for tok in blk["referenced_assets"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        let p = parse_exact_token(tok).ok_or_else(|| format!("导出前核验失败：referenced_assets 含非法标签 {tok}"))?;
        let _ = reg.verify_token(&p, &orig_exact)?;
    }
    let mut prompts: Vec<&str> = blk["prompt"].as_str().filter(|s| !s.trim().is_empty()).into_iter().collect();
    for p in blk["prompt_variants"].as_object().into_iter().flat_map(|o| o.values()).filter_map(Value::as_str) {
        if !p.trim().is_empty() && !prompts.contains(&p) { prompts.push(p); }
    }
    for p in prompts {
        let (defs, _) = verify_full_prompt_structure(p, blk, &reg, &orig_exact)?;
        for (&num, (aid, _)) in &locked {
            if defs.get(&num).map(|d| d.token.exact_id.as_str()) != Some(aid.as_str()) { return Err(format!("导出前核验失败：<Subject {num}> 映射偏离已锁定主体 {aid}")); }
        }
    }
    Ok(())
}
