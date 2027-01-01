//! 去除候选来源，打乱后才分配代号。平手保留原稿，弃稿与格式错误均不能通过默认值变成选中。
use super::*;

#[derive(Debug, Clone, Serialize)]
pub(crate) struct Decision {
    pub pick: Option<usize>,
    pub reason: String,
    pub tied: bool,
    pub excluded: Vec<usize>,
}

fn value(v: &Value, key: &str) -> AppResult<String> {
    v[key]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| AppError::llm(format!("试读回包缺少 {key}，没有擅自替模型做选择")))
}

#[derive(Clone, Copy, Serialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(super) enum Review {
    Accept,
    Revise,
    Rethink,
}

pub(super) fn review(v: &Value) -> AppResult<(Review, String)> {
    let revise = match value(v, "choice")?.to_ascii_lowercase().as_str() {
        "accept" => Review::Accept,
        "revise" => Review::Revise,
        "rethink" => Review::Rethink,
        _ => return Err(AppError::llm("未知试读意见，工作稿已保留")),
    };
    Ok((revise, value(v, "reason")?))
}

fn resolve(v: &Value, order: &[usize], keep_tie: bool) -> AppResult<Decision> {
    let reason = value(v, "reason")?;
    let choice = value(v, "choice")?.to_ascii_uppercase();
    // 旧评审可能只给最终选择，不从理由推算。显式淘汰与选择相矛盾时不交付。
    let mut excluded = vec![];
    if let Some(raw) = v.get("exclude") {
        for x in raw
            .as_array()
            .ok_or_else(|| AppError::llm("淘汰名单应为代号数组"))?
        {
            let id = x.as_str().unwrap_or("").trim().to_ascii_uppercase();
            let Some(index) = ("ABC"[..order.len()]).find(&id).filter(|_| id.len() == 1) else {
                return Err(AppError::llm("淘汰名单中的代号不存在"));
            };
            if !excluded.contains(&order[index]) {
                excluded.push(order[index]);
            }
        }
    }
    let pick = match choice.as_str() {
        "REJECT" => None,
        "TIE" if keep_tie => Some(0),
        "TIE" => order.first().copied(),
        label if label.len() == 1 && label.as_bytes()[0].is_ascii_uppercase() => Some(
            *order
                .get((label.as_bytes()[0] - b'A') as usize)
                .ok_or_else(|| AppError::llm("试读选择的代号不存在"))?,
        ),
        _ => return Err(AppError::llm("试读未返回明确的候选代号，未擅自选稿")),
    };
    if pick.is_some_and(|id| excluded.contains(&id)) || (choice == "TIE" && !excluded.is_empty()) {
        return Err(AppError::llm("评审的选择与淘汰名单矛盾，未选用候选"));
    }
    Ok(Decision {
        pick,
        excluded,
        reason,
        tied: choice == "TIE",
    })
}

pub(crate) async fn choose(
    client: &LLMClient,
    step: &str,
    brief: &str,
    items: &[&str],
    keep_tie: bool,
) -> AppResult<Decision> {
    if !(2..=3).contains(&items.len()) || items.iter().any(|s| s.trim().is_empty()) {
        return Err(AppError::invalid("比选需要有效候选"));
    }
    let mut order = (0..items.len()).collect::<Vec<_>>();
    order.sort_by_cached_key(|_| uuid::Uuid::new_v4());
    let labels = &"ABC"[..items.len()];
    let candidates: Value = labels
        .chars()
        .zip(&order)
        .map(|(c, i)| (c.to_string(), json!(items[*i])))
        .collect::<serde_json::Map<String, Value>>()
        .into();
    let packet = json!({"委托":brief,"候选":candidates});
    decide(
        client,
        step,
        &prompts::compare(labels),
        &packet,
        &format!(
            "从 {}、reject、tie 中选一个",
            labels
                .chars()
                .map(|c| c.to_string())
                .collect::<Vec<_>>()
                .join("、")
        ),
        |v| resolve(v, &order, keep_tie),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn excluded_cannot_win_or_tie_after_shuffle() {
        let vote = |c| {
            resolve(
                &json!({"choice":c,"reason":"证据","exclude":["b"]}),
                &[1, 0],
                true,
            )
        };
        assert_eq!(vote("A").unwrap().pick, Some(1));
        assert_eq!(vote("A").unwrap().excluded, vec![0]);
        assert!(vote("B").is_err());
        assert!(vote("tie").is_err());
        assert_eq!(vote("reject").unwrap().pick, None);
    }
    #[test]
    fn exact_ballot_no_position_or_unknown_fallback() {
        let vote = |choice| json!({"choice":choice,"reason":"有细节"});
        for (c, i) in [("A", 2), ("b", 0), ("C", 1)] {
            assert_eq!(resolve(&vote(c), &[2, 0, 1], false).unwrap().pick, Some(i));
        }
        for c in ["A or B", "1", "C", "", "all", "other"] {
            assert!(resolve(&vote(c), &[1, 0], true).is_err());
        }
        assert!(resolve(&json!({"choice":"A"}), &[0, 1], true).is_err());
        assert_eq!(resolve(&vote("tie"), &[1, 0], true).unwrap().pick, Some(0));
        assert_eq!(resolve(&vote("reject"), &[1, 0], true).unwrap().pick, None);
        assert!(review(&vote("A")).is_err());
    }
}

/// 未决选票只继承明确的淘汰记录。没被淘汰也不表示当选，仍须原评审给出决定。
fn retain_exclusions(first: &Value, corrected: &mut Value) -> AppResult<()> {
    let mut labels = Vec::new();
    if let Some(ids) = first["exclude"].as_array() {
        labels.extend(ids.iter().cloned());
    }
    if let Some(rows) = first.as_array() {
        for row in rows.iter().filter(|r| r["exclude"] == true) {
            if let Some(id) = row["id"].as_str().or_else(|| row["label"].as_str()) {
                labels.push(json!(id));
            }
        }
    }
    if !labels.is_empty() {
        if let Some(ids) = corrected.get("exclude") {
            labels.extend(
                ids.as_array()
                    .ok_or_else(|| AppError::llm("补正的淘汰名单不是代号数组"))?
                    .iter()
                    .cloned(),
            );
        }
        corrected["exclude"] = Value::Array(labels);
    }
    Ok(())
}

#[test]
fn clarification_keeps_explicit_exclusions_but_never_infers_a_winner() {
    let first = json!([{"id":"A","exclude":true,"reason":"偏题","private":"secret"},{"id":"B","exclude":false}]);
    assert!(response::decision(&mut first.clone()).is_err());
    let public = response::public_notes(&first);
    assert_eq!(public[0], json!({"id":"A","exclude":true,"reason":"偏题"}));
    let mut correction = json!({"choice":"A","reason":"意外","exclude":[]});
    retain_exclusions(&first, &mut correction).unwrap();
    assert!(resolve(&correction, &[1, 0], true).is_err());
    correction["choice"] = json!("B");
    assert_eq!(resolve(&correction, &[1, 0], true).unwrap().pick, Some(0));
}

/// 评审意图不明确时，不用位置、分数或条件式评语替模型投票。只补一次，候选和代号不变。
pub(super) async fn decide<T>(
    client: &LLMClient,
    step: &str,
    sys: &str,
    packet: &Value,
    allowed: &str,
    parse: impl Fn(&Value) -> AppResult<T>,
) -> AppResult<T> {
    use crate::novel::llm::JsonPolicy;
    let (mut draft, route, budget) = client
        .json_draft(
            "reasoning",
            step,
            sys,
            &packet.to_string(),
            Some(16384),
            JsonPolicy::Review(response::read_ballot),
        )
        .await?;
    if response::decision(&mut draft).is_ok() {
        if let Ok(v) = parse(&draft) {
            return Ok(v);
        }
    }
    // 保持匿名，不把附加消息、思考内容、服务端字段回灌给评审。
    let mut ask = json!({"原任务":packet,"需要补正":format!("上次缺少明确的单一决定或理由，或选择与淘汰矛盾。{allowed}。请只交整组的最终决定。")});
    if packet.get("候选").is_some() {
        let mut prior = json!({});
        retain_exclusions(&draft, &mut prior)?;
        ask["不得选回"] = prior.get("exclude").cloned().unwrap_or_else(|| json!([]));
    } else {
        ask["上次公开意见"] = json!(response::public_notes(&draft));
    }
    let mut corrected = client
        .request_patch(
            &route,
            &format!("{step}_decision_repair"),
            &format!(
                "{sys}\n不要逐项列表。只返回一个 JSON 对象，choice 和 reason 均为非空字符串，不得选回已淘汰者。"
            ),
            &ask.to_string(),
            budget,
        )
        .await?
        .ok_or_else(|| AppError::llm("补正后仍无可解析的试读选择，未选用候选"))?;
    response::ballot_envelope(&mut corrected).map_err(AppError::llm)?;
    response::decision(&mut corrected).map_err(AppError::llm)?;
    if packet.get("候选").is_some() {
        retain_exclusions(&draft, &mut corrected)?;
    }
    parse(&corrected)
}
