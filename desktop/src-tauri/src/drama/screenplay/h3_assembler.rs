//! `screenplay/2` 版本矩阵与结构化逐镜 H3 单一程序拼装器。
//!
//! 关键不变量：
//! 1. 同时支持读取 `screenplay/1` 与 `screenplay/2`，对未知非空 `director_version` 显式阻断，绝不静默降级；
//! 2. v2 结构化 Pass-2B 严禁让模型输出任何台词文本，仅交付逐镜视觉片段、`{"ref": asset_id}` 与 `{"voice": "V1"}`，
//!    由程序唯一拼装全部 6 段 H3 文本；
//! 3. 裸复写对白检测由 `v2_guard::detect_bare_duplicate_dialogue` 全段覆盖，裸 `Subject N` 由本模块检测。

use regex::Regex;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::OnceLock;

use crate::drama::shotlist_compiler::ScriptCompileConfig;

pub(in crate::drama) use super::v2_guard::detect_bare_duplicate_dialogue;

/// 第二代结构化逐镜表达协议版本（显式开关启用，默认保留 `screenplay/1` 兼容）。
pub(in crate::drama) const VERSION_V2: &str = "screenplay/2";

/// 判断 `director_version` 是否为已受支持的锁稿协议版本（`screenplay/1` 或 `screenplay/2`）。
pub(in crate::drama) fn is_supported_version(v: &Value) -> bool {
    matches!(v.as_str(), Some(super::VERSION | VERSION_V2))
}

/// 若存在未知非空 `director_version`，返回显式阻断原因（禁止静默回落旧版模式）。
pub(in crate::drama) fn unknown_version_error(v: &Value) -> Option<String> {
    let s = v.as_str().map(str::trim).filter(|s| !s.is_empty())?;
    (!matches!(s, super::VERSION | VERSION_V2))
        .then(|| format!("不支持的导演协议版本 {s}，拒绝静默降级为旧版模式"))
}

/// 根据显式配置选择写出的导演协议版本（默认 `screenplay/1`，仅显式启用 `screenplay_v2` 时写出 `screenplay/2`）。
pub(in crate::drama) fn target_version(cfg: &ScriptCompileConfig) -> &'static str {
    if cfg.screenplay_v2 {
        VERSION_V2
    } else {
        super::VERSION
    }
}

/// Pass-2B v2 唯一结构化逐镜表达契约（严禁混入旧版 v1 正文指令，明确程序负责镜号/切点前缀，转写只交付镜内画面与声音槽）。
pub(in crate::drama) const PASS2B_V2_SCHEMA: &str = r#"【v2 唯一结构化逐镜表达契约（禁止输出 prompt 字段、禁止输出台词原文或 <d>/(S1)/[Shot]/时间码模板）】
每个任务返回对象：{"block_index":1,"referenced_assets":["@drama{...}"],"summary":"英文简述","retention_notes":{"char-001":"保留特征"},"overall_soundscape":"英文现场声（禁止写台词原文）","shots":[{"shot":1,"segments":["visual prose ",{"ref":"char-001"}," leans in. ",{"voice":"V1"}]}]}。
规则：
1. 仅输出单行紧凑 JSON 对象 `{"blocks":[...]}`，每项必须含正整数 `block_index` 与 `shots` 数组，严禁返回 `prompt` 字段；
2. `shots` 必须与输入的 `camera_shots` 数量及 `shot` 序号（1..N）一一对应；程序会自动前置每镜编号、精确切点时间码与入镜切镜前缀（第 2 镜起自动拼接 `the camera cuts to `），因此从第 2 镜起 `segments` 须直接以英文画面名词短语或主体引用起笔，切勿重复写 `Cut to` / `Hard cut to`，也不要在单镜内新增额外切镜；任务末尾的切黑或跨任务转场已由 `transition` 锁定，画面正文写到当前可拍状态与停顿即可，不要在句尾追加黑场时长或下一任务切镜；
3. `segments` 仅含英文视觉短语字符串、`{"ref":"asset_id"}`（对应已确认的非音色视觉资产 ID，禁止替换锁定主体或引入禁入/越界场景）或 `{"voice":"V1"}`（严格按顺序对应本镜 `camera_shots.voices.slot`）；按 `purpose` 决定详略，支持镜内走位、换焦、画外声、静止留白与跨镜声桥，尊重 `silent_ms` 与 `final_hold_ms`；
本镜只拍痕迹或物件始终藏在容器里时，写画面实际能看到的结果，retention_notes 可注明物件状态。本体显形的镜头才引用其 ref。
4. 切勿在 `summary`、`retention_notes`、`segments` 或 `overall_soundscape` 中复写任何角色台词原文；程序将自动唯一拼装全部六段 H3 文本、镜号标题、精确切点时间码、主体编号标签、发声控制标签与无配乐锁。"#;

fn strip_dialogue_tags(text: &str) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?is)<d>.*?</d>").unwrap())
        .replace_all(text, "")
        .into_owned()
}

/// 检测 `detailed_description` 中 `<d>...</d>` 之外缺少尖括号的裸 `Subject N`（如 Flash《举刀》历史问题）。
pub(in crate::drama) fn detect_bare_subject_tags(prompt: &str) -> Vec<String> {
    if !prompt.contains("subject_definitions:") {
        return Vec::new();
    }
    let Some((_, rest)) = prompt.split_once("detailed_description:") else {
        return Vec::new();
    };
    let body = rest
        .split_once("overall_soundscape:")
        .map_or(rest, |(b, _)| b);
    let prose = strip_dialogue_tags(body);
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"\bSubject\s+(\d+)\b").unwrap());
    let mut out = Vec::new();
    for cap in re.captures_iter(&prose) {
        let m = cap.get(0).unwrap();
        let prev = prose[..m.start()].chars().next_back();
        let next = prose[m.end()..].trim_start().chars().next();
        if prev != Some('<') || next != Some('>') {
            out.push(format!("正文出现缺少尖括号的裸主体标签 Subject {}", &cap[1]));
        }
    }
    out
}

fn normalize_voice_slot(raw: &str) -> String {
    let t = raw.trim().trim_start_matches("[[").trim_end_matches("]]");
    format!("[[{}]]", t.to_ascii_uppercase())
}

/// 将 v2 结构化逐镜表达对象唯一拼装为标准 6 段 MiniMax H3 提示词。
/// 严格从锁定 IR 派生 `[Shot N]`、精确切点时间码、`<Subject K>` 与 `(S#) mode: <d>[Lang] ...`。
pub(in crate::drama) fn assemble_h3_block(block: &Value, spec_obj: &Value) -> Result<String, String> {
    if spec_obj.get("prompt").is_some() || spec_obj.get("prompt_prefix").is_some() {
        return Err("v2 结构化输入禁止包含旧版 prompt 字段".into());
    }
    let shots = block["camera_shots"]
        .as_array()
        .filter(|a| !a.is_empty())
        .ok_or("锁定任务缺少 camera_shots")?;
    let plan_shots = spec_obj["shots"]
        .as_array()
        .filter(|a| a.len() == shots.len())
        .ok_or("v2 结构化输出 shots 数量与锁定 camera_shots 不一致")?;

    let refs: Vec<String> = spec_obj["referenced_assets"]
        .as_array()
        .or_else(|| block["referenced_assets"].as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();

    let mut visual_defs = Vec::new();
    let mut subject_by_id: HashMap<String, String> = HashMap::new();
    let mut voice_refs = Vec::new();
    let mut expected_bindings: Vec<(u32, String, String)> = Vec::new();
    let mut subj_idx = 0usize;
    for tok in &refs {
        let Some(parsed) = super::subject_binding::parse_exact_token(tok) else {
            continue;
        };
        if parsed.is_voice {
            if !voice_refs.contains(tok) {
                voice_refs.push(tok.clone());
            }
        } else if !subject_by_id.contains_key(&parsed.exact_id) {
            subj_idx += 1;
            // 编号属于逻辑主体，移除中间的非画面图引用不能让后面的角色或道具冒用旧号。
            while spec_obj["nonvisual_props"].as_array().into_iter().flatten()
                .any(|p| p["reserved_subject"] == subj_idx) {
                subj_idx += 1;
            }
            let tag = format!("<Subject {subj_idx}>");
            visual_defs.push(format!("{tag} is {tok}"));
            expected_bindings.push((subj_idx as u32, parsed.exact_id.clone(), parsed.display_name));
            subject_by_id.insert(parsed.exact_id, tag);
        }
    }

    let mut shot_lines = Vec::with_capacity(shots.len());
    for (i, (locked_shot, pshot)) in shots.iter().zip(plan_shots.iter()).enumerate() {
        let expected_no = (i + 1) as u64;
        if pshot["shot"].as_u64() != Some(expected_no) {
            return Err(format!("v2 镜号错序：期望 {expected_no}"));
        }
        let segments = pshot["segments"]
            .as_array()
            .filter(|a| !a.is_empty())
            .ok_or_else(|| format!("v2 镜 {expected_no} 缺少非空 segments"))?;
        let locked_voices = locked_shot["voices"].as_array().map(Vec::as_slice).unwrap_or_default();
        let mut voice_cursor = 0usize;
        let mut has_visual = false;
        let mut line = super::native::header(i, locked_shot);
        for seg in segments {
            if super::v2_guard::validate_v2_segment(seg, expected_no)? {
                has_visual = true;
            }
            if let Some(prose) = seg.as_str() {
                line.push_str(prose);
            } else if let Some(ref_id) = seg.get("ref").and_then(Value::as_str) {
                let tag = subject_by_id
                    .get(ref_id.trim())
                    .ok_or_else(|| format!("v2 镜 {expected_no} 引用未在已确认资产表定义的资产 {ref_id}"))?;
                line.push_str(tag);
            } else if let Some(vslot) = seg.get("voice").and_then(Value::as_str) {
                let norm = normalize_voice_slot(vslot);
                let Some(lv) = locked_voices.get(voice_cursor) else {
                    return Err(format!("v2 镜 {expected_no} 多余声音槽 {norm}"));
                };
                let expected_slot = lv["slot"].as_str().unwrap_or("");
                if norm != expected_slot {
                    return Err(format!("v2 镜 {expected_no} 声音槽错序：期望 {expected_slot}，收到 {norm}"));
                }
                if !line.ends_with(' ') && !line.ends_with('\n') {
                    line.push(' ');
                }
                line.push_str(&super::native::speech(lv));
                voice_cursor += 1;
            }
        }
        if !has_visual {
            return Err(format!("v2 镜 {expected_no} 缺少视觉描述或主体引用（不可仅放声音槽）"));
        }
        if voice_cursor != locked_voices.len() {
            return Err(format!("v2 镜 {expected_no} 缺失声音槽（已填 {voice_cursor}/{}）", locked_voices.len()));
        }
        shot_lines.push(line.trim_end().to_string());
    }

    let summary = spec_obj["summary"].as_str().map(str::trim).filter(|s| !s.is_empty())
        .or_else(|| block["beat_summary"].as_str().map(str::trim).filter(|s| !s.is_empty()))
        .unwrap_or("Continuous cinematic performance.");
    super::v2_guard::reject_embedded_machine_tags("v2 summary", summary)?;
    let mut retention_parts: Vec<String> = Vec::new();
    if let Some(notes) = spec_obj["retention_notes"].as_object() {
        for (aid, note) in notes {
            if let (Some(tag), Some(txt)) = (subject_by_id.get(aid), note.as_str().map(str::trim).filter(|s| !s.is_empty())) {
                super::v2_guard::reject_embedded_machine_tags(&format!("v2 retention_notes.{aid}"), txt)?;
                retention_parts.push(format!("{tag}: {txt}"));
            }
        }
    }
    if !voice_refs.is_empty() {
        retention_parts.push(format!("Voice references: {}", voice_refs.join(", ")));
    }
    let retention = if retention_parts.is_empty() {
        "Maintain consistent character identity, costume, lighting, and spatial continuity.".to_string()
    } else {
        retention_parts.join("; ")
    };
    let soundscape = spec_obj["overall_soundscape"].as_str().map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Natural room tone and diegetic foley only.");
    super::v2_guard::reject_embedded_machine_tags("v2 overall_soundscape", soundscape)?;
    let music_line = if block["no_sub_no_bgm_lock"] == false { "Subtle ambient underscore only." } else { "N/A" };
    let defs_line = if visual_defs.is_empty() { "No external visual references.".to_string() } else { format!("{}.", visual_defs.join("; ")) };

    let assembled = format!(
        "subject_definitions: {defs_line}\n\
summary: {summary}\n\
retention_analysis: {retention}\n\
detailed_description:\n\
{}\n\
overall_soundscape: {soundscape}\n\
non_diegetic_music: {music_line}",
        shot_lines.join("\n")
    );
    let assembled = super::native::clean_transition(block, assembled);
    let bare_dups = detect_bare_duplicate_dialogue(block, &assembled);
    if !bare_dups.is_empty() {
        return Err(format!("v2 拼装前拦截：{}", bare_dups.join("；")));
    }
    let _ = super::subject_binding::verify_assembled_v2_prompt(block, &assembled, &expected_bindings)?;
    Ok(assembled)
}

#[cfg(test)]
#[path = "p1b_tests.rs"]
mod p1b_tests;
