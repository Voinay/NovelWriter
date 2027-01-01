//! 导演分镜核心资产与逐镜视觉引用的统一只读解析模块。
//!
//! 关键不变量：
//! 1. 0ms 分镜体检（`prod_ref_lint` / `prod_lint`）、交付预检与导出规划（`files/film_reference_plan`）共用同一套解析函数，绝不分裂口径；
//! 2. 支持合法的同键多态组（同 `kind` 同 `name`、各态 `stateLabel` 非空唯一、无外部绑定/explicit_binding、无 `assetRefs` 裸键直绑），并严格保留原始 `core_index`；
//! 3. 仅当核心卡唯一、未绑定既有外部资产、核心卡自身未锁形态且同 `(kind, name)` 家族无多态变体时，才允许把逐镜 `stateLabel` 保留为画面动态状态而不强建新图；
//! 4. 已绑定外部资产、核心卡已锁明确形态却与镜头状态冲突、或多态家族歧义/缺失指定外观时，严禁静默回退到母卡，一次遍历收集全量错误与双态提示。

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

pub(crate) use super::prod_ref_groups::{classify_core_key_groups, CoreKeyGroupKind};
pub(crate) use super::prod_ref_lint::lint_storyboard_visual_refs;
use super::prod_refs::{FilmCoreAsset, FilmShotVisualRef};
use super::prod_types_board::FilmStoryboardShot;

/// 同家族可用状态卡摘要（供报错、预检清单与前端展示可选状态，绝不靠猜）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CoreAssetCandidate {
    pub asset_key: String,
    pub kind: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub existing_asset_ref: Option<String>,
}

/// 无法安全自动解析的明确错误类型（以下任一情形严禁静默回退到母卡）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum VisualRefErrorKind {
    EmptyAssetKey,
    DuplicateCoreAssetKey,
    BoundAssetStateMismatch,
    LockedStateMismatch,
    MultiStateAmbiguity,
    NotDeclaredInCoreAssets,
}

/// 单条无法解析的视觉引用诊断（含镜号、原键、请求状态、已命中卡信息与全部可用候选）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct VisualRefError {
    pub kind: VisualRefErrorKind,
    pub shot_id: String,
    pub shot_number: u32,
    pub raw_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requested_state: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matched_asset_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matched_state: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub available_candidates: Vec<CoreAssetCandidate>,
    pub message: String,
}

/// 单条 `visualRef` 的统一解析结果（保留原始 `core_index` 供交付侧取对应卡标签）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ResolvedVisualRef<'a> {
    DirectDramaToken { token: String, requested_state: Option<String>, required: bool },
    ExactCore { asset: &'a FilmCoreAsset, core_index: usize, required: bool },
    BaseCardWithDynamicState { asset: &'a FilmCoreAsset, core_index: usize, dynamic_state: String, required: bool },
    Unresolved(VisualRefError),
}

/// 同镜内同一 `(kind, name)` 家族绑定了多张不同状态卡（非阻塞风险提示）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DualStateInShot {
    pub shot_id: String,
    pub shot_number: u32,
    pub kind: String,
    pub name: String,
    pub asset_keys: Vec<String>,
    pub state_labels: Vec<String>,
    pub message: String,
}

/// 单镜全量视觉引用解析结果。
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub(crate) struct ShotRefResolution<'a> {
    pub shot_id: String,
    pub shot_number: u32,
    pub items: Vec<ResolvedVisualRef<'a>>,
    pub dual_states: Vec<DualStateInShot>,
}

/// 全片一次性引用解析审计结果（保留全量分组判定、所有错误与双态提示，不短路）。
#[derive(Debug, Clone)]
pub(crate) struct StoryboardRefAudit<'a> {
    pub key_groups: BTreeMap<String, CoreKeyGroupKind>,
    pub duplicate_core_keys: Vec<String>,
    pub shots: Vec<ShotRefResolution<'a>>,
    pub errors: Vec<VisualRefError>,
    pub dual_states: Vec<DualStateInShot>,
}

pub(crate) fn opt_trim(raw: Option<&str>) -> Option<&str> {
    raw.map(str::trim).filter(|s| !s.is_empty())
}

fn to_candidate(a: &FilmCoreAsset) -> CoreAssetCandidate {
    CoreAssetCandidate {
        asset_key: a.asset_key.trim().to_string(),
        kind: a.kind.trim().to_string(),
        name: a.name.trim().to_string(),
        state_label: opt_trim(a.state_label.as_deref()).map(String::from),
        existing_asset_ref: opt_trim(a.existing_asset_ref.as_deref()).map(String::from),
    }
}

fn format_candidates(cands: &[CoreAssetCandidate]) -> String {
    cands
        .iter()
        .map(|c| c.state_label.as_ref().map_or_else(|| format!("{}（{}）", c.asset_key, c.name), |st| format!("{}（{}·{}）", c.asset_key, c.name, st)))
        .collect::<Vec<_>>()
        .join("、")
}

fn family_of<'a>(core_assets: &'a [FilmCoreAsset], target: &FilmCoreAsset) -> Vec<(usize, &'a FilmCoreAsset)> {
    let (tk, tn) = (target.kind.trim(), target.name.trim());
    core_assets.iter().enumerate().filter(|(_, c)| c.kind.trim() == tk && c.name.trim() == tn).collect()
}

fn make_error(
    kind: VisualRefErrorKind,
    shot: &FilmStoryboardShot,
    raw_key: &str,
    requested_state: Option<&str>,
    matched: Option<(&str, Option<&str>)>,
    available_candidates: Vec<CoreAssetCandidate>,
    message: String,
) -> ResolvedVisualRef<'static> {
    ResolvedVisualRef::Unresolved(VisualRefError {
        kind, shot_id: shot.shot_id.clone(), shot_number: shot.shot_number,
        raw_key: raw_key.to_string(), requested_state: requested_state.map(String::from),
        matched_asset_key: matched.map(|(k, _)| k.to_string()),
        matched_state: matched.and_then(|(_, s)| s.map(String::from)),
        available_candidates, message,
    })
}

/// 计算有效必选标记：`single_shot_key` 与 `explicit_binding` 视同必选，防止关键单次物件被静默丢弃。
pub(crate) fn is_effective_required(vr: &FilmShotVisualRef, asset: &FilmCoreAsset) -> bool {
    vr.required || matches!(asset.importance.trim(), "single_shot_key" | "explicit_binding")
}

fn resolve_mismatched_state<'a>(
    core_assets: &'a [FilmCoreAsset],
    shot: &FilmStoryboardShot,
    vr: &FilmShotVisualRef,
    raw_key: &str,
    idx: usize,
    asset: &'a FilmCoreAsset,
    want_state: &str,
) -> ResolvedVisualRef<'a> {
    let a_state = opt_trim(asset.state_label.as_deref());
    let family = family_of(core_assets, asset);
    let cands: Vec<CoreAssetCandidate> = family.iter().map(|(_, c)| to_candidate(c)).collect();
    let cand_text = format_candidates(&cands);
    let matched = Some((asset.asset_key.trim(), a_state));
    if opt_trim(asset.existing_asset_ref.as_deref()).is_some() {
        return make_error(
            VisualRefErrorKind::BoundAssetStateMismatch, shot, raw_key, Some(want_state), matched, cands,
            format!("镜 {} 引用已绑定外部资产「{}」的未声明状态「{}」，禁止静默回退母卡；可用声明：{}。", shot.shot_number, raw_key, want_state, cand_text),
        );
    }
    if let Some(locked) = a_state {
        return make_error(
            VisualRefErrorKind::LockedStateMismatch, shot, raw_key, Some(want_state), matched, cands,
            format!("镜 {} 引用「{}」已锁定外观「{}」，与镜头请求的状态「{}」冲突，禁止静默复用；同主体可用卡：{}。", shot.shot_number, raw_key, locked, want_state, cand_text),
        );
    }
    if family.len() > 1 {
        return make_error(
            VisualRefErrorKind::MultiStateAmbiguity, shot, raw_key, Some(want_state), matched, cands,
            format!("镜 {} 引用「{}」的状态「{}」未在多态家族中登记，禁止静默回退母卡；可用状态卡：{}。", shot.shot_number, raw_key, want_state, cand_text),
        );
    }
    ResolvedVisualRef::BaseCardWithDynamicState { asset, core_index: idx, dynamic_state: want_state.to_string(), required: is_effective_required(vr, asset) }
}

fn resolve_with_groups<'a>(
    core_assets: &'a [FilmCoreAsset],
    key_groups: &BTreeMap<String, CoreKeyGroupKind>,
    shot: &FilmStoryboardShot,
    vr: &FilmShotVisualRef,
) -> ResolvedVisualRef<'a> {
    let k = vr.asset_key.trim();
    let want_state = opt_trim(vr.state_label.as_deref());
    if k.is_empty() {
        return make_error(VisualRefErrorKind::EmptyAssetKey, shot, "", want_state, None, vec![], format!("镜 {} 存在空的视觉参考 assetKey。", shot.shot_number));
    }
    if k.starts_with("@drama{")
        && !matches!(key_groups.get(k), Some(CoreKeyGroupKind::InvalidDuplicate { .. }))
    {
        return ResolvedVisualRef::DirectDramaToken { token: k.to_string(), requested_state: want_state.map(String::from), required: vr.required };
    }
    if let Some(group) = key_groups.get(k) {
        return match group {
            CoreKeyGroupKind::InvalidDuplicate { indices, reason } => {
                let cands = indices.iter().map(|&i| to_candidate(&core_assets[i])).collect();
                make_error(
                    VisualRefErrorKind::DuplicateCoreAssetKey, shot, k, want_state, Some((k, None)), cands,
                    format!("镜 {} 引用的核心资产键「{}」存在非法重复定义（{}）。", shot.shot_number, k, reason),
                )
            }
            CoreKeyGroupKind::Single(idx) => {
                let asset = &core_assets[*idx];
                let a_state = opt_trim(asset.state_label.as_deref());
                match want_state {
                    None => ResolvedVisualRef::ExactCore { asset, core_index: *idx, required: is_effective_required(vr, asset) },
                    Some(st) if a_state == Some(st) => ResolvedVisualRef::ExactCore { asset, core_index: *idx, required: is_effective_required(vr, asset) },
                    Some(st) => resolve_mismatched_state(core_assets, shot, vr, k, *idx, asset, st),
                }
            }
            CoreKeyGroupKind::SharedKeyMultiState(pairs) => {
                if let Some(st) = want_state {
                    if let Some((idx, _)) = pairs.iter().find(|(_, s)| s == st) {
                        let asset = &core_assets[*idx];
                        return ResolvedVisualRef::ExactCore { asset, core_index: *idx, required: is_effective_required(vr, asset) };
                    }
                }
                let cands: Vec<CoreAssetCandidate> = pairs.iter().map(|(i, _)| to_candidate(&core_assets[*i])).collect();
                let text = format_candidates(&cands);
                let msg = match want_state {
                    None => format!("镜 {} 引用同键多态资产「{}」时缺少 stateLabel，无法唯一定位；可用状态：{}。", shot.shot_number, k, text),
                    Some(st) => format!("镜 {} 引用同键多态资产「{}」的未登记状态「{}」，禁止静默回退；可用状态：{}。", shot.shot_number, k, st, text),
                };
                make_error(VisualRefErrorKind::MultiStateAmbiguity, shot, k, want_state, Some((k, None)), cands, msg)
            }
        };
    }

    let name_hits: Vec<(usize, &FilmCoreAsset)> = core_assets
        .iter().enumerate()
        .filter(|(_, a)| a.name.trim() == k || opt_trim(a.existing_asset_ref.as_deref()) == Some(k))
        .collect();
    if name_hits.is_empty() {
        return make_error(VisualRefErrorKind::NotDeclaredInCoreAssets, shot, k, want_state, None, vec![], format!("镜 {} 视觉参考「{}」未在 coreAssets 中声明，导出前请核对拼写或补充资产定义。", shot.shot_number, k));
    }
    if let Some((bad_key, reason)) = name_hits.iter().find_map(|(_, a)| match key_groups.get(a.asset_key.trim()) {
        Some(CoreKeyGroupKind::InvalidDuplicate { reason, .. }) => Some((a.asset_key.trim(), reason.as_str())),
        _ => None,
    }) {
        let cands = name_hits.iter().map(|(_, a)| to_candidate(a)).collect();
        return make_error(
            VisualRefErrorKind::DuplicateCoreAssetKey, shot, k, want_state, Some((bad_key, None)), cands,
            format!("镜 {} 引用的资产「{}」关联非法重复键「{}」（{}）。", shot.shot_number, k, bad_key, reason),
        );
    }
    match want_state {
        None if name_hits.len() == 1 => ResolvedVisualRef::ExactCore { asset: name_hits[0].1, core_index: name_hits[0].0, required: is_effective_required(vr, name_hits[0].1) },
        None => {
            let cands: Vec<CoreAssetCandidate> = name_hits.iter().map(|(_, a)| to_candidate(a)).collect();
            let text = format_candidates(&cands);
            make_error(VisualRefErrorKind::MultiStateAmbiguity, shot, k, None, None, cands, format!("镜 {} 按名称引用「{}」命中多张状态卡，请指定唯一 assetKey 或 stateLabel：{}。", shot.shot_number, k, text))
        }
        Some(st) => {
            let exact: Vec<(usize, &FilmCoreAsset)> = name_hits.iter().copied().filter(|(_, a)| opt_trim(a.state_label.as_deref()) == Some(st)).collect();
            if exact.len() == 1 {
                ResolvedVisualRef::ExactCore { asset: exact[0].1, core_index: exact[0].0, required: is_effective_required(vr, exact[0].1) }
            } else if exact.len() > 1 || name_hits.len() > 1 {
                let pool = if exact.len() > 1 { &exact } else { &name_hits };
                let cands: Vec<CoreAssetCandidate> = pool.iter().map(|(_, a)| to_candidate(a)).collect();
                let text = format_candidates(&cands);
                make_error(VisualRefErrorKind::MultiStateAmbiguity, shot, k, Some(st), None, cands, format!("镜 {} 引用「{}」状态「{}」存在多态歧义或未登记，可用卡：{}。", shot.shot_number, k, st, text))
            } else {
                resolve_mismatched_state(core_assets, shot, vr, k, name_hits[0].0, name_hits[0].1, st)
            }
        }
    }
}

/// 解析单条视觉引用（无副作用、纯只读）。
#[allow(dead_code)]
pub(crate) fn resolve_visual_ref<'a>(
    core_assets: &'a [FilmCoreAsset],
    shot: &FilmStoryboardShot,
    vr: &FilmShotVisualRef,
) -> ResolvedVisualRef<'a> {
    let groups = classify_core_key_groups(core_assets, std::slice::from_ref(shot));
    resolve_with_groups(core_assets, &groups, shot, vr)
}

/// 一次性解析全部分镜的全部视觉引用，收集全量分组判定、错误与单镜双态提示（绝不在首错短路）。
pub(crate) fn resolve_storyboard_visual_refs<'a>(
    shots: &[FilmStoryboardShot],
    core_assets: Option<&'a [FilmCoreAsset]>,
) -> StoryboardRefAudit<'a> {
    let assets = core_assets.unwrap_or(&[]);
    let key_groups = classify_core_key_groups(assets, shots);
    let duplicate_core_keys: Vec<String> = key_groups
        .iter()
        .filter_map(|(k, g)| matches!(g, CoreKeyGroupKind::InvalidDuplicate { .. }).then(|| k.clone()))
        .collect();

    let mut out_shots = Vec::with_capacity(shots.len());
    let mut errors = Vec::new();
    let mut all_duals = Vec::new();
    for shot in shots {
        let mut items = Vec::new();
        let mut per_family: HashMap<(String, String), Vec<(usize, &FilmCoreAsset)>> = HashMap::new();
        if let Some(intent) = &shot.reference_intent {
            for vr in &intent.visual_refs {
                let res = resolve_with_groups(assets, &key_groups, shot, vr);
                match &res {
                    ResolvedVisualRef::ExactCore { asset, core_index, .. }
                    | ResolvedVisualRef::BaseCardWithDynamicState { asset, core_index, .. } => {
                        let key = (asset.kind.trim().to_string(), asset.name.trim().to_string());
                        let list = per_family.entry(key).or_default();
                        if !list.iter().any(|(i, _)| i == core_index) {
                            list.push((*core_index, asset));
                        }
                    }
                    ResolvedVisualRef::Unresolved(err) => errors.push(err.clone()),
                    ResolvedVisualRef::DirectDramaToken { .. } => {}
                }
                items.push(res);
            }
        }
        let mut dual_states = Vec::new();
        let mut families: Vec<_> = per_family.into_iter().filter(|(_, v)| v.len() >= 2).collect();
        families.sort_by(|a, b| a.0.cmp(&b.0));
        for ((kind, name), entries) in families {
            let asset_keys: Vec<String> = entries.iter().map(|(_, a)| a.asset_key.trim().to_string()).collect();
            let state_labels: Vec<String> = entries.iter().map(|(_, a)| opt_trim(a.state_label.as_deref()).unwrap_or("默认态").to_string()).collect();
            let dual = DualStateInShot {
                shot_id: shot.shot_id.clone(),
                shot_number: shot.shot_number,
                kind,
                name: name.clone(),
                asset_keys,
                state_labels: state_labels.clone(),
                message: format!("镜 {} 同镜绑定了「{}」的多个外观状态（{}），单段生成存在双体/串态风险；建议保留起始态并将变化写入画面动作，或在切换处拆镜（非阻塞提示）。", shot.shot_number, name, state_labels.join(" / ")),
            };
            all_duals.push(dual.clone());
            dual_states.push(dual);
        }
        out_shots.push(ShotRefResolution { shot_id: shot.shot_id.clone(), shot_number: shot.shot_number, items, dual_states });
    }
    StoryboardRefAudit { key_groups, duplicate_core_keys, shots: out_shots, errors, dual_states: all_duals }
}
