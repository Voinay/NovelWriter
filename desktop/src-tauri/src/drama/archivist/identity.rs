//! 仅给场记提供本段可核对的道具消歧线索。卡片不能证明当场发生了动作，也不能代替正文。
use serde_json::{json, Value};

fn visible_name(name: &str, text: &str) -> bool {
    if name.chars().count() < 2 {
        return false;
    }
    if text.contains(name) {
        return true;
    }
    let mut it = name.chars().rev();
    let (Some(b), Some(a)) = (it.next(), it.next()) else {
        return false;
    };
    ('一'..='鿿').contains(&a) && ('一'..='鿿').contains(&b) && text.contains(&format!("{a}{b}"))
}

/// 只列“本段提及者的卡片提及另一件道具”，不复制卡里的其他情节、结局或所有者。
pub(super) fn links(assets: &Value, text: &str) -> Vec<Value> {
    let Some(props) = assets["prop_sheets"].as_array() else {
        return vec![];
    };
    let mut links = vec![];
    for p in props {
        let Some(name) = p["name"].as_str().map(str::trim).filter(|n| !n.is_empty()) else {
            continue;
        };
        if !visible_name(name, text)
            && !p["aliases"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .any(|a| visible_name(a.trim(), text))
        {
            continue;
        }
        let Some(desc) = p["description"].as_str() else {
            continue;
        };
        for q in props {
            let Some(target) = q["name"].as_str().map(str::trim) else {
                continue;
            };
            if target.chars().count() < 2 || name.contains(target) || !desc.contains(target) {
                continue;
            }
            // 同一句另有与本段相同的短语才关联。只显示原文中已有的线索，不截取描述拼接新断言。
            for line in desc
                .split(['。', '！', '？', '.', '!', '?', '\n', '；', ';'])
                .filter(|l| l.contains(target))
            {
                let mut best = String::new();
                for span in line.split(target).flat_map(|s| s.split(name)) {
                    let chars: Vec<_> = span.chars().take(180).collect();
                    for size in (3..=8).rev() {
                        if size <= best.chars().count() {
                            break;
                        }
                        if let Some(cue) = chars
                            .windows(size)
                            .filter(|w| w.iter().all(|c| c.is_alphanumeric()))
                            .map(|w| w.iter().collect::<String>())
                            .find(|s| text.contains(s))
                        {
                            best = cue;
                            break;
                        }
                    }
                }
                if !best.is_empty() {
                    links.push(json!({"card":name,"mentions":target,"shared_phrase":best}));
                    if links.len() >= 8 {
                        return links;
                    }
                    break;
                }
            }
        }
    }
    links
}

#[test]
fn cross_card_identity_needs_a_local_cue_and_does_not_copy_future_events() {
    let a = json!({"prop_sheets":[{"name":"旧银哨","description":"银哨响时能唤醒石像旁的铜鸟。最后王宫坍塌。"},{"name":"铜鸟"},{"name":"木鸟"}]});
    assert!(links(&a, "她拿出银哨。").is_empty());
    assert!(links(&a, "石像旁传来声响。").is_empty());
    let v = links(&a, "她在石像旁吹响银哨，小鸟动了。");
    assert_eq!(v.len(), 1);
    assert_eq!(v[0]["mentions"], "铜鸟");
    assert!(!json!(v).to_string().contains("王宫"));
}
