//! MiniMax H3 `<Subject N>` 绑定一致性校验与无歧义安全修复器（零 LLM Token）。
//!
//! 安全铁律：
//! 1. 仅作用于 `minimax_h3` 且含 `subject_definitions:` + `detailed_description:` 的镜头；
//! 2. **绝不**修改 `<d>...</d>` 逐字对白内容，**绝不**混淆 `<Subject N>` 与 `<Picture M>`；
//! 3. 仅当某主体的唯一完整中文名称（长度 >= 2，且未与其他主体重名）在非对白正文里原样出现时，才做安全回填；
//! 4. 英文简称/别名（如姓氏缩写）绝不做粗暴全局替换，改为输出 `h3_missing_subject_tag` 供人工或 Pass-3 修订。

use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashMap;

use crate::drama::video_prompt_adapter::VideoModelSpec;

struct DefinedSubject {
    tag: String,
    asset_id: String,
    name: String,
}

fn parse_defined_subjects(subject_def_line: &str) -> Vec<DefinedSubject> {
    let re = Regex::new(r"(<Subject\s+\d+>)[^;@]*@drama\{([^}:]+)(?::([^}]+))?\}").unwrap();
    let mut out = Vec::new();
    for caps in re.captures_iter(subject_def_line) {
        let tag = caps[1].trim().to_string();
        let asset_id = caps[2].trim().to_string();
        let name = caps.get(3).map_or("", |m| m.as_str()).trim().to_string();
        // 跳过纯场景背景（scene-*）和音色引用（#voice/）
        if asset_id.contains("#voice/") || asset_id.starts_with("scene-") {
            continue;
        }
        out.push(DefinedSubject { tag, asset_id, name });
    }
    out
}

/// 局部修订使用原定义表核对显式发声主体，禁止把声源号当作图片号。
pub(super) fn matches_speaker(block: &Value, tag: &str, voice: &Value) -> bool {
    let Some((defs, _)) = block["prompt"].as_str().and_then(|s| s.split_once("summary:")) else {
        return false;
    };
    let subjects = parse_defined_subjects(defs);
    let mut candidates = subjects.iter().filter(|s| s.tag == tag);
    candidates.next().is_some_and(|s| s.asset_id.starts_with("char-") && voice["speaker"] == s.name)
        && candidates.next().is_none()
}

fn is_cjk(c: char) -> bool {
    ('\u{4E00}'..='\u{9FFF}').contains(&c)
}

/// 对 `detailed_description` 中 `<d>...</d>` 之外的片段执行回调函数，确保对白一字不动。
fn transform_outside_dialogue(text: &str, f: impl Fn(&str) -> String) -> String {
    let dlg_re = Regex::new(r"<d>[\s\S]*?</d>").unwrap();
    let mut out = String::with_capacity(text.len());
    let mut last = 0usize;
    for m in dlg_re.find_iter(text) {
        out.push_str(&f(&text[last..m.start()]));
        out.push_str(m.as_str());
        last = m.end();
    }
    out.push_str(&f(&text[last..]));
    out
}

/// 校验并安全修复单集 H3 `<Subject N>` 正文绑定，返回仍缺失绑定的结构化告警列表。
pub fn verify_and_safely_bind_h3_subjects(ep: &mut Value, spec: VideoModelSpec) -> Vec<Value> {
    if spec.id != "minimax_h3" {
        return Vec::new();
    }
    let mut issues: Vec<Value> = Vec::new();
    let Some(blks) = ep.get_mut("video_15s_blocks").and_then(Value::as_array_mut) else {
        return issues;
    };

    let tag_re = Regex::new(r"<Subject\s+(\d+)>").unwrap();
    let image_re = Regex::new(r"@drama\{([^}:#]+)(?::[^}]*)?\}").unwrap();
    for (bi, blk) in blks.iter_mut().enumerate() {
        let raw = blk["prompt"].as_str().unwrap_or("");
        let normalized = super::h3_sections::normalize(raw);
        if normalized != raw {
            blk["prompt"] = json!(normalized);
            if !blk["prompt_variants"].is_object() { blk["prompt_variants"] = json!({}); }
            blk["prompt_variants"][spec.id] = json!(normalized);
        }
        let text = normalized.as_str();
        let mut sections = text.lines().filter(|l| l.trim_start().starts_with("subject_definitions:"));
        let defs = sections.next().unwrap_or("");
        let repeated_section = sections.next().is_some();
        let mut bindings = HashMap::new();
        for clause in defs.split([';', '；']) {
            let tags: Vec<_> = tag_re.captures_iter(clause).collect();
            let valid = !repeated_section && tags.len()==1 && image_re.find_iter(clause).count()==1;
            for tag in tags {
                let count = bindings.entry(tag[1].to_string()).or_insert(0usize);
                *count += if valid {1} else {2};
            }
        }
        let mut seen = std::collections::HashSet::new();
        let mut ambiguous = false;
        for cap in tag_re.captures_iter(text) {
            let n=&cap[1];
            if seen.insert(n.to_string()) && bindings.get(n) != Some(&1) {
                ambiguous = true;
                issues.push(json!({"kind":"unbound_subject","block_index":bi+1,"block_key":blk["row_id"],
                    "subject_tag":&cap[0],"message":format!("S{:02} 主体 {} 缺少唯一图片定义",bi+1,&cap[0])}));
            }
        }
        if ambiguous { continue; }
        let prompt = match blk.get("prompt").and_then(Value::as_str) {
            Some(p) if p.contains("subject_definitions:") && p.contains("detailed_description:") => p.to_string(),
            _ => continue,
        };
        let lines: Vec<String> = prompt.lines().map(String::from).collect();
        let Some(sd_idx) = lines.iter().position(|l| l.trim_start().starts_with("subject_definitions:")) else { continue };
        let Some((prefix, rest)) = prompt.split_once("detailed_description:") else {continue};
        let cut = ["overall_soundscape:", "non_diegetic_music:"].iter().filter_map(|s|rest.find(s)).min().unwrap_or(rest.len());
        let (body, suffix) = rest.split_at(cut);

        let subjects = parse_defined_subjects(&lines[sd_idx]);
        let mut defined_ids: std::collections::HashSet<String> = subjects.iter().map(|s| s.asset_id.clone()).collect();
        let bkey = blk.get("row_id").and_then(Value::as_str).unwrap_or("").to_string();
        // 检测 detailed_description 中 <d> 外缺少尖括号的裸 `Subject N`（如 Flash《举刀》历史问题）
        for msg in super::screenplay::h3_assembler::detect_bare_subject_tags(&prompt) {
            issues.push(json!({
                "kind": "h3_bare_subject_tag",
                "block_index": bi + 1, "block_key": bkey,
                "message": format!("S{:02} {msg}", bi + 1),
            }));
        }
        // 检测 subject_definitions 中使用自由英文名而未分配 `<Subject N>` 标签的主体（消除假绿盲区）
        let all_tok_re = Regex::new(r"@drama\{([^}:]+)(?::([^}]+))?\}").unwrap();
        for caps in all_tok_re.captures_iter(&lines[sd_idx]) {
            let (aid, nm) = (caps[1].trim().to_string(), caps.get(2).map_or("", |m| m.as_str()).trim().to_string());
            if aid.contains("#voice/") || aid.starts_with("scene-") || defined_ids.contains(&aid) { continue; }
            issues.push(json!({
                "kind": "h3_missing_subject_definition",
                "block_index": bi + 1, "block_key": bkey, "asset_id": aid, "name": nm,
                "message": format!("S{:02} subject_definitions 未给主体 {aid}:{nm} 分配 <Subject N> 标签", bi + 1),
            }));
            defined_ids.insert(aid);
        }
        if subjects.is_empty() { continue; }
        let mut name_counts: HashMap<String, usize> = HashMap::new();
        for s in &subjects { *name_counts.entry(s.name.clone()).or_insert(0) += 1; }

        let mut updated_body = body.to_owned();
        let mut changed = false;

        for s in &subjects {
            if updated_body.contains(&s.tag) {
                continue;
            }
            let unique_cjk = name_counts.get(&s.name).copied().unwrap_or(0) == 1
                && s.name.chars().count() >= 2
                && s.name.chars().all(is_cjk);
            if unique_cjk {
                let candidate = transform_outside_dialogue(&updated_body, |seg| {
                    if seg.contains(&s.name) && !(s.asset_id.starts_with("prop-") && super::screenplay::v2_guard::visibility::only_trace(seg,&s.name)) { seg.replace(&s.name, &s.tag) } else { seg.to_string() }
                });
                if candidate != updated_body {
                    updated_body = candidate;
                    changed = true;
                }
            }
            if !updated_body.contains(&s.tag) {
                issues.push(json!({
                    "kind": "h3_missing_subject_tag",
                    "block_index": bi + 1, "block_key": bkey,
                    "subject_tag": s.tag, "asset_id": s.asset_id, "name": s.name,
                    "message": format!("S{:02} detailed_description 未引用已定义主体 {} ({}:{})", bi + 1, s.tag, s.asset_id, s.name),
                }));
            }
        }
        if changed {
            let new_p = format!("{prefix}detailed_description:{updated_body}{suffix}");
            blk["prompt"] = json!(new_p);
            if blk.get("prompt_variants").and_then(Value::as_object).is_none() {
                blk["prompt_variants"] = json!({});
            }
            blk["prompt_variants"][spec.id] = json!(new_p);
        }
    }
    issues
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drama::video_prompt_adapter::resolve_video_model_spec;

    #[test]
    fn test_never_edits_dialogue_and_flags_ambiguous_english_aliases() {
        let spec = resolve_video_model_spec("minimax_h3");
        let mut ep = json!({ "video_15s_blocks": [{
            "row_id": "s1",
            "prompt": "subject_definitions: <Subject 1> (coat) is @drama{char-001:沈青}; <Subject 2> (jacket) is @drama{char-006:程风}; <Subject 3> (env) is @drama{scene-001:雨桥}.\nsummary: Confrontation.\ndetailed_description: 0-5s: 沈青 turns toward Cheng speaking: <d>[Chinese] 沈青别动！</d> End with <Picture 1> pose.\noverall_soundscape: rain.\nnon_diegetic_music: N/A"
        }]});
        let issues = verify_and_safely_bind_h3_subjects(&mut ep, spec);
        let p = ep["video_15s_blocks"][0]["prompt"].as_str().unwrap();
        // 安全回填非对白里的唯一完整中文名，但绝不改动 <d> 内台词或 <Picture 1>
        assert!(p.contains("0-5s: <Subject 1> turns toward Cheng"));
        assert!(p.contains("<d>[Chinese] 沈青别动！</d>"));
        assert!(p.contains("<Picture 1>"));
        // 英文缩写 Cheng 未做粗暴替换，仅输出确定性告警
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0]["subject_tag"], "<Subject 2>");
    }

    #[test]
    fn test_flags_freeform_subject_definitions_missing_subject_tag() {
        let spec = resolve_video_model_spec("minimax_h3");
        let mut ep = json!({ "video_15s_blocks": [{
            "row_id": "s2",
            "prompt": "subject_definitions: Lin is @drama{char-001:沈青}; env is @drama{scene-001:雨桥}.\nsummary: Run.\ndetailed_description: 0-5s: Lin runs.\noverall_soundscape: rain.\nnon_diegetic_music: N/A"
        }]});
        let issues = verify_and_safely_bind_h3_subjects(&mut ep, spec);
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0]["kind"], "h3_missing_subject_definition");
        assert_eq!(issues[0]["asset_id"], "char-001");
    }
}

#[test]
fn multiline_subjects_keep_ambiguous_labels_blocked() {
    let spec = crate::drama::video_prompt_adapter::resolve_video_model_spec("minimax_h3");
    let p = "subject_definitions:\n<Subject 1> is @drama{char-001:甲}\n<Subject 2> is @drama{char-002:乙}\nsummary: room\ndetailed_description: <Subject 1> sees <Subject 2>.";
    for (prompt,valid) in [(p.into(),true),(p.replace("Subject 2","Subject 1"),false),
        (p.replace("<Subject 2> is","subject_definitions: <Subject 2> is"),false)] {
        let mut ep=json!({"video_15s_blocks":[{"prompt":prompt}]});
        let issues=verify_and_safely_bind_h3_subjects(&mut ep,spec);
        assert_eq!(issues.is_empty(),valid);
        if valid {
            let b=&ep["video_15s_blocks"][0];
            assert_eq!(b["prompt"],b["prompt_variants"]["minimax_h3"]);
        } else {
            assert!(issues.iter().any(|i|i["kind"]=="unbound_subject"));
        }
    }
}
