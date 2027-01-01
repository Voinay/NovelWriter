//! 短片陌生观众匿名乱序选稿、循环换序聚合与严苛裁决解析器。
//!
//! 关键不变量：
//! 1. `Tie` / `Reject` / `Split` 结构上恒使 `top_pick_id = None`，绝不兜底第一案；
//! 2. 复用 `story_room::read_ballot` / `ballot_envelope` 严格脱壳，绝不从评分矩阵或私密推理猜选票；
//! 3. `topPick` 与 `excluded` 冲突、出现未知盲标或缺关键依据时拒绝采纳，至多同路由补问一次。

use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

use super::{
    CandidateReadNote, RecommendationRecord, RecommendationRound, ShortFilmCallTelemetry,
    ShortFilmCandidate, ShortFilmRecommendMode, ShortFilmVerdictKind,
};
use crate::novel::storage::utc_now_iso;
use crate::novel::story_room::{ballot_envelope, read_ballot};
use crate::response::{AppError, AppResult};

const LABELS: [&str; 3] = ["甲", "乙", "丙"];

/// 生成匿名盲标轮次：单次模式随机乱序 1 轮；深度换序 2 案正反 2 轮、3 案循环 3 轮。
pub fn plan_blind_rounds(
    candidate_ids: &[String],
    mode: ShortFilmRecommendMode,
    seed_order: Option<&[usize]>,
) -> AppResult<Vec<BTreeMap<String, String>>> {
    let n = candidate_ids.len();
    if !(2..=3).contains(&n) {
        return Err(AppError::invalid(format!("匿名推荐需 2–3 份候选，当前批次有 {n} 份")));
    }
    if candidate_ids.iter().collect::<BTreeSet<_>>().len() != n || seed_order.is_some_and(|v|
        v.len() != n || v.iter().any(|i| *i >= n) || v.iter().collect::<BTreeSet<_>>().len() != n) {
        return Err(AppError::invalid("候选标识或盲选顺序不唯一"));
    }
    let base: Vec<usize> = match seed_order {
        Some(ord) if ord.len() == n => ord.to_vec(),
        _ => {
            let mut v: Vec<usize> = (0..n).collect();
            v.sort_by_cached_key(|_| uuid::Uuid::new_v4());
            v
        }
    };
    let round_count = match mode {
        ShortFilmRecommendMode::StandardSingle => 1,
        ShortFilmRecommendMode::DeepRotated => n,
    };
    let mut rounds = Vec::with_capacity(round_count);
    for shift in 0..round_count {
        let mut map = BTreeMap::new();
        for pos in 0..n {
            let idx = base[(pos + shift) % n];
            map.insert(LABELS[pos].to_string(), candidate_ids[idx].clone());
        }
        rounds.push(map);
    }
    Ok(rounds)
}

/// 组装发给匿名盲选模型的纯候选脱敏包（仅暴露盲标、创意句与梗概，隐藏模型/顺序/旧票）。
pub fn build_blind_ballot_packet(
    commission_payload: &str,
    candidates: &[ShortFilmCandidate],
    blind_map: &BTreeMap<String, String>,
) -> String {
    let mut anon = serde_json::Map::new();
    for (lbl, cid) in blind_map {
        if let Some(c) = candidates.iter().find(|x| x.candidate_id == *cid) {
            let text = match &c.idea_line {
                Some(idea) if !idea.trim().is_empty() => format!("创意｜{}\n梗概｜{}", idea.trim(), c.synopsis.trim()),
                _ => c.synopsis.trim().to_string(),
            };
            anon.insert(lbl.clone(), json!(text));
        }
    }
    serde_json::to_string_pretty(&json!({
        "委托与资料": commission_payload,
        "匿名候选": Value::Object(anon),
    }))
    .unwrap_or_default()
}

fn map_label(raw: &str, blind_map: &BTreeMap<String, String>) -> Result<String, String> {
    let k = raw.trim();
    blind_map
        .get(k)
        .cloned()
        .ok_or_else(|| format!("选票引用了不存在的盲标「{k}」"))
}

/// 严苛解析单轮 JSON 盲选票并回映至真实 `candidate_id`（拒绝冲突、缺理由与坏回包）。
pub fn parse_blind_round_json(
    raw: &str,
    round_index: u32,
    blind_map: &BTreeMap<String, String>,
    telemetry: Option<ShortFilmCallTelemetry>,
) -> Result<RecommendationRound, String> {
    let mut val = read_ballot(raw);
    if val.is_null() {
        return Err("盲选回包不是可解析的单一 JSON 对象".into());
    }
    ballot_envelope(&mut val)?;
    if !val.is_object() {
        return Err("盲选回包必须是单一 JSON 对象，拒绝从列表或评分矩阵猜票".into());
    }
    let verdict = val["verdict"]
        .as_str()
        .or_else(|| val["choice"].as_str())
        .map(|s| s.trim().to_ascii_lowercase())
        .ok_or_else(|| "缺少 verdict 字段".to_string())?;
    let key_reason = val["keyReason"]
        .as_str()
        .or_else(|| val["reason"].as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "缺少非空 keyReason 依据".to_string())?
        .to_string();

    let (norm_verdict, top_pick_id) = match verdict.as_str() {
        "pick" => {
            let lbl = val["topPick"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "verdict=pick 时必须提供明确的 topPick 盲标".to_string())?;
            ("pick".to_string(), Some(map_label(lbl, blind_map)?))
        }
        "tie" => ("tie".to_string(), None),
        "reject" => ("reject".to_string(), None),
        other => {
            // 兼容直接把盲标写在 verdict/choice 的情况（不含 tie/reject）
            if let Ok(cid) = map_label(other, blind_map) {
                ("pick".to_string(), Some(cid))
            } else {
                return Err(format!("无法识别的盲选裁决：{other}"));
            }
        }
    };

    if norm_verdict != "pick" && !val["topPick"].is_null() {
        return Err("并列或全部不推荐时不能同时给出首选".into());
    }
    for key in ["excluded", "exclude", "acceptable", "notes"] {
        if !val[key].is_null() && !val[key].is_array() {
            return Err(format!("{key} 应为数组"));
        }
    }
    let mut excluded_ids = Vec::new();
    if let Some(arr) = val.get("excluded").or_else(|| val.get("exclude")).and_then(Value::as_array) {
        for item in arr {
            let s = item.as_str().ok_or_else(|| "excluded 元素须为字符串盲标".to_string())?;
            let cid = map_label(s, blind_map)?;
            if !excluded_ids.contains(&cid) {
                excluded_ids.push(cid);
            }
        }
    }

    let mut acceptable_ids = Vec::new();
    if let Some(arr) = val.get("acceptable").and_then(Value::as_array) {
        for item in arr {
            let s = item.as_str().ok_or_else(|| "acceptable 元素须为字符串盲标".to_string())?;
            let cid = map_label(s, blind_map)?;
            if !acceptable_ids.contains(&cid) {
                acceptable_ids.push(cid);
            }
        }
    }

    if let Some(ref pick) = top_pick_id {
        if excluded_ids.contains(pick) {
            return Err("选票自相矛盾：topPick 同时出现在 excluded 淘汰名单中".into());
        }
        if !acceptable_ids.contains(pick) && val["acceptable"].is_array() {
            return Err("明确给出的入围名单未包含首选".into());
        }
        if !acceptable_ids.contains(pick) {
            acceptable_ids.insert(0, pick.clone());
        }
    }
    if norm_verdict == "tie" && acceptable_ids.len() < 2 {
        return Err("缺少并列保留的候选".into());
    }
    if norm_verdict == "reject" && !acceptable_ids.is_empty() {
        return Err("全不推荐时不能同时给出入围名单".into());
    }
    if acceptable_ids.iter().any(|id| excluded_ids.contains(id)) {
        return Err("选票自相矛盾：同一候选同时出现在 acceptable 与 excluded".into());
    }

    let mut candidate_notes = BTreeMap::new();
    if let Some(arr) = val.get("notes").and_then(Value::as_array) {
        for item in arr {
            let lbl = item.get("label").and_then(Value::as_str).ok_or("缺少评语盲标")?;
            let cid = map_label(lbl, blind_map)?;
            if candidate_notes.contains_key(&cid) {
                return Err("评语盲标重复".into());
            }
            let risks = item
                .get("riskNotes")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect())
                .unwrap_or_default();
            candidate_notes.insert(
                cid.clone(),
                CandidateReadNote {
                    candidate_id: cid,
                    highlight: item.get("highlight").and_then(Value::as_str).unwrap_or("").trim().to_string(),
                    gap_or_condition: item.get("gapOrCondition").and_then(Value::as_str).unwrap_or("").trim().to_string(),
                    risk_notes: risks,
                },
            );
        }
    }

    Ok(RecommendationRound {
        round_index,
        blind_map: blind_map.clone(),
        verdict: norm_verdict,
        top_pick_id,
        acceptable_ids,
        excluded_ids,
        key_reason,
        candidate_notes,
        telemetry,
    })
}

/// 聚合单轮或换序多轮结果：冲突一律输出 `Split` 且 `top_pick_id = None`，绝不按位置兜底。
pub fn aggregate_recommendation(
    batch_id: &str,
    commission_rev: u32,
    mode: ShortFilmRecommendMode,
    rounds: Vec<RecommendationRound>,
) -> AppResult<RecommendationRecord> {
    if rounds.is_empty() {
        return Err(AppError::invalid("缺少有效盲选轮次结果"));
    }
    let mut picks: BTreeSet<String> = BTreeSet::new();
    let mut all_acceptable: Vec<String> = Vec::new();
    let mut all_excluded: Vec<String> = Vec::new();
    let mut merged_notes: BTreeMap<String, CandidateReadNote> = BTreeMap::new();
    let mut has_tie = false;
    let mut has_reject = false;

    for r in &rounds {
        match r.verdict.as_str() {
            "pick" => {
                if let Some(ref p) = r.top_pick_id {
                    picks.insert(p.clone());
                }
            }
            "tie" => has_tie = true,
            "reject" => has_reject = true,
            _ => {}
        }
        for id in &r.acceptable_ids {
            if !all_acceptable.contains(id) {
                all_acceptable.push(id.clone());
            }
        }
        for id in &r.excluded_ids {
            if !all_excluded.contains(id) {
                all_excluded.push(id.clone());
            }
        }
        for (cid, note) in &r.candidate_notes {
            merged_notes.entry(cid.clone()).or_insert_with(|| note.clone());
        }
    }
    // 若某候选在某一轮入围、另一轮被排，保留到入围并从全淘汰里剔除，确保展示完整分歧
    all_excluded.retain(|id| !all_acceptable.contains(id));

    let (verdict, top_pick_id, summary_reason) = if rounds.len() == 1 {
        let r = &rounds[0];
        let v = match r.verdict.as_str() {
            "pick" => ShortFilmVerdictKind::Pick,
            "tie" => ShortFilmVerdictKind::Tie,
            _ => ShortFilmVerdictKind::Reject,
        };
        (v, if v == ShortFilmVerdictKind::Pick { r.top_pick_id.clone() } else { None }, r.key_reason.clone())
    } else if picks.len() == 1 && !has_tie && !has_reject {
        let winner = picks.into_iter().next().unwrap();
        let reason = format!("换序 {} 轮结论一致。{}", rounds.len(), rounds[0].key_reason);
        (ShortFilmVerdictKind::Pick, Some(winner), reason)
    } else if picks.is_empty() && has_reject && !has_tie {
        (ShortFilmVerdictKind::Reject, None, format!("换序 {} 轮均未推荐任何候选。{}", rounds.len(), rounds[0].key_reason))
    } else if picks.is_empty() && has_tie && !has_reject {
        (ShortFilmVerdictKind::Tie, None, format!("换序 {} 轮均判并列，未强制裁决。{}", rounds.len(), rounds[0].key_reason))
    } else {
        let summary = format!(
            "换序 {} 轮存在排序或观点分歧（未强行裁决，请并列查看各案后手选）。首轮意见：{}",
            rounds.len(),
            rounds[0].key_reason
        );
        (ShortFilmVerdictKind::Split, None, summary)
    };

    Ok(RecommendationRecord {
        recommendation_id: format!("sfrec-{}", &uuid::Uuid::new_v4().to_string()[..8]),
        batch_id: batch_id.to_string(),
        commission_rev,
        mode,
        created_at: utc_now_iso(),
        stale_after_edit: false,
        verdict,
        top_pick_id,
        acceptable_ids: all_acceptable,
        excluded_ids: all_excluded,
        summary_reason,
        candidate_notes: merged_notes,
        rounds,
    })
}
