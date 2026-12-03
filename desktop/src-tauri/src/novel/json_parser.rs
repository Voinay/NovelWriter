//! 大模型 JSON 载荷稳健提取与中转外壳解包器。
//!
//! 自动剥离 `<think>...</think>` 思考链、Markdown 代码围栏、末尾多余逗号，
//! 以及部分兼容中转网关将 JSON Object 包装在单元素数组 `[{...}]` 内的返回格式。

use regex::Regex;
use serde_json::Value;

use crate::response::{AppError, AppResult};

/// 剥离推理模型输出的 `<think>...</think>` 思考块。
pub fn strip_thinking(raw: &str) -> String {
    let re = Regex::new(r"(?s)<think>.*?</think>").unwrap();
    re.replace_all(raw, "").trim().to_string()
}

fn unwrap_relay_payload(val: Value) -> AppResult<Value> {
    match val {
        Value::Array(arr) => {
            if !arr.is_empty() && arr.iter().all(Value::is_string) {
                let chunks: Vec<&str> = arr.iter().filter_map(Value::as_str).collect();
                let joined = chunks.concat();
                if let Ok(parsed) = extract_json_payload(&joined) {
                    return Ok(parsed);
                }
                if chunks.len() > 1 {
                    let stitched = chunks.join("\",\"");
                    if let Ok(parsed) = extract_json_payload(&stitched) {
                        return Ok(parsed);
                    }
                }
                return Err(AppError::llm("字符串分片数组无法还原为合法 JSON"));
            }
            if !arr.is_empty() && arr.iter().all(Value::is_object) {
                let has_thought = arr.iter().any(|item| {
                    item.as_object().is_some_and(|o| {
                        o.contains_key("thought")
                            || o.contains_key("thinking")
                            || o.contains_key("reasoning")
                            || o.contains_key("final_answer")
                    })
                });
                if has_thought {
                    for item in arr.iter().rev() {
                        if let Some(obj) = item.as_object() {
                            for key in ["final_answer", "answer", "output", "result", "response"] {
                                if let Some(inner) = obj.get(key) {
                                    if let Some(s) = inner.as_str() {
                                        if !s.trim().is_empty() {
                                            return extract_json_payload(s);
                                        }
                                    } else if !inner.is_null() {
                                        return unwrap_relay_payload(inner.clone());
                                    }
                                }
                            }
                        }
                    }
                    return Err(AppError::llm("模型仅返回了思考链，缺少 final_answer"));
                }
                if arr.len() == 1 {
                    return unwrap_relay_payload(arr.into_iter().next().unwrap());
                }
            }
            Ok(Value::Array(arr))
        }
        Value::Object(map) => {
            if map.contains_key("thought") || map.contains_key("thinking") {
                for key in ["final_answer", "answer"] {
                    if let Some(inner) = map.get(key) {
                        if let Some(s) = inner.as_str() {
                            if !s.trim().is_empty() {
                                return extract_json_payload(s);
                            }
                        } else if !inner.is_null() {
                            return unwrap_relay_payload(inner.clone());
                        }
                    }
                }
            }
            Ok(Value::Object(map))
        }
        other => Ok(other),
    }
}

/// 修复中文 JSON 字符串值内部偶发的未转义直双引号（非结构边界的 `"` 替换为中文弯引号）。
fn repair_unescaped_inner_quotes(src: &str) -> String {
    let chars: Vec<char> = src.chars().collect();
    let mut out = String::with_capacity(src.len() + 32);
    let mut in_str = false;
    let mut escaped = false;
    for i in 0..chars.len() {
        let c = chars[i];
        if escaped {
            out.push(c);
            escaped = false;
            continue;
        }
        if c == '\\' && in_str {
            out.push(c);
            escaped = true;
            continue;
        }
        if c == '"' {
            if !in_str {
                in_str = true;
                out.push('"');
            } else {
                let next_non_ws = chars[(i + 1)..].iter().copied().find(|ch| !ch.is_whitespace());
                if matches!(next_non_ws, Some(':' | ',' | '}' | ']') | None) {
                    in_str = false;
                    out.push('"');
                } else {
                    out.push('”');
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// 从大模型原始回复文本中稳健提取 JSON 对象并解包中转外壳。
pub fn extract_json_payload(raw_text: &str) -> AppResult<Value> {
    let cleaned = strip_thinking(raw_text);
    if cleaned.is_empty() {
        return Err(AppError::llm("模型返回为空"));
    }
    if cleaned.starts_with('{') || cleaned.starts_with('[') {
        if let Ok(parsed) = serde_json::from_str::<Value>(&cleaned) {
            return unwrap_relay_payload(parsed);
        }
    }
    let fence_re = Regex::new(r"(?is)```(?:json)?\s*([\s\S]*?)```").unwrap();
    let candidate = if let Some(caps) = fence_re.captures(&cleaned) {
        caps[1].trim().to_string()
    } else if let (Some(start), Some(end)) = (cleaned.find('{'), cleaned.rfind('}')) {
        if end > start {
            cleaned[start..=end].to_string()
        } else {
            cleaned
        }
    } else {
        cleaned
    };

    if let Ok(parsed) = serde_json::from_str::<Value>(&candidate) {
        return unwrap_relay_payload(parsed);
    }
    let trailing_comma_re = Regex::new(r",\s*([}\]])").unwrap();
    let repaired = trailing_comma_re.replace_all(&candidate, "$1");
    if let Ok(parsed) = serde_json::from_str::<Value>(&repaired) {
        return unwrap_relay_payload(parsed);
    }
    let quote_repaired = repair_unescaped_inner_quotes(&repaired);
    let parsed = serde_json::from_str::<Value>(&quote_repaired)
        .map_err(|e| AppError::llm(format!("JSON 解析失败: {e}")))?;
    unwrap_relay_payload(parsed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_unwrap_single_element_relay_array() {
        let raw = r#"[{"visual_style_anchor": "写实都市冷暖光", "scenes": []}]"#;
        let parsed = extract_json_payload(raw).unwrap();
        assert_eq!(parsed["visual_style_anchor"], "写实都市冷暖光");
    }

    #[test]
    fn test_unwrap_multi_chunk_string_array() {
        let raw = r#"["{\"series_title\":\"万器", "诡驿\",\"chapters_plan\":[{\"chapter_num\":1}]}"]"#;
        let parsed = extract_json_payload(raw).unwrap();
        assert_eq!(parsed["series_title"], "万器诡驿");
    }
}
