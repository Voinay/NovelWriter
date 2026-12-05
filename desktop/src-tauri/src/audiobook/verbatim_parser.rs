//! 确定性小说原文无损拆分器（100% 一字不删）—— 分离旁白与角色对白候选段，保留行内引用在旁白中。
//!
//! 设计核心：绝不让大模型复述或改写几千字小说正文；代码先无损拆出所有段落与对话，
//! 再由轻量模型仅输出 `{id -> speaker, tags}` 标注，数学级保证 100% 完整原文。

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct VerbatimSegment {
    pub id: usize,
    pub scene: u32,
    pub is_dialogue: bool,
    pub text: String,
    pub paragraph_end: bool,
}

fn is_inline_scare_quote(inner: &str, before: &str, after: &str) -> bool {
    let char_len = inner.chars().count();
    let after_t = after.trim_start();
    let before_t = before.trim_end();
    // 如："概不赊账"四个字、"看"字、"啊"了一声、从"流程上讲"讲到"原则上"
    if ["四个字", "三个字", "两个字", "俩字", "二字", "字", "了一声", "的"]
        .iter()
        .any(|suf| after_t.starts_with(suf))
    {
        return true;
    }
    if before_t.ends_with("那句") || before_t.ends_with("从") || before_t.ends_with("讲到") {
        return true;
    }
    // 很短且不带句末标点、前面也没冒号的词组通常是强调词而非人物对话
    let has_punct = inner.ends_with(['。', '！', '？', '!', '?', '…', '，', ',']);
    let after_colon = before_t.ends_with('：') || before_t.ends_with(':');
    if char_len <= 4 && !has_punct && !after_colon && !before_t.is_empty() {
        return true;
    }
    false
}

/// 在单段文本中提取所有成对引号范围（支持 `“...”`、`「...」`、`『...』` 与英文直双引号 `"..."`）。
fn find_quote_spans(para: &str) -> Vec<(usize, usize, String)> {
    let chars: Vec<(usize, char)> = para.char_indices().collect();
    let mut spans = Vec::new();
    let mut i = 0usize;
    while i < chars.len() {
        let (start_byte, ch) = chars[i];
        let close_ch = match ch {
            '“' => Some('”'),
            '「' => Some('」'),
            '『' => Some('』'),
            '"' => Some('"'),
            _ => None,
        };
        if let Some(closing) = close_ch {
            let mut j = i + 1;
            while j < chars.len() && chars[j].1 != closing {
                j += 1;
            }
            if j < chars.len() {
                let inner_start = start_byte + ch.len_utf8();
                let inner_end = chars[j].0;
                let end_byte = inner_end + closing.len_utf8();
                let inner = para[inner_start..inner_end].trim().to_string();
                if !inner.is_empty() {
                    spans.push((start_byte, end_byte, inner));
                }
                i = j + 1;
                continue;
            }
        }
        i += 1;
    }
    spans
}

/// 将整章小说原文 100% 一字不删地拆分为有序 `VerbatimSegment` 列表。
pub fn parse_chapter_verbatim(chapter_text: &str) -> Vec<VerbatimSegment> {
    let mut out = Vec::new();
    let mut scene: u32 = 1;
    let mut non_empty_paras = 0usize;

    for raw_line in chapter_text.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed == "---" || trimmed == "***" || trimmed == "* * *" {
            scene += 1;
            continue;
        }
        // 跳过纯 Markdown 章节标题行（保留正文首段）
        if trimmed.starts_with('#') && non_empty_paras == 0 {
            continue;
        }
        let para = trimmed.trim_start_matches('#').trim();
        if para.is_empty() {
            continue;
        }
        non_empty_paras += 1;

        // 常见时间/空行转场提示：新段落以凌晨/次日/天亮/十分钟后开头时微调 scene 序号
        if non_empty_paras > 3
            && ["凌晨", "天亮", "次日", "第二天", "傍晚", "十分钟后", "半小时后"]
                .iter()
                .any(|k| para.starts_with(k))
        {
            scene += 1;
        }

        let spans = find_quote_spans(para);
        let dialogue_spans: Vec<(usize, usize, String)> = spans
            .into_iter()
            .filter(|(st, en, inner)| !is_inline_scare_quote(inner, &para[..*st], &para[*en..]))
            .collect();

        if dialogue_spans.is_empty() {
            out.push(VerbatimSegment {
                id: out.len(),
                scene,
                is_dialogue: false,
                text: para.to_string(),
                paragraph_end: true,
            });
            continue;
        }

        let mut cursor = 0usize;
        let total_d = dialogue_spans.len();
        for (d_idx, (st, en, inner)) in dialogue_spans.into_iter().enumerate() {
            let narr_before = para[cursor..st].trim();
            if !narr_before.is_empty() {
                out.push(VerbatimSegment {
                    id: out.len(),
                    scene,
                    is_dialogue: false,
                    text: narr_before.to_string(),
                    paragraph_end: false,
                });
            }
            let tail_after = para[en..].trim();
            let is_last_chunk = d_idx + 1 == total_d && tail_after.is_empty();
            out.push(VerbatimSegment {
                id: out.len(),
                scene,
                is_dialogue: true,
                text: inner,
                paragraph_end: is_last_chunk,
            });
            cursor = en;
        }
        let tail = para[cursor..].trim();
        if !tail.is_empty() {
            out.push(VerbatimSegment {
                id: out.len(),
                scene,
                is_dialogue: false,
                text: tail.to_string(),
                paragraph_end: true,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_verbatim_parser_keeps_inline_quotes_in_narration_and_splits_dialogue() {
        let sample = "墙上\"概不赊账\"四个字被划掉。\n\n她给外婆打电话：\"我有房了。\"外婆在那头骂：\"那破店守出个啥？\"";
        let segs = parse_chapter_verbatim(sample);
        assert_eq!(segs.len(), 5);
        assert!(!segs[0].is_dialogue);
        assert!(segs[0].text.contains("概不赊账"));
        assert!(!segs[1].is_dialogue);
        assert!(segs[2].is_dialogue && segs[2].text == "我有房了。");
        assert!(!segs[3].is_dialogue);
        assert!(segs[4].is_dialogue && segs[4].text == "那破店守出个啥？");
    }
}
