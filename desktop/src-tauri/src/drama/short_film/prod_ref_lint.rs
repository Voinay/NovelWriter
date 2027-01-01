//! 基于统一引用解析器（`prod_ref_resolve`）的 0ms 分镜引用级体检输出器。
//!
//! 关键不变量：
//! 1. 仅消费 `resolve_storyboard_visual_refs` 的结构化审计结果，保证 0ms 体检与下游导出预检 100% 同口径；
//! 2. 区分阻断性状态/绑定/多态错误（`error`）、单镜双态风险（`warning`）与单卡动态状态保留（`info`）。

use serde_json::json;
use std::collections::{BTreeMap, HashSet};

use super::prod_ref_resolve::{
    opt_trim, resolve_storyboard_visual_refs, CoreKeyGroupKind, ResolvedVisualRef,
    VisualRefErrorKind,
};
use super::prod_refs::FilmCoreAsset;
use super::prod_types_board::{FilmStoryboardLintWarning, FilmStoryboardShot};

/// 供 `prod_lint::lint_storyboard_full` 调用的 0ms 引用体检入口（与导出共用同一解析逻辑）。
pub(crate) fn lint_storyboard_visual_refs(
    shots: &[FilmStoryboardShot],
    core_assets: Option<&[FilmCoreAsset]>,
) -> Vec<FilmStoryboardLintWarning> {
    let audit = resolve_storyboard_visual_refs(shots, core_assets);
    let mut out = Vec::with_capacity(
        audit.duplicate_core_keys.len() + audit.errors.len() + audit.dual_states.len(),
    );
    for (dup, group) in &audit.key_groups {
        if let CoreKeyGroupKind::InvalidDuplicate { reason, .. } = group {
            out.push(FilmStoryboardLintWarning {
                code: "duplicate_core_asset_key".into(),
                severity: "error".into(),
                shot_id: None,
                shot_number: None,
                message: format!("coreAssets 中 assetKey「{dup}」存在非法重复（{reason}），请修正后再导出。"),
                metrics: None,
            });
        }
    }
    for (shot, resolved) in shots.iter().zip(&audit.shots) {
        if let Some(intent) = &shot.reference_intent {
            let voice_only: HashSet<&str> = intent
                .voice_only_speakers
                .iter()
                .filter_map(|s| opt_trim(Some(s)))
                .collect();
            for vr in &intent.visual_refs {
                let k = vr.asset_key.trim();
                if !k.is_empty() && voice_only.contains(k) {
                    out.push(FilmStoryboardLintWarning {
                        code: "voice_only_in_visual_refs".into(),
                        severity: "warning".into(),
                        shot_id: Some(shot.shot_id.clone()),
                        shot_number: Some(shot.shot_number),
                        message: format!(
                            "镜 {} 将仅发声声源「{k}」同时列为视觉参考，请确认其是否真需出镜定妆。",
                            shot.shot_number
                        ),
                        metrics: None,
                    });
                }
            }
        }
        for item in &resolved.items {
            match item {
                ResolvedVisualRef::BaseCardWithDynamicState { asset, dynamic_state, .. } => {
                    let m = BTreeMap::from([
                        ("assetKey".into(), json!(asset.asset_key)),
                        ("dynamicState".into(), json!(dynamic_state)),
                    ]);
                    out.push(FilmStoryboardLintWarning {
                        code: "dynamic_shot_state_on_base_card".into(),
                        severity: "info".into(),
                        shot_id: Some(shot.shot_id.clone()),
                        shot_number: Some(shot.shot_number),
                        message: format!(
                            "镜 {} 复用唯一基卡「{}」并保留镜内动态画面状态「{}」，不另建额外定妆图卡。",
                            shot.shot_number, asset.name, dynamic_state
                        ),
                        metrics: Some(m),
                    });
                }
                ResolvedVisualRef::Unresolved(err) => {
                    if err.kind == VisualRefErrorKind::NotDeclaredInCoreAssets && core_assets.is_none() {
                        continue;
                    }
                    let (code, severity) = match err.kind {
                        VisualRefErrorKind::EmptyAssetKey => ("empty_visual_ref_key", "error"),
                        VisualRefErrorKind::DuplicateCoreAssetKey => ("duplicate_core_asset_key", "error"),
                        VisualRefErrorKind::BoundAssetStateMismatch => ("bound_asset_state_mismatch", "error"),
                        VisualRefErrorKind::LockedStateMismatch => ("locked_state_mismatch", "error"),
                        VisualRefErrorKind::MultiStateAmbiguity => ("multi_state_ambiguity", "error"),
                        VisualRefErrorKind::NotDeclaredInCoreAssets => ("unresolved_core_asset_key", "warning"),
                    };
                    let mut m = BTreeMap::from([("rawKey".into(), json!(err.raw_key))]);
                    if let Some(st) = &err.requested_state {
                        m.insert("requestedState".into(), json!(st));
                    }
                    if !err.available_candidates.is_empty() {
                        m.insert("availableCandidates".into(), json!(err.available_candidates));
                    }
                    out.push(FilmStoryboardLintWarning {
                        code: code.into(),
                        severity: severity.into(),
                        shot_id: Some(err.shot_id.clone()),
                        shot_number: Some(err.shot_number),
                        message: err.message.clone(),
                        metrics: Some(m),
                    });
                }
                ResolvedVisualRef::ExactCore { .. } | ResolvedVisualRef::DirectDramaToken { .. } => {}
            }
        }
        for dual in &resolved.dual_states {
            let m = BTreeMap::from([
                ("assetKeys".into(), json!(dual.asset_keys)),
                ("stateLabels".into(), json!(dual.state_labels)),
            ]);
            out.push(FilmStoryboardLintWarning {
                code: "dual_state_in_single_shot".into(),
                severity: "warning".into(),
                shot_id: Some(dual.shot_id.clone()),
                shot_number: Some(dual.shot_number),
                message: dual.message.clone(),
                metrics: Some(m),
            });
        }
    }
    out
}
