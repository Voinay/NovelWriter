//! 只为具备逐项契约的产物恢复外层。账本、终审裁定等整篇对象不得从列表补造。
use serde_json::{json, Value};
use std::collections::HashMap;

/// 完整对象保留所有扩展字段。仅在整张裸表都可识别时包装，绝不挑选部分行。
pub(super) fn envelope(
    doc: &mut Value,
    key: &str,
    row: fn(&Value) -> bool,
    error: &str,
) -> Result<(), String> {
    if let Some(rows) = doc.get(key) {
        return rows
            .as_array()
            .filter(|a| !a.is_empty())
            .map(|_| ())
            .ok_or_else(|| error.into());
    }
    let rows = match &mut *doc {
        Value::Array(a) if !a.is_empty() && a.iter().all(row) => std::mem::take(a),
        one if row(one) => vec![one.take()],
        _ => return Err(error.into()),
    };
    *doc = json!({(key):rows});
    Ok(())
}

fn prompt_row(row: &Value) -> bool {
    row["block_index"].as_u64().is_some_and(|n| n > 0)
        && row["prompt"].as_str().is_some_and(|s| !s.trim().is_empty())
        && ["blocks", "tasks", "beats", "needs_rewrite", "shot_edits"]
            .iter()
            .all(|k| row.get(k).is_none())
}

/// 仅用于提示词生成和方言适配。终审允许稀疏改写，不复用此契约。
pub(super) fn prompts(doc: &mut Value) -> Result<(), String> {
    envelope(
        doc,
        "blocks",
        prompt_row,
        "提示词缺完整 blocks，每项需正整数 block_index 和非空 prompt",
    )?;
    if !doc["blocks"].as_array().unwrap().iter().all(prompt_row) {
        return Err("提示词条目缺有效镜号或正文，不能混用终审改写".into());
    }
    Ok(())
}

/// 写入前整批验收并按输入镜号重排。索引可以从任意正整数开始，不要求按序返回。
pub(super) fn ordered<'a>(
    result: &'a Value,
    expected: &[Value],
    h3: bool,
    min_bytes: usize,
) -> Result<Vec<(&'a Value, &'a str)>, String> {
    let rows = result["blocks"].as_array().ok_or("缺少提示词批次")?;
    let mut by_id = HashMap::new();
    for row in rows {
        let id = row["block_index"]
            .as_u64()
            .filter(|n| *n > 0)
            .ok_or("无效镜号")?;
        let text = row["prompt"].as_str().ok_or("缺少提示词")?;
        if text.trim().len() < min_bytes || (h3 && !super::h3_sections::has_body(text)) {
            return Err(format!("第 {id} 镜缺有效画面正文"));
        }
        if by_id.insert(id, (row, text)).is_some() {
            return Err(format!("提示词镜号 {id} 重复"));
        }
    }
    let mut out = Vec::with_capacity(expected.len());
    for want in expected {
        let id = want["block_index"].as_u64().ok_or("输入缺少镜号")?;
        out.push(
            by_id
                .remove(&id)
                .ok_or_else(|| format!("缺第 {id} 镜或输入镜号重复"))?,
        );
    }
    if !by_id.is_empty() || out.is_empty() {
        return Err("提示词批次为空或含批外镜号".into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_membership_before_any_write() {
        let a = json!({"block_index":5,"prompt":"First shot","extra":"keep"});
        let b = json!({"block_index":6,"prompt":"Second shot"});
        let ids = [a.clone(), b.clone()];
        for mut v in [json!([b, a]), json!({"blocks":[a,b],"extra":1})] {
            prompts(&mut v).unwrap();
            let matches = ordered(&v, &ids, false, 1).unwrap();
            assert_eq!(matches[0].0, &a);
            assert_eq!(matches[1].1, "Second shot");
            assert!(ordered(&v, &ids, true, 1).is_err());
        }
        for mut v in [json!([a]), a.clone()] {
            prompts(&mut v).unwrap();
            assert!(ordered(&v, &ids[..1], false, 1).is_ok());
            assert!(ordered(&v, &ids, false, 1).is_err());
        }
        for mut v in [
            json!([a, a]),
            json!([a,b,{"block_index":7,"prompt":"wrong batch"}]),
            json!([a,{"block_index":7,"prompt":"wrong batch"}]),
        ] {
            prompts(&mut v).unwrap();
            assert!(ordered(&v, &ids, false, 1).is_err());
        }
        for mut v in [
            json!([]),
            json!([a,{"action":"other"}]),
            json!({"blocks":[a,{"block_index":6,"prompt":" "}]}),
            json!({"block_index":0,"prompt":"bad"}),
            json!({"blocks":null,"block_index":1,"prompt":"bad"}),
            json!({"block_index":1,"prompt":"bad","needs_rewrite":true}),
        ] {
            assert!(prompts(&mut v).is_err());
        }
    }
}
