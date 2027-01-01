//! 旧稿无独立用图声明。用委托、定妆、特写和跨段复现提供保守建议，原场记逐项保留。
use super::*;
use crate::drama::short_film::prod_refs::ResolvedShotRefIntent as Intent;
use std::collections::HashSet;

#[derive(Default)]
pub(super) struct Focus {
    props: HashSet<String>,
    pinned: HashSet<String>,
    places: HashSet<String>,
    selected: HashSet<String>,
}

fn close(s: &Shot) -> bool {
    matches!(
        s.shot_size.trim().to_lowercase().as_str(),
        "特写" | "大特写" | "极特写" | "cu" | "ecu" | "close-up" | "insert"
    )
}

// 资料里的实体名可能含不同空格与大小写。型号和英文单词需有边界，避免把 T4 当作 T40。
fn mentioned(text: &str, name: &str) -> bool {
    let name = name.trim();
    if name.is_empty() {
        return false;
    }
    let word = |ch: char| ch.is_ascii_alphanumeric();
    text.match_indices(name).any(|(index, _)| {
        !(name.starts_with(word) && text[..index].ends_with(word)
            || name.ends_with(word) && text[index + name.len()..].starts_with(word))
    })
}

fn normalized(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

impl Focus {
    pub(super) fn analyze(snapshot: &Snapshot, intents: &[Intent]) -> Self {
        let mut f = Self::default();
        let Some(board) = &snapshot.storyboard else {
            return f;
        };
        let com = &snapshot.commission;
        if let Some(ip) = &com.ip_binding {
            f.selected.extend(
                ip.selected_member_ids
                    .iter()
                    .chain(&ip.selected_prop_ids)
                    .chain(&ip.selected_product_ids)
                    .chain(&ip.selected_scene_ids)
                    .chain(ip.role_names.values())
                    .cloned(),
            );
        }
        for a in board.declared_core_assets().unwrap_or_default() {
            f.selected.insert(a.name.clone());
        }
        let materials: Vec<_> = com.materials.iter().map(|m| normalized(&m.content)).collect();
        let mut previous = HashMap::new();
        let mut places = HashSet::new();
        for (i, (s, r)) in board.shots.iter().zip(intents).enumerate() {
            for name in &r.legacy_locations {
                if !places.insert(name) || s.shot_size.contains("全景") || s.shot_size.contains("远景") {
                    f.places.insert(name.clone());
                }
            }
            for name in &r.legacy_props {
                let reappears = previous.insert(name, i).is_some_and(|last: usize| {
                    let prior = &intents[last].legacy_locations;
                    i > last + 1 && !r.legacy_locations.iter().any(|location| prior.contains(location))
                });
                let directed = s.director_note.as_ref().is_some_and(|d| d.contains(name));
                let specified = com.constraints.hard_keep.iter().any(|h| h.contains(name))
                    || com.raw_request.contains(name);
                if specified || directed || r.legacy_props.len() == 1 {
                    f.pinned.insert(name.clone());
                }
                // 仅将附件中点名、且本镜场记在场的物件纳入备选，绝不挤掉必选项或导致额外切段。
                let in_materials = || {
                    let key = normalized(name);
                    materials.iter().any(|text| mentioned(text, &key))
                };
                if reappears || close(s) || (!f.props.contains(name) && in_materials()) {
                    f.props.insert(name.clone());
                }
            }
        }
        f
    }

    pub(super) fn fill(
        &self,
        s: &Shot,
        r: &Intent,
        db: &mut Catalog,
        styled: &mut Value,
        p: &mut FramePlan,
    ) -> AppResult<()> {
        let primary = r
            .legacy_locations
            .iter()
            .find(|name| r.space_group.split('·').any(|v| v == name.as_str()))
            .or_else(|| r.legacy_locations.first());
        for (kind, names) in [
            ("character", &r.legacy_characters),
            ("location", &r.legacy_locations),
            ("prop", &r.legacy_props),
        ] {
            for name in names {
                if r.set_dressing.contains(name) {
                    p.describe(name);
                    continue;
                }
                let existing = db.lookup(name, Some(kind))?;
                let bound =
                    existing.is_some_and(|c| self.selected.contains(&c.id) || !db.drafts.contains(&c.name));
                // 明确指定的换装/场景变体优先，避免又在该镜挂上同一角色的基础卡。
                let family = existing
                    .and_then(|c| db.families.get(&c.tag()))
                    .cloned()
                    .unwrap_or_else(|| format!("{kind}/{name}"));
                if p.required.iter().any(|t| db.families.get(t) == Some(&family)) {
                    continue;
                }
                let mandatory = bound
                    || self.selected.contains(name)
                    || kind == "character"
                    || (kind == "prop" && self.pinned.contains(name));
                let keep = mandatory
                    || match kind {
                        "location" => {
                            Some(name) == primary
                                && !close(s)
                                && (self.places.contains(name) || r.legacy_characters.is_empty())
                        }
                        _ => self.props.contains(name),
                    };
                if keep {
                    let tag = db.define(styled, kind, name, name)?;
                    p.add(&tag, mandatory || kind == "location");
                } else {
                    p.describe(name);
                }
            }
        }
        Ok(())
    }
}

/// 允许用户直接点选场记名，未定妆时也能锁住单次关键物。不存在或跨类同名的键不猜测。
pub(super) fn declared(shot: &Shot, key: &str, db: &mut Catalog, styled: &mut Value) -> AppResult<String> {
    let mut choices = [
        ("character", &shot.characters),
        ("location", &shot.locations),
        ("prop", &shot.props),
    ]
    .into_iter()
    .filter(|(_, names)| names.iter().any(|s| s.trim() == key));
    if let Some((kind, _)) = choices.next().filter(|_| choices.next().is_none()) {
        return db.define(styled, kind, key, key);
    }
    Err(missing(key))
}
