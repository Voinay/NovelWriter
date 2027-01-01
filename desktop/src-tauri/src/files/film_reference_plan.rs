//! 短片只规划一次。显式绑定和状态按完整身份解析，资产库、在场清单和逐镜引用互相独立。
use super::*;
use crate::drama::short_film::{text_sha256, FilmCoreAsset};
use std::collections::HashMap;

#[path = "film_legacy.rs"]
mod legacy;
#[path = "film_selected_refs.rs"]
mod selected;
use crate::drama::short_film::{resolve_storyboard_visual_refs, CoreKeyGroupKind};

#[derive(Default)]
struct Catalog {
    cards: Vec<Card>,
    variant_parents: HashMap<String, String>,
    // 原始核心卡下标来自分镜解析器。禁止按同键最后一张覆盖前一张。
    core_tags: HashMap<String, HashMap<usize, String>>,
    drafts: Vec<String>,
    families: HashMap<String, String>,
    // 同主体多态母图指针：(kind, base_name) -> (mother_asset_id, mother_full_name)。
    family_mothers: HashMap<(String, String), (String, String)>,
}

struct Card {
    id: String,
    name: String,
    kind: String,
    aliases: Vec<String>,
}

impl Card {
    fn tag(&self) -> String {
        format!("@drama{{{}:{}}}", self.id, self.name)
    }
}

const KINDS: [(&str, &str, &str, &str, &str); 3] = [
    (
        "character",
        "character_sheets",
        "char",
        "primary_sheet_prompt",
        "角色定妆，统一造型，正面与侧面、全身和面部细节",
    ),
    (
        "location",
        "scene_sheets",
        "scene",
        "four_view_prompt",
        "空场景四视图，固定环境布局、材质和光源",
    ),
    (
        "prop",
        "prop_sheets",
        "prop",
        "image_generation_prompt",
        "道具设定图，中性灰背景，保留材质与结构",
    ),
];

fn valid(name: &str) -> bool {
    !name.trim().is_empty() && !name.contains(['{', '}', ':', '\n', '\r', '#'])
}

impl Catalog {
    fn load(styled: &Value) -> Self {
        let mut db = Self::default();
        for (kind, field, ..) in KINDS {
            let subset = json!({(field):styled[field]});
            for tag in collect_visual_asset_tokens(&subset) {
                let Some((id, name)) = tag[7..tag.len() - 1].split_once(':') else {
                    continue;
                };
                let aliases = styled[field]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|c| c["asset_id"] == id)
                    .and_then(|c| c["aliases"].as_array())
                    .into_iter()
                    .flatten()
                    .filter_map(|s| s.as_str().map(String::from))
                    .collect();
                let base_name = name.split_once('·').map(|(b, _)| b.trim()).unwrap_or(name.trim());
                if !base_name.is_empty() {
                    db.family_mothers
                        .entry((kind.into(), base_name.into()))
                        .or_insert_with(|| (id.into(), name.into()));
                }
                db.cards.push(Card {
                    id: id.into(),
                    name: name.into(),
                    kind: kind.into(),
                    aliases,
                });
            }
        }
        // 仅从明确登记的父子卡关系取身份。支持非标准 ID，不按名称前缀猜测。
        for (kind, field, variants, key) in [
            ("character", "character_sheets", "outfit_variants", "outfit"),
            ("location", "scene_sheets", "state_variants", "state"),
        ] {
            for parent in styled[field].as_array().into_iter().flatten() {
                let Some(id) = parent["asset_id"].as_str() else {
                    continue;
                };
                for (index, v) in parent[variants].as_array().into_iter().flatten().enumerate() {
                    let fallback = format!("{id}__{key}-{:02}", index + 1);
                    let variant = v["asset_id"]
                        .as_str()
                        .filter(|s| !s.is_empty())
                        .unwrap_or(&fallback);
                    let family = format!("{kind}/{}", parent["name"].as_str().unwrap_or(id));
                    for c in db.cards.iter().filter(|c| c.id == id || c.id == variant) {
                        db.families.insert(c.tag(), family.clone());
                        db.variant_parents.insert(c.tag(), id.into());
                    }
                }
            }
        }
        db
    }

    fn lookup(&self, raw: &str, kind: Option<&str>) -> AppResult<Option<&Card>> {
        let key = raw.trim();
        let mut found = self.cards.iter().filter(|c| c.id == key || c.tag() == key);
        let mut named = self.cards.iter().filter(|c| {
            kind.is_none_or(|k| k == c.kind) && (c.name == key || c.aliases.iter().any(|a| a == key))
        });
        let error = || AppError::invalid(format!("素材「{key}」身份或类型不唯一，请在分镜中指定准确 ID"));
        let result = if let Some(c) = found.next() {
            if found.next().is_some() || kind.is_some_and(|k| k != c.kind) {
                return Err(error());
            }
            Some(c)
        } else {
            let first = named.next();
            if named.next().is_some() {
                return Err(error());
            }
            first
        };
        if let Some(c) = result {
            if !valid(&c.name) || !valid(&c.id) || self.cards.iter().filter(|x| x.id == c.id).count() != 1 {
                return Err(error());
            }
        }
        Ok(result)
    }

    fn define(&mut self, styled: &mut Value, kind: &str, name: &str, desc: &str) -> AppResult<String> {
        self.define_with_meta(styled, kind, name, name, "", desc, None)
    }

    #[allow(clippy::too_many_arguments)]
    fn define_with_meta(
        &mut self,
        styled: &mut Value,
        kind: &str,
        base_name: &str,
        name: &str,
        state_label: &str,
        desc: &str,
        mother: Option<(&str, &str)>,
    ) -> AppResult<String> {
        if let Some(c) = self.lookup(name, Some(kind))? {
            return Ok(c.tag());
        }
        let Some((_, field, prefix, prompt, guide)) = KINDS.iter().find(|(k, ..)| *k == kind) else {
            return Err(AppError::invalid(format!("请核对「{name}」的核心资产类型")));
        };
        if !valid(name) || name.starts_with("@drama") {
            return Err(AppError::invalid(format!(
                "「{name}」无法建立素材卡，请核对名称或 ID"
            )));
        }
        let id = format!("{prefix}-film-{}", &text_sha256(name)[..12]);
        if self.cards.iter().any(|c| c.id == id) {
            return Err(AppError::invalid(format!("「{name}」与已有资产 ID 冲突")));
        }
        let prompt_text = crate::files::film_visual::format_short_film_card_prompt(
            kind, name, desc, guide, mother,
        );
        let mut card = json!({
            "asset_id": id,
            "name": name,
            "base_name": base_name,
            "short_film_card": true,
            (*prompt): prompt_text,
        });
        if !state_label.is_empty() {
            card["state_label"] = json!(state_label);
        }
        if let Some((mid, mname)) = mother {
            card["state_parent_asset_id"] = json!(mid);
            card["state_parent_name"] = json!(mname);
        }
        let detail = match kind {
            "character" => "appearance",
            "location" => "spatial_notes",
            _ => "description",
        };
        card[detail] = json!(desc);
        if !styled[*field].is_array() {
            styled[*field] = json!([]);
        }
        styled[*field].as_array_mut().unwrap().push(card);
        self.family_mothers
            .entry((kind.into(), base_name.into()))
            .or_insert_with(|| (id.clone(), name.into()));
        let c = Card {
            id,
            name: name.into(),
            kind: kind.into(),
            aliases: vec![],
        };
        let tag = c.tag();
        self.cards.push(c);
        self.drafts.push(name.to_owned());
        Ok(tag)
    }
}

fn missing(key: &str) -> AppError {
    AppError::invalid(format!(
        "找不到指定的参考素材「{key}」，请核对项目素材 ID、名称或状态。已保留原分镜"
    ))
}

/// 同一导演版本只构建一次引用计划，供预算、转写和打包共用。
pub(crate) fn plan(
    snapshot: &Snapshot,
    enabled: bool,
    styled: &mut Value,
    warnings: &mut Vec<String>,
) -> AppResult<Vec<FramePlan>> {
    let board = snapshot
        .storyboard
        .as_ref()
        .ok_or_else(|| AppError::invalid("缺少分镜"))?;
    let mut db = Catalog::load(styled);
    let core = board.declared_core_assets().unwrap_or_default();
    let mut issues = vec![];
    let audit = resolve_storyboard_visual_refs(&board.shots, board.declared_core_assets());
    if enabled {
        // 未使用的重复声明也要拦截，避免在打包资产库时悄悄合并。
        for (key, group) in &audit.key_groups {
            if let CoreKeyGroupKind::InvalidDuplicate { reason, .. } = group {
                issues.push(format!("核心资产键「{key}」重复，{reason}"));
            }
        }
        for (index, c) in core.iter().enumerate() {
            if let Err(e) = db.core(styled, index, c) {
                issues.push(format!("核心卡「{}」{}", c.asset_key, e.message));
            }
        }
    }
    let mut plans = vec![];
    let mut uncertain = 0;
    let intents = board.resolve_shot_ref_intents();
    if audit.shots.len() != board.shots.len() || intents.len() != board.shots.len() {
        return Err(AppError::invalid("用图清单与分镜数量不符，请重新核对"));
    }
    let fallback = legacy::Focus::analyze(snapshot, &intents);
    for ((s, r), resolved) in board.shots.iter().zip(&intents).zip(&audit.shots) {
        if resolved.shot_id != s.shot_id
            || resolved.shot_number != s.shot_number
            || resolved.items.len() != r.visual_refs.len()
        {
            return Err(AppError::invalid(format!(
                "{} 引用与镜号不符，请重新核对",
                s.shot_id
            )));
        }
        let mut p = FramePlan {
            space: r.space_group.clone(),
            transition: r.state_transition.clone(),
            speakers: r.voice_ref_speakers.clone(),
            ..Default::default()
        };
        if enabled {
            let mut report = |e: AppError| issues.push(format!("{} · {}", s.shot_id, e.message));
            for key in r
                .explicit_asset_refs
                .iter()
                .map(|k| k.trim())
                .filter(|k| !k.is_empty())
            {
                match db.explicit(s, key, styled) {
                    Ok(tag) => p.add(&tag, true),
                    Err(e) => report(e),
                }
            }
            if !r.visual_refs.is_empty() {
                for (v, item) in r.visual_refs.iter().zip(&resolved.items) {
                    if let Err(e) = db.bind(s, item, v.required, styled, &mut p) {
                        report(e);
                    }
                }
            } else if !r.explicitly_no_visual_refs {
                uncertain += 1;
                if let Err(e) = fallback.fill(s, r, &mut db, styled, &mut p) {
                    report(e);
                }
            }
        } else {
            // 纯文字交付也保留导演写下的动态状态，不因关闭用图而丢失。
            for item in &resolved.items {
                if let crate::drama::short_film::ResolvedVisualRef::BaseCardWithDynamicState {
                    asset,
                    dynamic_state,
                    ..
                } = item
                {
                    p.describe(&format!("{}（{}）", asset.name.trim(), dynamic_state));
                }
            }
        }
        for name in &r.set_dressing {
            p.describe(name);
        }
        for tag in p.required.iter().chain(&p.optional) {
            if let Some(family) = db.families.get(tag) {
                p.states.push((family.clone(), tag.clone()));
            }
        }
        plans.push(p);
    }
    if !issues.is_empty() {
        return Err(AppError::invalid(issues.join("\n")));
    }
    if uncertain > 0 {
        warnings.push(format!("{uncertain} 镜未声明用图，已按全片推断。请核对逐段清单中的状态和单次关键物件，可在分镜中指定参考。"));
    }
    if !db.drafts.is_empty() {
        warnings.push(format!(
            "{} 张待定妆卡仅含文字，未生成图片。{}",
            db.drafts.len(),
            db.drafts.join("、")
        ));
    }
    Ok(plans)
}
