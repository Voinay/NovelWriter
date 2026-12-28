//! 选区局部精修底层纯函数：未 trim 精确字节 SHA-256、UTF-16 边界换算、字级 Diff 与多选区逆序替换。

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::response::{AppError, AppResult};

/// 单行内的字符级差异切片。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CharDiffPiece {
    /// `"same"` | `"del"` | `"ins"`
    pub kind: String,
    pub text: String,
}

/// 单段可勾选采纳的局部改动块。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectionHunk {
    pub hunk_id: String,
    pub start_utf16: usize,
    pub end_utf16: usize,
    pub before: String,
    pub after: String,
    pub del_pieces: Vec<CharDiffPiece>,
    pub ins_pieces: Vec<CharDiffPiece>,
}

/// 作者确认采纳的单处局部改动（按原 UTF-16 坐标与原文校验）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcceptedHunk {
    pub start_utf16: usize,
    pub end_utf16: usize,
    pub before: String,
    pub after: String,
}

/// 计算正文未 trim 的精确字节 SHA-256（与 `sync_guard::chapter_text_hash` 分离）。
pub fn exact_bytes_sha256(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

/// 将 UTF-16 半开区间安全转换为 Rust UTF-8 字节区间（严禁落入代理对或字符中间）。
pub fn utf16_range_to_byte_range(text: &str, start_u16: usize, end_u16: usize) -> AppResult<(usize, usize)> {
    if start_u16 > end_u16 {
        return Err(AppError::invalid("选区起止 UTF-16 坐标非法"));
    }
    let mut cur_u16 = 0usize;
    let mut start_b = if start_u16 == 0 { Some(0) } else { None };
    let mut end_b = if end_u16 == 0 { Some(0) } else { None };
    for (byte_idx, ch) in text.char_indices() {
        let next_u16 = cur_u16 + ch.len_utf16();
        let next_b = byte_idx + ch.len_utf8();
        if start_b.is_none() && next_u16 == start_u16 {
            start_b = Some(next_b);
        }
        if end_b.is_none() && next_u16 == end_u16 {
            end_b = Some(next_b);
        }
        if start_u16 > cur_u16 && start_u16 < next_u16 {
            return Err(AppError::invalid("选区起点落在 UTF-16 代理对中间"));
        }
        if end_u16 > cur_u16 && end_u16 < next_u16 {
            return Err(AppError::invalid("选区终点落在 UTF-16 代理对中间"));
        }
        cur_u16 = next_u16;
    }
    match (start_b, end_b) {
        (Some(s), Some(e)) if s <= e => Ok((s, e)),
        _ => Err(AppError::invalid(format!(
            "选区 UTF-16 坐标 [{start_u16}, {end_u16}) 超出当前正文长度（{cur_u16}）"
        ))),
    }
}

/// 计算单段前后的字级前后缀公共切分（O(N) 快速稳定，零卡顿）。
pub fn build_char_diff(before: &str, after: &str) -> (Vec<CharDiffPiece>, Vec<CharDiffPiece>) {
    let a: Vec<char> = before.chars().collect();
    let b: Vec<char> = after.chars().collect();
    let mut head = 0;
    while head < a.len() && head < b.len() && a[head] == b[head] {
        head += 1;
    }
    let mut tail = 0;
    while tail < a.len() - head && tail < b.len() - head && a[a.len() - 1 - tail] == b[b.len() - 1 - tail] {
        tail += 1;
    }
    let mut del = Vec::new();
    let mut ins = Vec::new();
    if head > 0 {
        let s: String = a[..head].iter().collect();
        del.push(CharDiffPiece { kind: "same".into(), text: s.clone() });
        ins.push(CharDiffPiece { kind: "same".into(), text: s });
    }
    if head < a.len() - tail {
        del.push(CharDiffPiece { kind: "del".into(), text: a[head..a.len() - tail].iter().collect() });
    }
    if head < b.len() - tail {
        ins.push(CharDiffPiece { kind: "ins".into(), text: b[head..b.len() - tail].iter().collect() });
    }
    if tail > 0 {
        let s: String = a[a.len() - tail..].iter().collect();
        del.push(CharDiffPiece { kind: "same".into(), text: s.clone() });
        ins.push(CharDiffPiece { kind: "same".into(), text: s });
    }
    (del, ins)
}

/// 将选区改前/改后拆成可逐段勾选采纳的 Hunk（保留原始 `\r\n` / `\n` 与精确 UTF-16 坐标）。
pub fn build_selection_hunks(base_start_u16: usize, before: &str, after: &str) -> Vec<SelectionHunk> {
    let b_lines: Vec<&str> = before.split_inclusive('\n').collect();
    let a_lines: Vec<&str> = after.split_inclusive('\n').collect();
    if b_lines.len() == a_lines.len() && b_lines.len() > 1 {
        let mut hunks = Vec::new();
        let mut cursor = base_start_u16;
        for (idx, (&bl, &al)) in b_lines.iter().zip(a_lines.iter()).enumerate() {
            let len_u16: usize = bl.chars().map(char::len_utf16).sum();
            if bl != al {
                let (del_pieces, ins_pieces) = build_char_diff(bl, al);
                hunks.push(SelectionHunk {
                    hunk_id: format!("hunk-{}", idx + 1),
                    start_utf16: cursor,
                    end_utf16: cursor + len_u16,
                    before: bl.to_string(),
                    after: al.to_string(),
                    del_pieces,
                    ins_pieces,
                });
            }
            cursor += len_u16;
        }
        return hunks;
    }
    if before == after {
        return Vec::new();
    }
    let len_u16: usize = before.chars().map(char::len_utf16).sum();
    let (del_pieces, ins_pieces) = build_char_diff(before, after);
    vec![SelectionHunk {
        hunk_id: "hunk-1".into(),
        start_utf16: base_start_u16,
        end_utf16: base_start_u16 + len_u16,
        before: before.to_string(),
        after: after.to_string(),
        del_pieces,
        ins_pieces,
    }]
}

/// 纯内存无副作用验证并按原坐标逆序应用多处非重叠局部改动。
pub fn apply_hunks_to_text(content: &str, expected_sha256: &str, hunks: &[AcceptedHunk]) -> AppResult<String> {
    if exact_bytes_sha256(content) != expected_sha256 {
        return Err(AppError::invalid("正文基线已变化（可能同时被手改或覆盖），请重新获取选区建议后再采纳"));
    }
    if hunks.is_empty() {
        return Err(AppError::invalid("请至少勾选 1 处改动再采纳"));
    }
    let mut resolved = Vec::with_capacity(hunks.len());
    for h in hunks {
        let (sb, eb) = utf16_range_to_byte_range(content, h.start_utf16, h.end_utf16)?;
        if &content[sb..eb] != h.before {
            return Err(AppError::invalid("所选坐标处的原文与候选基线不匹配，已阻止错位贴入"));
        }
        resolved.push((sb, eb, h.after.as_str()));
    }
    resolved.sort_by_key(|&(sb, eb, _)| (sb, eb));
    for w in resolved.windows(2) {
        if w[0].1 > w[1].0 || (w[0].0 == w[1].0 && w[0].1 == w[1].1) {
            return Err(AppError::invalid("多处勾选的选区存在重叠冲突，请取消重叠项后再采纳"));
        }
    }
    let mut out = content.to_string();
    for (sb, eb, after) in resolved.into_iter().rev() {
        out.replace_range(sb..eb, after);
    }
    Ok(out)
}
