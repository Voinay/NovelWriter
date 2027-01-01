//! 同一 trim 后 `assetKey` 的身份分组判定（供统一引用解析、0ms 体检与交付规划共用）。
//!
//! 关键不变量：
//! 1. 同 `assetKey` 多条记录仅在「同 kind 同 name、各条 stateLabel 均非空且互异、无 existingAssetRef/explicit_binding、全片无 shot.asset_refs 裸键直绑」时接纳为合法同键多态组；
//! 2. 真重复、异名、异类、缺态/重态、含外部绑定或存在裸键直绑时一律判为 `InvalidDuplicate` 并给出明确原因，绝不静默合并或回退母卡。

use std::collections::{BTreeMap, HashSet};

use super::prod_ref_resolve::opt_trim;
use super::prod_refs::FilmCoreAsset;
use super::prod_types_board::FilmStoryboardShot;

/// 同一 trim 后 `assetKey` 在 `coreAssets` 中的身份分组判定。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CoreKeyGroupKind {
    /// 传统单卡唯一键（保留原始 `coreAssets` 下标）。
    Single(usize),
    /// 合法同键多态组：元素为 `(core_index, trimmed_state_label)`，保留原始下标顺序。
    SharedKeyMultiState(Vec<(usize, String)>),
    /// 非法重复键（不得用于静默回退或导出）。
    InvalidDuplicate {
        indices: Vec<usize>,
        reason: String,
    },
}

/// 对 `coreAssets` 中所有非空 trim 后 `assetKey` 做一次性确定性身份分组校验。
pub(crate) fn classify_core_key_groups(
    core_assets: &[FilmCoreAsset],
    shots: &[FilmStoryboardShot],
) -> BTreeMap<String, CoreKeyGroupKind> {
    let mut by_key: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (idx, asset) in core_assets.iter().enumerate() {
        let k = asset.asset_key.trim();
        if !k.is_empty() {
            by_key.entry(k.to_string()).or_default().push(idx);
        }
    }

    let mut out = BTreeMap::new();
    for (key, indices) in by_key {
        if indices.len() == 1 {
            out.insert(key, CoreKeyGroupKind::Single(indices[0]));
            continue;
        }
        if let Some(reason) = validate_shared_key_group(&key, &indices, core_assets, shots) {
            out.insert(key, CoreKeyGroupKind::InvalidDuplicate { indices, reason });
        } else {
            let pairs = indices
                .into_iter()
                .map(|i| {
                    let st = opt_trim(core_assets[i].state_label.as_deref())
                        .expect("validated non-empty stateLabel")
                        .to_string();
                    (i, st)
                })
                .collect();
            out.insert(key, CoreKeyGroupKind::SharedKeyMultiState(pairs));
        }
    }
    out
}

fn validate_shared_key_group(
    key: &str,
    indices: &[usize],
    core_assets: &[FilmCoreAsset],
    shots: &[FilmStoryboardShot],
) -> Option<String> {
    // 完整标签直连项目素材，不能同时充当多个待建状态的局部编号。
    if key.starts_with("@drama{") {
        return Some("项目素材标签不能作为多个状态的共享键".into());
    }
    let first = &core_assets[indices[0]];
    let base_kind = first.kind.trim();
    let base_name = first.name.trim();
    if base_kind.is_empty() || base_name.is_empty() {
        return Some("存在空的 kind 或 name".into());
    }
    for &i in &indices[1..] {
        let a = &core_assets[i];
        if a.kind.trim() != base_kind {
            return Some(format!(
                "同 assetKey 混用不同类型（{} / {}）",
                base_kind,
                a.kind.trim()
            ));
        }
        if a.name.trim() != base_name {
            return Some(format!(
                "同 assetKey 混用不同资产名称（{} / {}）",
                base_name,
                a.name.trim()
            ));
        }
    }
    for &i in indices {
        let a = &core_assets[i];
        if opt_trim(a.existing_asset_ref.as_deref()).is_some()
            || a.importance.trim() == "explicit_binding"
        {
            return Some("含 existingAssetRef 外部绑定或 explicit_binding，禁止同键多态复用".into());
        }
    }
    let mut seen_states = HashSet::new();
    for &i in indices {
        let Some(st) = opt_trim(core_assets[i].state_label.as_deref()) else {
            return Some("同键多态中存在缺少 stateLabel 的条目".into());
        };
        if !seen_states.insert(st) {
            return Some(format!("存在重复的 stateLabel「{st}」"));
        }
    }
    if let Some(shot) = shots
        .iter()
        .find(|s| s.asset_refs.iter().any(|r| r.trim() == key))
    {
        return Some(format!(
            "镜 {} 的 assetRefs 使用裸键「{key}」直绑同键多态资产，指向不明确",
            shot.shot_number
        ));
    }
    None
}
