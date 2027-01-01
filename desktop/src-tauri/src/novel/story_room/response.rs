//! 只解包唯一的公开回复，忽略协议附带的非正文消息。不拼稿，不从多个答案中挑第一个。
use super::*;
use crate::novel::json_parser::strip_thinking;

/// 整份解析，不在评分矩阵、多个对象或撰稿正文中搜索恰好可用的第一张票。
fn complete(raw: &str) -> Result<Value, String> {
    let src = strip_thinking(raw);
    let text = src
        .strip_prefix("```json")
        .or_else(|| src.strip_prefix("```"))
        .and_then(|s| s.strip_suffix("```"))
        .unwrap_or(&src)
        .trim();
    serde_json::from_str(text).map_err(|_| "试读回包无法解析".to_owned())
}

/// 未决回复仅用来触发一次澄清。不得从分数、正文或私有推理猜选票或回显网络回复。
pub(crate) fn read_ballot(raw: &str) -> Value {
    let Ok(mut value) = complete(raw) else {
        return Value::Null;
    };
    if ballot_envelope(&mut value).is_err() {
        return Value::Null;
    }
    if value.is_object() && value.get("choice").is_none() {
        if let Some(final_answer) = value.get("final_answer") {
            return if final_answer.is_object() {
                final_answer.clone()
            } else {
                final_answer
                    .as_str()
                    .and_then(|s| complete(s).ok())
                    .unwrap_or_default()
            };
        }
    }
    value
}

fn final_text(v: &Value) -> Result<Option<&str>, String> {
    let items = match v.as_array() {
        Some(a) => &a[..],
        None => std::slice::from_ref(v),
    };
    if !items.iter().any(|item| item.get("role").is_some()) {
        return Ok(None);
    }
    let mut answer = None;
    for item in items {
        if item["role"] != "assistant" || !matches!(item["content"], Value::String(_) | Value::Null)
        {
            return Err("无法识别的故事消息外壳".into());
        }
        if let Some(text) = item["content"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if answer.replace(text).is_some() {
                return Err("收到多份回复，不能代为选择".into());
            }
        }
    }
    answer
        .map(Some)
        .ok_or_else(|| "未收到可用的公开回复".into())
}

pub(super) fn prose(raw: String) -> AppResult<String> {
    if raw.trim().starts_with(['[', '{']) {
        if let Ok(v) = serde_json::from_str::<Value>(&raw) {
            if let Some(content) = final_text(&v).map_err(AppError::llm)? {
                return Ok(content.to_owned());
            }
            if v.is_array() || v.is_object() {
                return Err(AppError::llm(
                    "本轮需要独立正文，模型返回了不明确的结构化内容",
                ));
            }
        }
    }
    Ok(raw)
}

/// 只约束必须由程序执行的决定。附带解释绝不当选票。
pub(crate) fn decision(v: &mut Value) -> Result<(), String> {
    if let Some(s) = final_text(v)? {
        *v = complete(s)?;
    }
    if !v.is_object()
        || ["choice", "reason"]
            .iter()
            .any(|k| v[*k].as_str().is_none_or(|s| s.trim().is_empty()))
    {
        return Err("未收到明确的选择与依据".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accept_only_one_unambiguous_public_answer() {
        let msg =
            json!({"role":"assistant","content":"{\"choice\":\"revise\",\"reason\":\"因果\"}"});
        let empty = json!({"role":"assistant","content":"","reasoning_content":"ignored"});
        let mut a = json!([empty, msg]);
        decision(&mut a).unwrap();
        assert_eq!(a, json!({"choice":"revise","reason":"因果"}));
        assert!(decision(&mut json!([msg, msg])).is_err());
        assert!(decision(&mut json!([empty])).is_err());
        assert!(decision(&mut json!([{"choice":"A"},{"choice":"B"}])).is_err());
        assert!(prose(json!([empty, empty]).to_string()).is_err());
        assert_eq!(prose("[雨夜] 一个行人".into()).unwrap(), "[雨夜] 一个行人");
    }
}

/// 兼容仅有逐稿评价、尚缺最终决定的回包。多条独立助手消息仍拒绝择一。
pub(crate) fn ballot_envelope(v: &mut Value) -> Result<(), String> {
    if let Some(s) = final_text(v)? {
        *v = complete(s)?;
    }
    if let Some(row) = v
        .as_array()
        .filter(|a| a.len() == 1 && a[0].is_object())
        .map(|a| a[0].clone())
    {
        *v = row;
    }
    if v.is_object()
        || v.as_array()
            .is_some_and(|a| (2..=3).contains(&a.len()) && a.iter().all(Value::is_object))
    {
        Ok(())
    } else {
        Err("无法识别的试读结果".into())
    }
}

pub(crate) fn public_notes(v: &Value) -> Vec<Value> {
    let rows = v
        .as_array()
        .map_or(std::slice::from_ref(v), |a| a.as_slice());
    rows.iter()
        .take(3)
        .filter_map(|x| {
            let mut note = json!({});
            for field in [
                "id",
                "label",
                "候选",
                "choice",
                "exclude",
                "reason",
                "理由",
                "评价",
                "why",
                "问题",
                "致命问题",
                "过线",
                "ok",
                "兑现委托",
            ] {
                if let Some(val) = x.get(field).filter(|y| {
                    y.is_boolean() || y.as_str().is_some_and(|s| s.chars().count() <= 750)
                }) {
                    note[field] = val.clone();
                }
            }
            if let Some(ids) = x.get("exclude").and_then(Value::as_array) {
                let labels: Vec<_> = ids
                    .iter()
                    .filter_map(Value::as_str)
                    .filter(|s| matches!(s.trim().to_ascii_uppercase().as_str(), "A" | "B" | "C"))
                    .take(3)
                    .collect();
                note["exclude"] = json!(labels);
            }
            (note != json!({})).then_some(note)
        })
        .collect()
}

#[test]
fn partial_reviews_never_cast_votes_or_echo_private_fields() {
    let mut rows = json!([{"id":"A","ok":true,"reasoning_content":"private"},{"id":"B","ok":true,"meta":{"secret":"token"}}]);
    ballot_envelope(&mut rows).unwrap();
    assert!(decision(&mut rows).is_err());
    assert_eq!(
        public_notes(&rows),
        vec![json!({"id":"A","ok":true}), json!({"id":"B","ok":true})]
    );
    let mut single = json!([{"choice":"reject","reason":"未兑现"}]);
    ballot_envelope(&mut single).unwrap();
    decision(&mut single).unwrap();
    assert!(ballot_envelope(
        &mut json!([{"role":"assistant","content":"A"},{"role":"assistant","content":"B"}])
    )
    .is_err());
}

#[test]
fn matrix_is_not_a_vote_or_a_private_reason_for_the_next_call() {
    let rows =
        vec![json!({"dimension":"timing","score_A":8,"score_B":10,"reasoning":"private"}); 5];

    let raw = serde_json::to_string(&rows).unwrap();
    let mut blank = read_ballot(&raw);
    assert!(decision(&mut blank).is_err());
    assert!(public_notes(&blank).is_empty());
    for raw in [
        r#"{"choice":"A","reason":"x"}{"choice":"B","reason":"y"}"#,
        r#"[{"choice":"A","reason":"x"},{"choice":"B","reason":"y"}]"#,
    ] {
        assert!(decision(&mut read_ballot(raw)).is_err());
    }
    let v = json!({"choice":"A","reason":"a pause"});
    assert_eq!(read_ballot(&format!("```json\n{v}\n```")), v);
    assert_eq!(
        read_ballot(&json!({"thought":"private","final_answer":v}).to_string()),
        v
    );
}
