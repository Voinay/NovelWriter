//! 短片核心待建资产、单镜参考意图与旧稿兼容解析接口。
//!
//! 关键不变量：
//! 1. 保留 `shot.asset_refs` 的旧语义（显式绑定，最高优先级，绝不静默丢弃）；
//! 2. 严格区分新稿显式 `no_visual_refs_needed` 与旧稿缺省空清单（旧稿绝不等同于“明确不用图”）；
//! 3. 声源（`voice_only_speakers` / `phone_or_speaker` / `voice_over`）与视觉出镜角色严格分离，不依赖题材词表或频次截断。

use serde::{Deserialize, Serialize};
use std::collections::HashSet;

use super::prod_types_board::{
    FilmStoryboardLintWarning, FilmStoryboardShot, ShortFilmStoryboardRevision,
};

/// 项目级核心待建视觉资产定义（仅视觉三类；无形声源不入表）。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct FilmCoreAsset {
    pub asset_key: String,
    pub kind: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state_label: Option<String>,
    pub importance: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visual_summary: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bundled_details: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub existing_asset_ref: Option<String>,
}

/// 单镜显式视觉参考意图条目。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct FilmShotVisualRef {
    pub asset_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state_label: Option<String>,
    pub role: String,
    pub required: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// 单镜参考意图（缺省 `None` 表示旧稿未声明，绝不等同于“明确不用图”）。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct FilmShotReferenceIntent {
    #[serde(default)]
    pub visual_refs: Vec<FilmShotVisualRef>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub no_visual_refs_needed: bool,
    #[serde(default)]
    pub voice_only_speakers: Vec<String>,
    #[serde(default)]
    pub voice_ref_speakers: Vec<String>,
    #[serde(default)]
    pub set_dressing: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub space_group: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state_transition: Option<String>,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// 分镜引用规划模式（供导出层严格区分新稿与旧稿）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StoryboardReferenceMode {
    Explicit,
    Partial,
    LegacyUnspecified,
}

/// 供导出分组与素材引用决策直接消费的单镜解析结果。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedShotRefIntent {
    pub shot_id: String,
    pub shot_number: u32,
    pub explicit_asset_refs: Vec<String>,
    pub visual_refs: Vec<FilmShotVisualRef>,
    pub explicitly_no_visual_refs: bool,
    pub has_explicit_intent: bool,
    pub voice_only_speakers: Vec<String>,
    pub voice_ref_speakers: Vec<String>,
    pub set_dressing: Vec<String>,
    pub space_group: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state_transition: Option<String>,
    pub legacy_characters: Vec<String>,
    pub legacy_locations: Vec<String>,
    pub legacy_props: Vec<String>,
}

/// 判断对白发声方式是否为非出镜声源（设备播报/旁白）。
pub(crate) fn is_non_visual_delivery(delivery: Option<&str>) -> bool {
    matches!(
        delivery.map(str::trim),
        Some("phone_or_speaker" | "voice_over")
    )
}

fn push_unique(dst: &mut Vec<String>, seen: &mut HashSet<String>, raw: &str) {
    let clean = raw.trim();
    if !clean.is_empty() && seen.insert(clean.to_string()) {
        dst.push(clean.to_string());
    }
}

fn canonical_space_group(scene_heading: &str, explicit: Option<&str>) -> String {
    if let Some(s) = explicit.map(str::trim).filter(|s| !s.is_empty()) {
        return s.to_string();
    }
    scene_heading
        .split(['·', '•', '-', '—', '/', '／'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("·")
}

impl FilmStoryboardShot {
    /// 解析本镜参考意图（保留 `asset_refs` 旧语义，绝不把旧稿空字段当“明确不用图”）。
    pub fn resolve_ref_intent(&self) -> ResolvedShotRefIntent {
        let mut voice_only = Vec::new();
        let mut voice_only_seen = HashSet::new();
        if let Some(intent) = &self.reference_intent {
            for s in &intent.voice_only_speakers {
                push_unique(&mut voice_only, &mut voice_only_seen, s);
            }
        }
        // 设备播报/画外旁白说话人若无其他出镜证据，归入 voice_only，防止误铸角色定妆卡。
        let on_screen_speakers: HashSet<&str> = self
            .dialogue
            .iter()
            .filter(|d| !is_non_visual_delivery(d.delivery.as_deref()))
            .map(|d| d.speaker.trim())
            .filter(|s| !s.is_empty())
            .collect();
        for d in &self.dialogue {
            let spk = d.speaker.trim();
            if !spk.is_empty()
                && is_non_visual_delivery(d.delivery.as_deref())
                && !on_screen_speakers.contains(spk)
            {
                push_unique(&mut voice_only, &mut voice_only_seen, spk);
            }
        }

        let mut voice_refs = Vec::new();
        let mut voice_ref_seen = HashSet::new();
        if let Some(intent) = &self.reference_intent {
            for s in &intent.voice_ref_speakers {
                push_unique(&mut voice_refs, &mut voice_ref_seen, s);
            }
        } else {
            for d in &self.dialogue {
                let spk = d.speaker.trim();
                if !spk.is_empty() && !is_non_visual_delivery(d.delivery.as_deref()) {
                    push_unique(&mut voice_refs, &mut voice_ref_seen, spk);
                }
            }
        }

        let legacy_characters: Vec<String> = self
            .characters
            .iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && !voice_only_seen.contains(s))
            .collect();
        let legacy_locations: Vec<String> = self
            .locations
            .iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        let legacy_props: Vec<String> = self
            .props
            .iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();

        let (has_explicit_intent, visual_refs, explicitly_no_visual_refs, set_dressing, space_group, state_transition) =
            match &self.reference_intent {
                Some(intent) => (
                    true,
                    intent.visual_refs.clone(),
                    intent.no_visual_refs_needed && intent.visual_refs.is_empty(),
                    intent.set_dressing.clone(),
                    canonical_space_group(&self.scene_heading, intent.space_group.as_deref()),
                    intent.state_transition.clone(),
                ),
                None => (
                    false,
                    vec![],
                    false,
                    vec![],
                    canonical_space_group(&self.scene_heading, None),
                    None,
                ),
            };

        ResolvedShotRefIntent {
            shot_id: self.shot_id.clone(),
            shot_number: self.shot_number,
            explicit_asset_refs: self.asset_refs.clone(),
            visual_refs,
            explicitly_no_visual_refs,
            has_explicit_intent,
            voice_only_speakers: voice_only,
            voice_ref_speakers: voice_refs,
            set_dressing,
            space_group,
            state_transition,
            legacy_characters,
            legacy_locations,
            legacy_props,
        }
    }
}

impl ShortFilmStoryboardRevision {
    /// 返回当前分镜的参考意图模式（严格区分新稿显式声明与旧稿缺省）。
    pub fn reference_mode(&self) -> StoryboardReferenceMode {
        let has_core = self.core_assets.is_some();
        let with_intent = self.shots.iter().filter(|s| s.reference_intent.is_some()).count();
        if !has_core && with_intent == 0 {
            StoryboardReferenceMode::LegacyUnspecified
        } else if has_core && !self.shots.is_empty() && with_intent == self.shots.len() {
            StoryboardReferenceMode::Explicit
        } else {
            StoryboardReferenceMode::Partial
        }
    }

    /// 返回新稿声明的项目级核心资产表（旧稿为 `None`）。
    pub fn declared_core_assets(&self) -> Option<&[FilmCoreAsset]> {
        self.core_assets.as_deref()
    }

    /// 按镜序解析全片逐镜参考意图。
    pub fn resolve_shot_ref_intents(&self) -> Vec<ResolvedShotRefIntent> {
        self.shots.iter().map(FilmStoryboardShot::resolve_ref_intent).collect()
    }

    /// 汇总全片发声人：返回 `(建议音色参考说话人, 仅发声不视觉建卡声源)`。
    pub fn collect_voice_speakers(&self) -> (Vec<String>, Vec<String>) {
        let (mut voiced, mut seen_v) = (Vec::new(), HashSet::new());
        let (mut only, mut seen_o) = (Vec::new(), HashSet::new());
        for r in self.resolve_shot_ref_intents() {
            for s in r.voice_ref_speakers {
                push_unique(&mut voiced, &mut seen_v, &s);
            }
            for s in r.voice_only_speakers {
                push_unique(&mut only, &mut seen_o, &s);
            }
        }
        (voiced, only)
    }

    /// 按 `asset_key`（或既有引用/名称 + 可选状态）精确查找核心资产定义（支持合法同键多态，绝不做模糊合并或静默回退首卡）。
    pub fn find_core_asset<'a>(
        &'a self,
        key_or_name: &str,
        state_label: Option<&str>,
    ) -> Option<&'a FilmCoreAsset> {
        use super::prod_ref_resolve::{classify_core_key_groups, opt_trim, CoreKeyGroupKind};
        let needle = key_or_name.trim();
        if needle.is_empty() {
            return None;
        }
        let want_state = opt_trim(state_label);
        let assets = self.core_assets.as_deref()?;
        let groups = classify_core_key_groups(assets, &self.shots);
        if let Some(group) = groups.get(needle) {
            return match group {
                CoreKeyGroupKind::Single(idx) => {
                    let a = &assets[*idx];
                    want_state
                        .is_none_or(|st| opt_trim(a.state_label.as_deref()) == Some(st))
                        .then_some(a)
                }
                CoreKeyGroupKind::SharedKeyMultiState(pairs) => {
                    let st = want_state?;
                    pairs
                        .iter()
                        .find(|(_, s)| s == st)
                        .map(|(idx, _)| &assets[*idx])
                }
                CoreKeyGroupKind::InvalidDuplicate { .. } => None,
            };
        }
        let hits: Vec<&FilmCoreAsset> = assets
            .iter()
            .filter(|a| {
                let name_hit = a.name.trim() == needle
                    || opt_trim(a.existing_asset_ref.as_deref()) == Some(needle);
                name_hit
                    && want_state.is_none_or(|st| opt_trim(a.state_label.as_deref()) == Some(st))
            })
            .collect();
        if hits.len() != 1 {
            return None;
        }
        let found = hits[0];
        if matches!(
            groups.get(found.asset_key.trim()),
            Some(CoreKeyGroupKind::InvalidDuplicate { .. })
        ) {
            return None;
        }
        Some(found)
    }
}

/// 0ms 校验新稿参考意图自洽性（委托至 `prod_ref_resolve::lint_storyboard_visual_refs`，与导出同口径）。
pub(crate) fn lint_storyboard_references(
    shots: &[FilmStoryboardShot],
    core_assets: Option<&[FilmCoreAsset]>,
) -> Vec<FilmStoryboardLintWarning> {
    super::prod_ref_resolve::lint_storyboard_visual_refs(shots, core_assets)
}
