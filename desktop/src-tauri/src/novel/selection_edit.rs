//! 章节/故事选区局部精修提案、四组语气旋钮与多选区逆序原子采纳引擎。
//!
//! 关键安全不变量：
//! 1. 选区基线使用未 trim 的精确字节 SHA-256 与 UTF-16 半开区间，彻底拒绝基线漂移与错位贴入；
//! 2. 后端直接从项目最新 Brief 读取无对白、逐字必露卖点、禁止宣称与竞品排他词，绝不仅依赖前端透传；
//! 3. 采纳局部改动前先校验工作区写权限与合并后全文的 Brief 硬约束，全部通过才一次备份、原子落盘并同步。

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

use crate::drama::campaign::brief::read_latest_brief;
use crate::novel::detail::{get_project_detail, ProjectDetail};
use crate::novel::llm::LLMClient;
use crate::novel::rewriter::backup_chapter_snapshot;
pub use crate::novel::selection_diff::{
    apply_hunks_to_text, build_char_diff, build_selection_hunks, exact_bytes_sha256,
    utf16_range_to_byte_range, AcceptedHunk, CharDiffPiece, SelectionHunk,
};
use crate::novel::storage::{atomic_write_text, rebuild_manuscripts};
use crate::novel::sync_guard::record_chapter_edit_and_detect_role_diff;
use crate::novel::workspace_descriptor::ensure_workspace_action;
use crate::response::{AppError, AppResult};
use crate::security::path_policy::resolve_project_dir;

/// 四组文学/商单语气旋钮（无对白项目自动忽略对白口语度；商业项目支持 CTA/余味）。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct ToneKnobs {
    /// `"keep"` | `"literary"` | `"colloquial"`
    pub dialogue_tone: String,
    /// `"keep"` | `"tight"` | `"relaxed"`
    pub paragraph_rhythm: String,
    /// `"keep"` | `"restrained"` | `"vivid"`
    pub emotion_expression: String,
    /// `"keep"` | `"gentle"` | `"sharp"` | `"cta"` | `"aftertaste"`
    pub ending_hook: String,
}

/// 选区精修请求参数。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectionProposalRequest {
    pub slug: String,
    pub chapter_num: u32,
    pub expected_sha256: String,
    pub start_utf16: usize,
    pub end_utf16: usize,
    pub selected_text: String,
    /// `"polish"` | `"rewrite"` | `"expand"` | `"shorten"`
    pub mode: String,
    #[serde(default)]
    pub instruction: String,
    #[serde(default)]
    pub knobs: ToneKnobs,
    #[serde(default)]
    pub no_dialogue: bool,
    #[serde(default)]
    pub protected_terms: Vec<String>,
}

/// 选区精修建议回执（只读提案，尚未写入磁盘）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectionProposalResult {
    pub chapter_num: u32,
    pub base_sha256: String,
    pub start_utf16: usize,
    pub end_utf16: usize,
    pub before_text: String,
    pub proposed_text: String,
    pub hunks: Vec<SelectionHunk>,
    pub protected_warnings: Vec<String>,
}

/// 原子采纳局部改动后的回执。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplySelectionResult {
    pub detail: ProjectDetail,
    pub new_sha256: String,
    pub backup_file: Option<String>,
    pub applied_count: usize,
}

#[derive(Default)]
struct BriefEditGuards {
    no_dialogue: bool,
    verbatim_claims: Vec<String>,
    forbidden_terms: Vec<String>,
}

fn load_brief_edit_guards(proj_dir: &Path) -> BriefEditGuards {
    let Some(rec) = read_latest_brief(proj_dir) else {
        return BriefEditGuards::default();
    };
    let mut guards = BriefEditGuards {
        no_dialogue: rec.brief.sound.no_dialogue,
        verbatim_claims: Vec::new(),
        forbidden_terms: Vec::new(),
    };
    if let Some(comm) = &rec.brief.commercial {
        for c in &comm.mandatory_claims {
            let t = c.text.trim();
            if c.verbatim && !t.is_empty() {
                guards.verbatim_claims.push(t.to_string());
            }
        }
        for bad in &comm.forbidden_claims {
            let b = bad.trim();
            if !b.is_empty() {
                guards.forbidden_terms.push(b.to_string());
            }
        }
        for comp in &comm.excluded_competitors {
            let c = comp.trim();
            if !c.is_empty() {
                guards.forbidden_terms.push(c.to_string());
            }
        }
    }
    guards
}

/// 组装四组语气旋钮提示词（自动按无对白与商业对象动态收敛）。
pub fn build_tone_knobs_directive(knobs: &ToneKnobs, no_dialogue: bool) -> String {
    let mut lines = Vec::new();
    if !no_dialogue {
        match knobs.dialogue_tone.as_str() {
            "literary" => lines.push("对白更书面克制，保持人物身份感，避免生硬古雅。"),
            "colloquial" => lines.push("对白更自然口语，保留潜台词与生活气，不用廉价网络套话。"),
            _ => {}
        }
    }
    match knobs.paragraph_rhythm.as_str() {
        "tight" => lines.push("段落更紧凑，多用有动作推进的短句，删去空转铺垫。"),
        "relaxed" => lines.push("段落更舒展从容，保留必要停顿与感官细节，不切成碎句电报体。"),
        _ => {}
    }
    match knobs.emotion_expression.as_str() {
        "restrained" => lines.push("情绪更克制，用可见动作、物件与留白承载情绪，少直接下结论。"),
        "vivid" => lines.push("情绪更外放鲜明，让动作、语气与感官反应更有冲击力。"),
        _ => {}
    }
    match knobs.ending_hook.as_str() {
        "gentle" => lines.push("收尾平缓自然，留出呼吸感。"),
        "sharp" => lines.push("收尾落下有依据的悬念、反转或抉择强钩。"),
        "cta" => lines.push("收尾自然衔接行动引导或记忆点，拒绝生硬叫卖。"),
        "aftertaste" => lines.push("收尾留有余味，让画面或情绪在停顿后回响。"),
        _ => {}
    }
    if lines.is_empty() { String::new() } else { format!("【语气微调】：\n{}", lines.join("\n")) }
}

/// 检查候选中是否遗失了原选区内受保护的逐字商业卖点、品牌写法或角色标识。
pub fn verify_protected_terms(before: &str, after: &str, protected: &[String]) -> Vec<String> {
    protected
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty() && before.contains(*s) && !after.contains(*s))
        .map(|s| format!("候选改写删改了受保护词句「{s}」，采纳前请核对"))
        .collect()
}

fn validate_merged_against_brief(orig: &str, merged: &str, guards: &BriefEditGuards) -> AppResult<()> {
    for bad in &guards.forbidden_terms {
        if merged.contains(bad.as_str()) {
            return Err(AppError::invalid(format!(
                "采纳后的最终正文命中 Brief 禁止宣称或竞品排他词「{bad}」，已拦截写入"
            )));
        }
    }
    for term in &guards.verbatim_claims {
        if orig.contains(term.as_str()) && !merged.contains(term.as_str()) {
            return Err(AppError::invalid(format!(
                "采纳后的最终正文删改了逐字必露卖点「{term}」，已拦截写入"
            )));
        }
    }
    Ok(())
}

/// 调用大模型为选定局部文本生成修订建议（只返回候选 Diff，绝不修改磁盘文件）。
pub async fn propose_selection_edit(
    workspace_root: &Path,
    req: &SelectionProposalRequest,
) -> AppResult<SelectionProposalResult> {
    let proj_dir = resolve_project_dir(workspace_root, &req.slug, true)?;
    ensure_workspace_action(&proj_dir, "polish_selection")?;
    let guards = load_brief_edit_guards(&proj_dir);
    let effective_no_dialogue = req.no_dialogue || guards.no_dialogue;
    let mut effective_protected = req.protected_terms.clone();
    for term in &guards.verbatim_claims {
        if !effective_protected.iter().any(|t| t.trim() == term) {
            effective_protected.push(term.clone());
        }
    }

    let ch_path = proj_dir.join("chapters").join(format!("ch_{:03}.md", req.chapter_num));
    let content = fs::read_to_string(&ch_path).map_err(|_| AppError::not_found("找不到目标章节正文"))?;
    let actual_sha = exact_bytes_sha256(&content);
    if !req.expected_sha256.trim().is_empty() && actual_sha != req.expected_sha256 {
        return Err(AppError::invalid("正文已被修改，请刷新选区后再发起局部精修"));
    }
    let (sb, eb) = utf16_range_to_byte_range(&content, req.start_utf16, req.end_utf16)?;
    let actual_slice = &content[sb..eb];
    if actual_slice != req.selected_text {
        return Err(AppError::invalid("选区文本与当前正文坐标不一致，请重新框选"));
    }
    let before_ctx: String = content[..sb].chars().rev().take(600).collect::<Vec<_>>().into_iter().rev().collect();
    let after_ctx: String = content[eb..].chars().take(600).collect();
    let mode_hint = match req.mode.as_str() {
        "expand" => "适度扩充可见动作、感官细节或潜台词，不新增重大设定。",
        "shorten" => "压缩冗余表达与套话，保留动作因果与关键信息。",
        "rewrite" => "按作者指令改写所选范围，严守既定事实与前后文衔接。",
        _ => "润色节奏与活人质感，保持原意、视角与核心事实。",
    };
    let knobs_hint = build_tone_knobs_directive(&req.knobs, effective_no_dialogue);
    let protect_hint = if effective_protected.is_empty() {
        String::new()
    } else {
        format!("\n【禁止删改的逐字卖点/品牌写法/专名】：{}", effective_protected.join("、"))
    };
    let forbid_hint = if guards.forbidden_terms.is_empty() {
        String::new()
    } else {
        format!("\n【严禁出现的禁用词/竞品词】：{}", guards.forbidden_terms.join("、"))
    };
    let dialogue_hint = if effective_no_dialogue {
        "\n【无对白硬约束】：严禁新增角色说话台词（允许自然环境声与动作描写）。"
    } else {
        ""
    };
    let sys = format!(
        "你是极克制的局部精修编辑。只返回替换所选片段的纯文本，严禁输出未选中的前后文、标题、解释或 Markdown 代码块。\n\
操作要求：{mode_hint}\n{knobs_hint}{dialogue_hint}{protect_hint}{forbid_hint}\n\
严格输出 JSON Object：{{\"replacement\": \"替换后的完整局部文本\"}}"
    );
    let user = format!(
        "【作者补充要求】：{}\n【前文语境（只读勿输出）】：\n{before_ctx}\n\n【待改写选区】：\n{actual_slice}\n\n【后文语境（只读勿输出）】：\n{after_ctx}",
        if req.instruction.trim().is_empty() { "（无额外补充）" } else { req.instruction.trim() }
    );
    let client = LLMClient::new(workspace_root, Some(proj_dir.join("logs")));
    let raw = client.call_json("prose", &format!("selection_edit_ch{:02}", req.chapter_num), &sys, &user, Some(3000)).await?;
    let replacement = raw
        .get("replacement")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| AppError::llm("模型未返回有效的 replacement 候选文本"))?
        .to_string();
    let hunks = build_selection_hunks(req.start_utf16, actual_slice, &replacement);
    let mut protected_warnings = verify_protected_terms(actual_slice, &replacement, &effective_protected);
    for bad in &guards.forbidden_terms {
        if replacement.contains(bad.as_str()) {
            protected_warnings.push(format!("候选文本命中禁用词/竞品词「{bad}」，采纳将被拦截"));
        }
    }
    Ok(SelectionProposalResult {
        chapter_num: req.chapter_num,
        base_sha256: actual_sha,
        start_utf16: req.start_utf16,
        end_utf16: req.end_utf16,
        before_text: actual_slice.to_string(),
        proposed_text: replacement,
        hunks,
        protected_warnings,
    })
}

/// 原子采纳作者勾选的局部改动：校验写权限、字节摘要与合并后全文 Brief 约束 → 一次备份 → 逆序替换落盘 → 下游同步。
pub fn apply_selection_hunks(
    workspace_root: &Path,
    slug: &str,
    chapter_num: u32,
    expected_sha256: &str,
    hunks: &[AcceptedHunk],
) -> AppResult<ApplySelectionResult> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    ensure_workspace_action(&proj_dir, "polish_selection")?;
    let guards = load_brief_edit_guards(&proj_dir);
    let ch_path = proj_dir.join("chapters").join(format!("ch_{chapter_num:03}.md"));
    let orig = fs::read_to_string(&ch_path).map_err(|_| AppError::not_found("找不到目标章节正文"))?;
    let next = apply_hunks_to_text(&orig, expected_sha256, hunks)?;
    validate_merged_against_brief(&orig, &next, &guards)?;
    let backup_file = backup_chapter_snapshot(&proj_dir, chapter_num)?;
    atomic_write_text(&ch_path, &next)?;
    record_chapter_edit_and_detect_role_diff(&proj_dir, &[chapter_num], &orig);
    rebuild_manuscripts(&proj_dir)?;
    let detail = get_project_detail(workspace_root, slug)?;
    Ok(ApplySelectionResult {
        detail,
        new_sha256: exact_bytes_sha256(&next),
        backup_file,
        applied_count: hunks.len(),
    })
}
