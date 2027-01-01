//! 只在项目目录内核实导演已选的卡。核心卡的匹配和状态判断委托给分镜体检的同一解析器。
use super::*;
use crate::drama::short_film::{ResolvedVisualRef, VisualRefErrorKind};

impl Catalog {
    /// 保留原始下标，即使前面某张卡建档失败，后续引用也不会错位。
    pub(super) fn core(&mut self, styled: &mut Value, index: usize, asset: &FilmCoreAsset) -> AppResult<()> {
        let key = asset.asset_key.trim();
        if key.is_empty() {
            return Err(AppError::invalid(format!("核心资产键「{key}」为空")));
        }
        let name = asset.name.trim();
        let kind = asset.kind.trim();
        let state = asset.state_label.as_deref().unwrap_or("").trim();
        let full = if state.is_empty() {
            name.to_owned()
        } else {
            format!("{name}·{state}")
        };
        let family_key = (kind.to_string(), name.to_string());
        let tag = if let Some(r) = asset
            .existing_asset_ref
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let resolved = self.bound_tag(r, kind, state)?;
            if let Some((rid, rname)) = resolved
                .strip_prefix("@drama{")
                .and_then(|s| s.strip_suffix('}'))
                .and_then(|s| s.split_once(':'))
            {
                self.family_mothers
                    .entry(family_key.clone())
                    .or_insert_with(|| (rid.to_string(), rname.to_string()));
            }
            resolved
        } else {
            let desc = crate::files::film_visual::join_clean_desc(
                asset.visual_summary.as_deref().unwrap_or(""),
                &asset.bundled_details,
                &full,
            );
            let mother = (!state.is_empty())
                .then(|| self.family_mothers.get(&family_key).cloned())
                .flatten();
            self.define_with_meta(
                styled,
                kind,
                name,
                &full,
                state,
                &desc,
                mother.as_ref().map(|(mid, mname)| (mid.as_str(), mname.as_str())),
            )?
        };
        self.families
            .entry(tag.clone())
            .or_insert_with(|| format!("{kind}/{name}"));
        let group = self.core_tags.entry(key.into()).or_default();
        if group.values().any(|other| other == &tag) {
            return Err(AppError::invalid(format!(
                "「{key}」的多个状态指向同一张素材卡「{tag}」，请核对名称和别名"
            )));
        }
        group.insert(index, tag);
        Ok(())
    }

    /// 校验外部绑定。只有明确指向母卡时才允许解析同一母卡下的已登记变体。
    pub(super) fn bound_tag(&self, key: &str, kind: &str, state: &str) -> AppResult<String> {
        let bound = self.lookup(key, Some(kind))?.ok_or_else(|| missing(key))?;
        if self.drafts.contains(&bound.name) {
            return Err(missing(key));
        }
        if state.is_empty()
            || bound
                .name
                .rsplit_once('·')
                .is_some_and(|(_, st)| st.trim() == state)
        {
            return Ok(bound.tag());
        }
        let full = format!("{}·{state}", bound.name);
        let variant = self
            .lookup(&full, Some(kind))?
            .filter(|c| self.variant_parents.get(&c.tag()) == Some(&bound.id) && c.name == full);
        variant.map(Card::tag).ok_or_else(|| {
            AppError::invalid(format!(
                "绑定「{}」与指定状态「{state}」不符，请选择已登记的对应状态卡",
                bound.name
            ))
        })
    }

    /// 用户指定的素材优先于自动选材。
    pub(super) fn explicit(&mut self, s: &Shot, key: &str, styled: &mut Value) -> AppResult<String> {
        let group = self.core_tags.get(key);
        if group.is_some_and(|g| g.len() > 1) {
            return Err(AppError::invalid(format!(
                "「{key}」有多种状态，素材 ID 不能只填共享键"
            )));
        }
        if let Some(card) = self.lookup(key, None)? {
            return Ok(card.tag());
        }
        if let Some(t) = group.and_then(|g| g.values().next()) {
            return Ok(t.clone());
        }
        legacy::declared(s, key, self, styled)
    }

    fn selected(&self, selected: &ResolvedVisualRef<'_>, p: &mut FramePlan) -> AppResult<()> {
        use ResolvedVisualRef::*;
        match selected {
            ExactCore {
                asset,
                core_index,
                required,
            }
            | BaseCardWithDynamicState {
                asset,
                core_index,
                required,
                ..
            } => {
                let key = asset.asset_key.trim();
                let tag = self
                    .core_tags
                    .get(key)
                    .and_then(|g| g.get(core_index))
                    .ok_or_else(|| missing(key))?;
                if let BaseCardWithDynamicState { dynamic_state, .. } = selected {
                    // 项目库若已有多态定妆，不能把未登记的变体默认为普通动作。
                    if self.variant_parents.contains_key(tag) {
                        return Err(AppError::invalid(format!(
                            "「{key}」在定妆库已有多个形态，请明确「{dynamic_state}」所用的卡，或把动作移到画面描述"
                        )));
                    }
                    p.describe(&format!("{}（{}）", asset.name.trim(), dynamic_state));
                }
                p.add(tag, *required);
            }
            DirectDramaToken {
                token,
                requested_state,
                required,
            } => {
                let card = self.lookup(token, None)?.ok_or_else(|| missing(token))?;
                if let Some(st) = requested_state {
                    if card.name.rsplit_once('·').map(|(_, v)| v.trim()) != Some(st.as_str()) {
                        return Err(AppError::invalid(format!(
                            "指定引用「{token}」与状态「{st}」不符，请核对完整资产标签"
                        )));
                    }
                }
                p.add(&card.tag(), *required);
            }
            Unresolved(err) => return Err(AppError::invalid(err.message.clone())),
        }
        Ok(())
    }

    /// 未在核心卡登记的引用仅能按完整名称解析项目资产或本镜场记。
    pub(super) fn bind(
        &mut self,
        shot: &Shot,
        resolution: &ResolvedVisualRef<'_>,
        required: bool,
        styled: &mut Value,
        p: &mut FramePlan,
    ) -> AppResult<()> {
        // 旧稿可能只有场记名称或项目资产 ID，只接受精确命中，不按母卡猜状态。
        if let ResolvedVisualRef::Unresolved(err) = resolution {
            if err.kind == VisualRefErrorKind::NotDeclaredInCoreAssets {
                let k = &err.raw_key;
                let key = err
                    .requested_state
                    .as_ref()
                    .map_or_else(|| k.clone(), |st| format!("{k}·{st}"));
                let tag = if let Some(c) = self.lookup(&key, None)? {
                    c.tag()
                } else {
                    legacy::declared(shot, &key, self, styled)?
                };
                p.add(&tag, required);
                return Ok(());
            }
        }
        self.selected(resolution, p)
    }
}
