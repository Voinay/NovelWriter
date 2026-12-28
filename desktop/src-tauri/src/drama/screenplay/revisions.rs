//! 导演版终审分任务试写，保留未采用原因。任何待审项仍阻止整集放行。
use super::*;
use crate::drama::{
    storyboard_critic::apply_pass3_block_revision, video_prompt_adapter::VideoModelSpec,
    voice_requirements::VoiceRoster,
};
use std::collections::BTreeSet;

/// 只在导演版校验前处理完整整稿别名，保留有歧义或未知的字段给守卫拒绝。
pub(in crate::drama) fn normalize(res: &mut Value) {
    for row in res
        .get_mut("blocks")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        if row["needs_rewrite"] != true {
            continue;
        }
        let candidate = match (row.get("prompt"), row.get("prompt_prefix")) {
            (None, Some(old)) => old.as_str(),
            (Some(full), None) => full
                .as_str()
                .filter(|s| !s.contains("detailed_description:")),
            _ => None,
        };
        if let Some(text) = candidate.and_then(patch_format::recover) {
            row.as_object_mut().unwrap().remove("prompt_prefix");
            row["prompt"] = json!(text);
        }
    }
}

/// 完整修订与逐镜定位共用同一套锁定守卫。
pub(super) fn validate(orig: &Value, block: &mut Value, styled: &Value, cast: &Value, spec: VideoModelSpec, roster: &VoiceRoster) -> Result<(), String> {
    native::check(block)?;
    v2_guard::verify_prompt_machine_refs(orig, block, styled, cast)?;
    let size = block["prompt"].as_str().unwrap_or_default().chars().count();
    if size > spec.max_prompt_chars {
        return Err(format!(
            "终审稿 {size} 字符超过本地预算 {}，已保留原稿，请局部修订",
            spec.max_prompt_chars
        ));
    }
    let ver = block["director_version"].as_str().unwrap_or(VERSION);
    if ver == VERSION_V2 {
        // v2 终审修订不可删掉原锁定主体或塞入禁入对象
        let next_refs: std::collections::HashSet<&str> = block["referenced_assets"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        for tok in orig["referenced_assets"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            if !next_refs.contains(tok) {
                return Err(format!("v2 终审修订不得删除已锁定参考 {tok}"));
            }
        }
    }
    let single = json!({"director_version":ver,"video_15s_blocks":[block]});
    contract::check_budget(&single, spec, roster)?;
    if let Some(allowed) = block["entry_scene_ids"].as_array() {
        if let Some(id) = scenes::outside(block, allowed).next() {
            return Err(format!("场景 {id} 超出入场范围"));
        }
    }
    Ok(())
}

/// 有明确任务号的冲突只冻结该任务及接力后代。旧版字符串冲突仍冻结整批。
pub(in crate::drama) fn apply(
    ep: &mut Value,
    res: &Value,
    rows: &[Value],
    styled: &Value,
    cast: &Value,
    objects: &[String],
    spec: VideoModelSpec,
) -> AppResult<usize> {
    let mut held = BTreeSet::new();

    for reason in res["director_conflicts"].as_array().into_iter().flatten() {
        if let Some(i) = reason["block_index"].as_u64() {
            held.insert(i);
        }
    }
    let proposed = rows
        .iter()
        .filter(|r| r["needs_rewrite"] == true)
        .map(|r| r["block_index"].clone())
        .collect::<Vec<_>>();
    ep["screenplay_review"]["revisions"] =
        json!({"proposed":proposed,"applied":[],"deferred":proposed,"unchanged":[]});
    guard_revisions(ep, res, rows)?;
    let roster = VoiceRoster::new(styled, cast);
    let mut applied = vec![];
    let mut deferred = vec![];
    let mut unchanged = vec![];
    let mut issues = vec![];
    let mut rejected = vec![];
    let compare_ending = outcome::note(&ep["screenplay"]).is_some();
    let mut edit_note = None;
    let tasks = ep["video_15s_blocks"]
        .as_array_mut()
        .ok_or_else(|| AppError::llm("终审缺少任务"))?;
    // 按真实接力顺序处理，避免模型返回顺序让子任务先于父任务放行。
    let total = tasks.len();
    for (idx, b) in tasks.iter_mut().enumerate() {
        let id = idx as u64 + 1;
        if b["continuity_mode"] == "continue_tail"
            && b["relay_from_block_index"]
                .as_u64()
                .is_some_and(|n| held.contains(&n))
        {
            held.insert(id);
        }
        let Some(r) = rows
            .iter()
            .find(|r| r["block_index"] == id && r["needs_rewrite"] == true)
        else {
            continue;
        };
        if held.contains(&id) {
            deferred.push(id);
            continue;
        }
        let mut next = b.clone();
        let checked = edits::materialize(b, r).and_then(|row| {
            subject_binding::verify_revision_refs_pre_apply(b, &row, styled, cast)?;
            apply_pass3_block_revision(&mut next, &row, cast, objects, spec);
            validate(b, &mut next, styled, cast, spec, &roster)
        });
        if let Err(why) = checked {
            held.insert(id);
            deferred.push(id);
            rejected.push(r.clone());
            issues.push(format!("T{id:02} 改写未采用，{why}"));
        } else if b["prompt"] == next["prompt"]
            && b["referenced_assets"] == next["referenced_assets"]
        {
            unchanged.push(id);
        } else {
            if compare_ending && idx + 1 == total {
                edit_note = outcome::edit_excerpt(b, &next);
            }
            *b = next;
            applied.push(id);
        }
    }
    ep["screenplay_review"]["revisions"] = json!({"proposed":proposed,"applied":applied,"deferred":deferred,"unchanged":unchanged,"issues":issues,"rejected":rejected});
    if let Some(note) = edit_note {
        ep["screenplay_review"]["revisions"]["ending_note"] = json!(note);
    }
    Ok(applied.len())
}
