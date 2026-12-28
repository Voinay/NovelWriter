//! 只筛选本次编译可见的变体，不改资产库或重排真实 ID。
use super::{describe, token_id};
use serde_json::Value;

/// 编剧先见基础演员与道具。可变的选图依据在剧本锁定后提供。
pub(in crate::drama) fn writer_tokens(tokens: &[String]) -> String {
    tokens
        .iter()
        .filter(|t| !token_id(t).contains("__"))
        .cloned()
        .collect::<Vec<_>>()
        .join(", ")
}

/// 伤后造型按原卡 ID 排除，不能因删去前一个变体而改变后续卡的序号。
pub(in crate::drama) fn chapter_tokens(
    mut tokens: Vec<String>,
    styled: &Value,
    text: &str,
    directed: bool,
) -> Vec<String> {
    if !directed {
        return tokens;
    }
    let mut withheld = std::collections::HashSet::new();
    let injury = [
        "负伤",
        "受伤",
        "伤后",
        "带伤",
        "脚伤",
        "骨折",
        "伤口",
        "绷带",
        "纱布",
        "拄拐",
        "石膏",
        "一瘸一拐",
        "瘸着",
        "跛行",
    ];
    let Some(cards) = styled["character_sheets"].as_array() else {
        return tokens;
    };
    let mut owner = "";
    let mut known = std::collections::HashSet::new();
    for clause in text.split(['。', '！', '？', '，', '；', '\n']) {
        if clause.is_empty() {
            owner = "";
            continue;
        }
        if let Some(last) = cards
            .iter()
            .filter_map(|p| p["name"].as_str())
            .filter(|s| !s.is_empty())
            .filter_map(|n| clause.rfind(n).map(|i| (i, n)))
            .max()
        {
            owner = last.1
        }
        if !owner.is_empty()
            && injury.iter().any(|k| clause.contains(k))
            && !["没受伤", "未受伤", "没有受伤", "没有伤口", "毫发无伤"]
                .iter()
                .any(|n| clause.contains(n))
        {
            known.insert(owner);
        }
    }
    for c in cards {
        let (Some(key), Some(name)) = (c["asset_id"].as_str(), c["name"].as_str()) else {
            continue;
        };
        if known.contains(name) {
            continue;
        }
        for (i, v) in c["outfit_variants"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            let desc = format!("{} {}", v["variant_name"], v["outfit_prompt"]);
            if injury.iter().any(|k| desc.contains(k)) {
                let id = v["asset_id"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("{key}__outfit-{:02}", i + 1));
                withheld.insert(id);
            }
        }
    }
    tokens.retain(|t| !withheld.contains(token_id(t)));
    tokens
}

/// 把可用变体放到导演而非编剧的工作材料中，保留原始 ID。
pub(in crate::drama) fn director_variants(
    tokens: &[String],
    chapter: &str,
    roster: Option<&Value>,
    assets: &Value,
) -> String {
    let variants = tokens
        .iter()
        .filter(|t| token_id(t).contains("__"))
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "\n可选状态图（须核对事件发生时点，选图不得补写剧情）{variants}{}",
        describe(chapter, roster, assets, Some(tokens))
    )
}
