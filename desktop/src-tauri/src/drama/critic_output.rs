//! 终审增量响应契约。校验整个补丁集后才允许写回，缺失结果不能充当通过。
use crate::response::AppResult;
use serde_json::Value;

/// 阶段默认值，模型中心的显式配置仍由 LLM 客户端优先解析。
pub(super) const MAX_TOKENS: u32 = 16_384;

/// 输出只列改动，避免用完整模板诱导模型逐镜抄写未变账本。
pub(super) const FORMAT: &str = r#"输出单行紧凑 JSON，不缩进、不加代码围栏。顶层为 {"overall_score":9,"audit_summary":"简短结论","source_conflicts":[],"blocks":[]}。source_conflicts 每条含 block_index、excerpt_id、reason。
blocks 只列改动镜，每镜一次，必填 block_index（从1开始）、needs_rewrite=true、issues_fixed（短语数组）和真正改动的字段。未改字段全部省略。若无改动，明确返回 blocks:[]。
只在正文改变时返回完整 prompt。只在引用变化时返回完整 referenced_assets。元数据按需返回 opening_frame_mode、camera_cut_points、physical_events、gear_states、entry_state、exit_state、spatial_interactions、motion_designs、offscreen_entity_ids、shot_size、camera、lighting、transition。变更数组和状态对象必须完整，禁止用空模板清除事实，确认无切镜才写 camera_cut_points:[]。拆分任务改写 motion_designs 或 spatial_interactions 时，同步返回对应 source_motion_indices 或 source_spatial_indices，与新数组逐项对应。仅按原顺序保留本镜原来分配的序号，删项须在同源相邻任务已覆盖，不得让离场主体重演。只在原有子镜确需修改时给出 subshot_prompts（每条含 subshot_id 和 prompt）。"#;

fn has_change(rev: &Value) -> bool {
    [
        "shot_size",
        "camera",
        "lighting",
        "transition",
        "opening_frame_mode",
        "keyframe_prompt",
        "i2v_motion_prompt",
    ]
    .iter()
    .any(|k| rev[*k].as_str().is_some_and(|s| !s.trim().is_empty()))
        || rev["prompt"].as_str().is_some_and(|s| s.trim().len() >= 40)
        || ["entry_state", "exit_state"]
            .iter()
            .any(|k| super::storyboard_state::valid(&rev[*k]))
        || [
            "physical_events",
            "gear_states",
            "spatial_interactions",
            "motion_designs",
            "referenced_assets",
            "subshot_prompts",
            "shot_edits",
        ]
        .iter()
        .any(|k| rev[*k].as_array().is_some_and(|a| !a.is_empty()))
        || rev["camera_cut_points"].is_array()
        || rev["offscreen_entity_ids"].is_array()
}

/// 先检查索引、重复项和缺失的改写。结构不完整时沿用现有 audit_pending 保护。
pub(super) fn reviewed(result: &Value, count: usize) -> AppResult<&[Value]> {
    use crate::response::AppError;
    let rows = result["blocks"]
        .as_array()
        .ok_or_else(|| AppError::llm("终审未返回 blocks 数组"))?;
    let mut seen = std::collections::HashSet::new();
    for row in rows {
        let n = row["block_index"].as_u64().unwrap_or(0);
        if n == 0 || n > count as u64 || !seen.insert(n) {
            return Err(AppError::llm(format!("终审镜号 {n} 越界或重复")));
        }
        match row["needs_rewrite"].as_bool() {
            Some(false) => continue,
            Some(true) if has_change(row) => {}
            _ => return Err(AppError::llm(format!("终审第 {n} 镜缺少改写标记或有效字段"))),
        }
        if let Some(cuts) = row.get("camera_cut_points") {
            if !cuts.as_array().is_some_and(|a| a.iter().all(Value::is_number)) {
                return Err(AppError::llm(format!("终审第 {n} 镜切点无效")));
            }
        }
    }
    Ok(rows)
}

#[cfg(test)]
#[test]
fn reject_incomplete_review_before_mutation() {
    use serde_json::json;
    let patch = json!({"block_index":1,"needs_rewrite":true,"camera_cut_points":[]});
    assert!(reviewed(&json!({"blocks":[patch]}), 2).is_ok());
    assert!(reviewed(&json!({"blocks":[]}), 2).is_ok());
    for bad in [
        json!({"overall_score":8,"polished_count":0}),
        json!({"blocks":[patch,patch]}),
        json!({"blocks":[{"block_index":3,"needs_rewrite":true,"camera":"后退"}]}),
        json!({"blocks":[{"block_index":1,"needs_rewrite":true,"issues_fixed":["完成"]}]}),
    ] {
        assert!(reviewed(&bad, 2).is_err());
    }
}
