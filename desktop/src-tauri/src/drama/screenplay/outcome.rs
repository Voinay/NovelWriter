//! 结局对照只提示有原句可查的差异，不根据数字相似度重写剧本、调度或判定剧情错误。
use regex::Regex;
use serde_json::{json, Value};
use std::sync::LazyLock;

fn number(s: &str) -> Option<u32> {
    if let Ok(n) = s.parse() {
        return Some(n);
    }
    let digit = |v: &str| {
        let c = match v {
            "两" => '二',
            _ if v.chars().count() == 1 => v.chars().next()?,
            _ => return None,
        };
        "零一二三四五六七八九"
            .chars()
            .position(|x| x == c)
            .map(|i| i as u32)
    };
    if let Some((a, b)) = s.split_once('十') {
        return Some(
            (if a.is_empty() { 1 } else { digit(a)? }) * 10
                + if b.is_empty() { 0 } else { digit(b)? },
        );
    }
    digit(s)
}

fn excerpt(text: &str, at: usize) -> String {
    let before = text[..at]
        .char_indices()
        .rev()
        .nth(19)
        .map_or(0, |(i, _)| i);
    text[before..].chars().take(52).collect()
}

/// 限于最终拍的单一明示数量。只比同一短语或显式汇总，不能拿拍号、时间、多人次当物件数。
pub(super) fn note(doc: &Value) -> Option<String> {
    static COUNT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"([零一二三四五六七八九十两0-9]+)([个枚只盏张把扇条束颗件座道朵幅支辆封本块口面双对人次])(\p{Han}{0,4})"
    ).unwrap()
    });
    static TOTAL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"(?:一共|合计|总共|共计|总计)([零一二三四五六七八九十两0-9]+)[个枚只盏张把扇条束颗件座道朵幅支辆封本块口面双对人次]|([零一二三四五六七八九十两0-9]+)\p{Han}{1,4}?(?:并存|同在|齐聚|同时出现)"
    ).unwrap()
    });
    let beat = doc["beats"].as_array()?.last()?;
    let q = beat["source"].as_str()?;
    let action = beat["action"].as_str()?;
    let mut items = COUNT.captures_iter(q);
    let src = items.next()?;
    if items.next().is_some()
        || ["大约", "至少", "最多", "可能", "大概", "约有"]
            .iter()
            .any(|k| q.contains(k))
    {
        return None;
    }
    let original = number(&src[1])?;
    let diff = |m: regex::Match<'_>| {
        let n = number(m.as_str())?;
        (n != original).then(|| (n, m.start()))
    };
    let (n, at) = TOTAL
        .captures_iter(action)
        .filter_map(|c| c.get(1).or_else(|| c.get(2)))
        .find_map(diff)
        .or_else(|| {
            COUNT.captures_iter(action).find_map(|c| {
                if src[2] != c[2] || src[3].is_empty() || src[3] != c[3] {
                    return None;
                }
                diff(c.get(1)?)
            })
        })?;
    Some(format!("结局原句「{}」含数量 {original}，末拍「{}」出现 {n}。核对对象是否相同、旧状态是否误计入新结果，并检查是否为展示结果新增了动作。",excerpt(q,src.get(1)?.start()),excerpt(action,at)))
}

/// 数量疑点与末镜改写同时出现时，让审稿人直接看到改动处，无需猜测英文动作的含义。
pub(super) fn edit_excerpt(before: &Value, after: &Value) -> Option<String> {
    fn last(t: &Value) -> Option<&str> {
        t["prompt"]
            .as_str()?
            .split_once("detailed_description:")?
            .1
            .split_once("overall_soundscape:")?
            .0
            .rsplit_once("[Shot ")?
            .1
            .split_once("] ")
            .map(|(_, s)| s.trim())
    }
    let (a, b) = (last(before)?, last(after)?);
    if a == b {
        return None;
    }
    let common = a.chars().zip(b.chars()).take_while(|(x, y)| x == y).count();
    let focus = |s: &str| {
        let skip = common.saturating_sub(10);
        let mut chars = s.chars().skip(skip);
        let mut sample = chars.by_ref().take(175).collect::<String>();
        if skip > 0 {
            sample.insert(0, '…');
        }
        if chars.next().is_some() {
            sample.push('…');
        }
        sample
    };
    Some(format!(
        "拍前核文 · 末镜终审改写节选，请核实动作是否符合原文。改前「{}」改后「{}」",
        focus(a),
        focus(b)
    ))
}

/// 为同一轮导演、终审保留末拍引文及真实原文收束，允许非线性叙事和暂缓揭示。
pub(super) fn brief(doc: &Value, chapter: &str) -> String {
    let Some(last) = doc["beats"].as_array().and_then(|a| a.last()) else {
        return String::new();
    };
    let start = chapter.char_indices().rev().nth(159).map_or(0, |(i, _)| i);
    let quote: String = last["source"]
        .as_str()
        .unwrap_or_default()
        .chars()
        .take(150)
        .collect();
    let context = json!({"原文末段":&chapter[start..],"末拍引文":quote});
    format!("\n【收束对照，仅作证据】{context} {}按实际叙事顺序核对结果、数量和人物最终状态。可留白、倒叙或用反应揭示。不要为了拍清结果新增改变结局的动作。\n",note(doc).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compare(source: &str, action: &str) -> Option<String> {
        note(&json!({"beats":[{"source":source,"action":action}]}))
    }

    #[test]
    fn ending_is_a_comparison_not_a_constraint_on_style() {
        assert!(compare("港口只剩两艘船。", "她背向港口。").is_none());
        assert!(compare("门前两盏灯。", "从背后看去，2盏灯。").is_none());
        assert!(compare("三张票。", "他抬手两次。").is_none());
        assert!(compare("十一个座位。", "十一个座位。").is_none());
        assert!(compare("至少两张票。", "三张票。").is_none());
        assert!(compare("两扇门，三把锁。", "现在合计五把锁。").is_none());
        assert!(compare("三张票。", "推到手上，两张票。").is_some());
        assert!(compare("十二把椅子。", "共计11把椅子。").is_some());
        let doc = json!({"beats":[{"source":"窗台留下两只花盆。","action":"新旧三盆并存。"}]});
        let flag = note(&doc).unwrap();
        let text = brief(&doc, "很久以前。后来谁也没回来。");
        assert!(text.contains(&flag) && text.contains("后来谁也没回来"));
        let ep = json!({"screenplay":doc,"director_version":super::super::VERSION});
        assert!(super::super::source_context(&ep, "窗台留下两只花盆。").contains(&flag));
        assert!(super::super::source_context(&json!({}), "原文").is_empty());
    }
}
