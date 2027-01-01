//! 各阶段在同一候选链内校验输出，不改变通用 JSON 与导演预算的既有边界。
use serde_json::Value;

/// 仅指定业务契约的调用替换默认顶层检查。
pub(crate) enum JsonPolicy {
    Standard,
    /// 该阶段只接收评议。格式失败时保留真实端点，在业务层按原候选补问一次。
    Review(fn(&str) -> Value),
    Director(fn(&mut Value) -> Result<(), String>, bool),
    Checked(fn(&mut Value) -> Result<(), String>),
}

impl JsonPolicy {
    /// 分开处理作品评议和生产对象。后者沿用原有完整性检查与网关兼容处理。
    pub(super) fn payload(&self, raw: &str) -> crate::response::AppResult<Value> {
        match self {
            Self::Review(unpack) => Ok(unpack(raw)),
            _ => super::extract_json_payload(raw),
        }
    }

    /// 场记等业务校验可精确区分角色表、缺字段和完整账本。
    pub(super) fn validate(&self, value: &mut Value, raw: &str) -> Result<(), String> {
        if matches!(self, Self::Review(_)) {
            // 由评议调用方校验选择、代号与依据，不把未决意见视作创作结果。
            return Ok(());
        }
        if let Self::Checked(check) | Self::Director(check, _) = self {
            return check(value);
        }
        if value
            .as_object()
            .is_some_and(|m| m.len() >= 2 || m.values().any(Value::is_array))
        {
            Ok(())
        } else {
            Err(format!(
                "返回了非完整顶层 Object 残片（共 {} 字）",
                raw.chars().count()
            ))
        }
    }
}

impl JsonPolicy {
    /// 正常结束却只收到键名，不能按字符串分片重组，也不应悄悄再购买一次导演请求。
    pub(super) fn labels_only(&self, raw: &str) -> bool {
        if !matches!(self, Self::Director(..)) {
            return false;
        }
        let Ok(v) = serde_json::from_str::<Value>(raw.trim()) else {
            return false;
        };
        let label = |v: &Value| {
            matches!(
                v.as_str(),
                Some(
                    "lighting_color_bible"
                        | "tasks"
                        | "camera_shots"
                        | "bgm_cue_sheet"
                        | "asset_gaps"
                        | "spatial_blocking_map"
                )
            )
        };
        label(&v)
            || v.as_array().is_some_and(|a| a.iter().all(label))
            || v.as_object().is_some_and(|o| o.is_empty())
    }
}

#[test]
fn director_labels_are_not_partial_tasks() {
    let policy = JsonPolicy::Director(|_| Ok(()), false);
    for p in [
        r#"["lighting_color_bible"]"#,
        r#"["tasks","bgm_cue_sheet"]"#,
        "[]",
        "{}",
    ] {
        assert!(policy.labels_only(p));
        assert!(!JsonPolicy::Standard.labels_only(p));
    }
    assert!(!policy.labels_only(r#"[{"camera_shots":[]}]"#));
    assert!(!policy.labels_only(r#"["{","}"]"#));
}
