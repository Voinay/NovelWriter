//! 单镜结构化授权校验与边界守卫：基于唯一 `ShotDirectivePlan` 校验多黑场授权、时长预算、必需项缺失、禁止手法与指令冲突。

use regex::Regex;
use serde_json::Value;

use super::shot_directives::{
    format_sec, interpret_shot, parse_cut_token, pos_cn, tech_label, BlackHoldEvent,
    BlackHoldPosition, BlackHoldStrength, CutTechnique, DirectiveOrigin,
};

pub(super) fn parse_black_hold_item(map: &serde_json::Map<String, Value>) -> Result<BlackHoldEvent, String> {
    let pos = match map.get("position").and_then(Value::as_str).map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        Some("opening") => BlackHoldPosition::Opening,
        Some("ending") => BlackHoldPosition::Ending,
        _ => return Err("black_hold.position 须为 opening 或 ending".into()),
    };
    let ms = map.get("duration_ms").and_then(Value::as_u64).unwrap_or(0);
    if ms == 0 {
        return Err("black_hold.duration_ms 须为正整数毫秒".into());
    }
    let strength = match (
        map.get("mode").and_then(Value::as_str).map(|s| s.trim().to_ascii_lowercase()).as_deref(),
        map.get("optional").and_then(Value::as_bool),
    ) {
        (Some("optional" | "allowed"), _) | (None, Some(true)) => BlackHoldStrength::Allowed,
        (Some("required") | None, Some(false) | None) => BlackHoldStrength::Required,
        _ => return Err("black_hold.mode 须为 required 或 optional".into()),
    };
    Ok(BlackHoldEvent { position: pos, duration_ms: Some(ms), strength, origin: DirectiveOrigin::Structured })
}

/// 投影阶段校验可选 `entry_cut` 与 `black_hold`；旧版未声明 `cut_type` 宽容兼容（如 `hard_cut` 不中断导演投影）。
pub(super) fn validate_shot_directives(shot: &Value, shot_idx: usize, shot_dur_ms: u64) -> Result<(), String> {
    let num = shot_idx + 1;
    if let Some(v) = shot.get("entry_cut").filter(|v| !v.is_null()) {
        let s = v.as_str().ok_or_else(|| format!("摄影镜头 {num} entry_cut 须为字符串"))?;
        if parse_cut_token(s).is_none() {
            return Err(format!("摄影镜头 {num} 非法入镜切法 entry_cut「{}」", s.trim()));
        }
    }
    if let Some(v) = shot.get("cut_type").filter(|v| !v.is_null()) {
        if !v.is_string() {
            return Err(format!("摄影镜头 {num} cut_type 须为字符串"));
        }
    }
    if let Some(bh) = shot.get("black_hold").filter(|v| !v.is_null()) {
        let mut items = Vec::new();
        match bh {
            Value::Bool(false) => {}
            Value::String(s) if matches!(s.trim().to_ascii_lowercase().as_str(), "forbid" | "none") => {}
            Value::Object(map) => items.push(parse_black_hold_item(map).map_err(|e| format!("摄影镜头 {num} {e}"))?),
            Value::Array(arr) if !arr.is_empty() => {
                for el in arr {
                    let map = el.as_object().ok_or_else(|| format!("摄影镜头 {num} black_hold 数组项须为对象"))?;
                    items.push(parse_black_hold_item(map).map_err(|e| format!("摄影镜头 {num} {e}"))?);
                }
            }
            _ => return Err(format!("摄影镜头 {num} black_hold 格式非法")),
        }
        let mut total = 0u64;
        for (idx, it) in items.iter().enumerate() {
            if items[..idx].iter().any(|prev| prev.position == it.position) {
                return Err(format!("摄影镜头 {num} black_hold 重复声明同一位置"));
            }
            // 仅必需项预占时间；实际采用的可选黑场在最终正文一起结算。
            if it.strength == BlackHoldStrength::Required {
                total = total.saturating_add(it.duration_ms.unwrap_or(0));
            }
        }
        if total > 0 && total >= shot_dur_ms {
            return Err(format!("摄影镜头 {num} black_hold 总时长超出本镜可容纳范围（须保留有效画面）"));
        }
    }
    Ok(())
}

/// 统一校验单镜内指令冲突、多黑场逐事件授权与总时长预算、必需黑场留存及独立禁止剪辑手法约束。
pub(super) fn check_shot_boundaries(shot: &Value, i: usize, cursor: &str) -> Result<(), String> {
    let num = i + 1;
    let plan = interpret_shot(shot);
    if !plan.conflicts.is_empty() {
        return Err(format!("摄影镜头 {num} 导演指令存在冲突，需终审核对（{}）", plan.conflicts.join("；")));
    }

    let clean = Regex::new(r"(?is)<d>.*?</d>").unwrap().replace_all(cursor, "");
    let found = super::shot_directives::black_hold::detect(clean.as_ref());
    if !found.is_empty() && plan.forbid_black_hold {
        return Err(format!("摄影镜头 {num} 违反导演禁止黑场约束（命中「{}」）", found[0].0));
    }

    let mut remaining: Vec<Option<BlackHoldEvent>> = plan.black_holds.iter().copied().map(Some).collect();
    let mut total_black_ms = 0u64;
    for (hit, found_pos, found_ms) in &found {
        if plan.black_holds.is_empty() {
            return Err(format!("摄影镜头 {num} 含未经导演授权的黑场时长（命中「{hit}」）"));
        }
        let matched_idx = remaining.iter().position(|slot| {
            let Some(auth) = slot else { return false };
            if auth.position == BlackHoldPosition::Unknown || auth.position != *found_pos {
                return false;
            }
            match (auth.duration_ms, *found_ms) {
                (Some(a_ms), Some(f_ms)) => a_ms.abs_diff(f_ms) <= 50,
                _ => false,
            }
        });
        if let Some(idx) = matched_idx {
            remaining[idx] = None;
            total_black_ms = total_black_ms.saturating_add(found_ms.unwrap_or(0));
            continue;
        }
        let unconsumed: Vec<BlackHoldEvent> = remaining.iter().flatten().copied().collect();
        if unconsumed.is_empty() {
            return Err(format!("摄影镜头 {num} 出现超出导演授权次数的额外黑场（命中「{hit}」）"));
        }
        if unconsumed.iter().any(|a| a.position == BlackHoldPosition::Unknown) {
            return Err(format!("摄影镜头 {num} 导演未明确黑场位置（开头/结尾），需终审核对（命中「{hit}」）"));
        }
        if let Some(same_pos) = unconsumed.iter().find(|a| a.position == *found_pos) {
            match (same_pos.duration_ms, *found_ms) {
                (Some(a_ms), Some(f_ms)) => {
                    return Err(format!(
                        "摄影镜头 {num} 黑场时长与导演授权不一致（导演授权 {}，正文写 {}，命中「{hit}」）",
                        format_sec(a_ms), format_sec(f_ms)
                    ));
                }
                _ => {
                    return Err(format!("摄影镜头 {num} 导演或正文未明确黑场时长，需终审核对（命中「{hit}」）"));
                }
            }
        }
        return Err(format!("摄影镜头 {num} 黑场位置与导演授权不一致（命中「{hit}」）"));
    }

    let shot_ms = shot["duration_ms"].as_u64().unwrap_or(0);
    if shot_ms > 0 && total_black_ms >= shot_ms {
        return Err(format!(
            "摄影镜头 {num} 黑场总时长（{}）超出本镜有效表演预算（总镜长 {}）",
            format_sec(total_black_ms), format_sec(shot_ms)
        ));
    }

    for missing in remaining.into_iter().flatten() {
        if missing.strength == BlackHoldStrength::Required {
            let dur = missing.duration_ms.map(format_sec).unwrap_or_else(|| "未定".into());
            return Err(format!(
                "摄影镜头 {num} 缺失导演要求的黑场（要求 {} {}），需终审核对",
                pos_cn(missing.position), dur
            ));
        }
    }

    for &tech in &plan.forbidden_cuts {
        let (_, cn, _) = tech_label(tech);
        let forbid_re = match tech {
            CutTechnique::Match => Regex::new(r"(?i)(?:\b(?:match\s+cut|(?:graphic|shape|visual(?:ly)?)[- ]matched)\b|匹配剪辑|匹配切)").unwrap(),
            CutTechnique::Jump => Regex::new(r"(?i)(?:\b(?:jump\s+cut|abrupt\s+temporal\s+jump)\b|跳切)").unwrap(),
            CutTechnique::Smash => Regex::new(r"(?i)(?:\b(?:smash\s+cut|high-contrast\s+impact\s+frame)\b|冲击切)").unwrap(),
        };
        if let Some(m) = forbid_re.find(clean.as_ref()) {
            return Err(format!("摄影镜头 {num} 违反导演禁止{cn}约束（命中「{}」）", m.as_str()));
        }
    }
    Ok(())
}
