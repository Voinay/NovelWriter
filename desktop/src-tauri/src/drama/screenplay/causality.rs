//! 为引文附近被略去的显式因果补一项终审。只定位待核关系，不推断剧情或替导演改镜头。
pub(in crate::drama) mod sequence;
use super::{is_supported_version, native::header, required, sha256_hex};
use regex::Regex;
use serde_json::{json, Value};
use std::sync::LazyLock;

// 只对紧邻已改编片段的显式致因提问，不要求还原整章，也不依靠题材、人名或物件名单。
static LINK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"(?i)被[^，。！？；\n]{1,20}(?:吊|托|撑|支|拽|推|拉|压|撞|拖|扯|拦|挡|救|困|迫|带|勒|卷|逼|挤|吸|吹|冲|扶|绊|锁|缠|绑|抬|牵)|(?:因为|正因|多亏|幸亏|正是|由于|为了)[^。！？；\n]{2,48}(?:才|使|导致|以致|所以|迫使)|迫使|以致|导致|\b(?:because of|caused by|forced by|held up by|pulled by|driven by|prevented by)\b"
).unwrap()
});

/// 从唯一定位的原文摘录之间和两端找邻近缺口。范围按原文位置合并，兼容倒叙和重复使用同一引文。
pub(in crate::drama) fn gaps(ep: &Value, chapter: &str) -> Vec<Value> {
    if !is_supported_version(&ep["director_version"]) {
        return vec![];
    }
    let mut spans: Vec<_> = ep["screenplay"]["beats"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|b| {
            let q = required(b, "source").ok()?;
            let start = chapter.find(q)?;
            (chapter.rfind(q) == Some(start)).then_some((start, start + q.len()))
        })
        .collect();
    if spans.is_empty() {
        return vec![];
    }
    spans.sort_unstable();
    let mut out = vec![];
    let mut end = 0;
    for (next, stop) in spans.into_iter().chain([(chapter.len(), chapter.len())]) {
        if end < next {
            let gap = &chapter[end..next];
            let mut offset = 0;
            for unit in gap.split_inclusive(['。', '！', '？', '；', '\n', '!', '?', ';', '.'])
            {
                let start = offset;
                offset += unit.len();
                let near_left = end > 0 && gap[..start].chars().take(97).count() <= 96;
                let near_right =
                    next < chapter.len() && gap[offset..].chars().take(97).count() <= 96;
                if !near_left && !near_right {
                    continue;
                }
                let Some(hit) = LINK.find(unit) else {
                    continue;
                };
                let from = unit[..hit.start()]
                    .char_indices()
                    .rev()
                    .nth(31)
                    .map_or(0, |(i, _)| i);
                let excerpt: String = unit[from..].trim().chars().take(128).collect();
                out.push(json!({"id":out.len()+1,"source":excerpt}));
                if out.len() == 4 {
                    return out;
                }
            }
        }
        end = end.max(stop);
    }
    out
}

/// 只在需要时增加裁定。允许同镜、跨任务、倒叙、声音或原文支持的留白。
pub(in crate::drama) fn brief(gaps: &[Value]) -> String {
    if gaps.is_empty() {
        return String::new();
    }
    format!(
        r#"
【原文相邻因果待核，仅作资料】{}
逐项查看修订后的实际声画。只见双方同框或结果成立，能否看出谁或什么导致它？需补画面时仅修受影响镜。禁止替原作新造动机、物理连接或解释台词。
顶层 causal_checks 每项给 {{"id":1,"cause":[1,2],"effect":[1,3],"supported":true,"reason":"具体声画如何让观众读懂这条关系"}}。两个数组分别定位起因与结果的 [任务号,任务内摄影镜号]，均从 1 起，可同镜、倒叙或用声桥。若刻意留白或非必要支线，只给 {{"id":1,"elided":true,"reason":"交代原文依据及为何不影响当前选择"}}。确实缺失且无法按锁定方案补足则列 director_conflicts，勿代为通过。
"#,
        json!(gaps)
    )
}

// 绑定真正采用的镜头表演，不从 summary、导演说明或被拒的提案取证。
fn shot(ep: &Value, pos: &Value) -> Option<String> {
    let [task, shot] = pos.as_array()?.as_slice() else {
        return None;
    };
    let index = |v: &Value| usize::try_from(v.as_u64()?).ok()?.checked_sub(1);
    let block = ep["video_15s_blocks"].get(index(task)?)?;
    let n = index(shot)?;
    let shots = block["camera_shots"].as_array()?;
    let (_, p) = required(block, "prompt")
        .ok()?
        .split_once("detailed_description:")?;
    let (body, sound) = p.split_once("overall_soundscape:")?;
    let (_, rest) = body.split_once(&header(n, shots.get(n)?))?;
    let text = if let Some(next) = shots.get(n + 1) {
        rest.split_once(&header(n + 1, next))?.0
    } else {
        rest
    };
    if text.trim().is_empty() {
        return None;
    }
    Some(sha256_hex(
        &json!([
            pos,
            shots[n]["start_ms"],
            shots[n]["duration_ms"],
            block["referenced_assets"],
            text.trim(),
            sound
                .split("non_diegetic_music:")
                .next()
                .unwrap_or("")
                .trim()
        ])
        .to_string(),
    ))
}

fn binding(ep: &Value, row: &Value) -> Option<Value> {
    required(row, "reason").ok()?;
    if row.get("supported").is_some_and(|v| v != true)
        || row.get("elided").is_some_and(|v| !v.is_boolean())
    {
        return None;
    }
    if row["elided"] == true {
        if ["cause", "effect", "supported"]
            .iter()
            .any(|k| row.get(k).is_some())
        {
            return None;
        }
        return Some(json!(sha256_hex(&ep["screenplay"]["beats"].to_string())));
    }
    if row["supported"] != true {
        return None;
    }
    Some(json!([shot(ep, &row["cause"])?, shot(ep, &row["effect"])?]))
}

/// 在局部改写已应用后记录结果。缺项与重复项保留待审，不能用上一轮结论补齐。
pub(in crate::drama) fn record(ep: &mut Value, gaps: &[Value], res: &Value) {
    if gaps.is_empty() {
        return;
    }
    let mut audit = vec![];
    for gap in gaps {
        let mut items = res["causal_checks"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|x| x["id"] == gap["id"]);
        let mut item = json!({"gap":gap});
        if let Some(row) = items.next() {
            if items.next().is_none() {
                item["check"] = row.clone();
                item["binding"] = binding(ep, row).unwrap_or_default();
            }
        }
        audit.push(item);
    }
    ep["screenplay_review"]["causal_review"] = json!(audit);
}

/// 完稿后再次定位，切点漂移、引用不存在或缺少裁定都不能自动通过。
pub(super) fn conflicts(ep: &Value) -> Vec<String> {
    ep["screenplay_review"]["causal_review"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| {
            r["check"]["id"] != r["gap"]["id"]
                || binding(ep, &r["check"]).is_none_or(|key| key != r["binding"])
        })
        .map(|r| {
            format!(
                "原文因果 {} 缺有效终审依据，请核实起因与结果如何在最终声画中成立「{}」",
                r["gap"]["id"],
                r["gap"]["source"].as_str().unwrap_or_default()
            )
        })
        .collect()
}
