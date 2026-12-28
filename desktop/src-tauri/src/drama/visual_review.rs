//! 在现有模型阶段传递本章的画面目标和真实可引用的资产，禁止猜测变体序号。
use serde_json::Value;
mod chapter;
pub(super) use chapter::{chapter_tokens, director_variants, writer_tokens};

/// 按章号提取美术锚点。既有明确的单画风选择时不擅自改变项目模式。
pub(super) fn chapter_direction(number: u32, bible: &Value, assets: &Value) -> String {
    direction(number, bible, assets, true)
}

/// 剧本先行的编剧只拿风格与转换条件，候选卡等剧本锁定后按原 ID 提供。
pub(super) fn direction(number: u32, bible: &Value, assets: &Value, list: bool) -> String {
    let moment = bible["chapters_plan"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|chapter| chapter["chapter_num"].as_u64() == Some(number as u64))
        .and_then(|chapter| chapter["signature_visual_moment"].as_str())
        .unwrap_or("")
        .trim();
    let mode = assets["visual_style_mode"].as_str().unwrap_or("").trim();
    if moment.is_empty() && mode != "hybrid" {
        return String::new();
    }
    let mut note = format!(
        "\n【本章标志画面】{}。仅在对应剧情发生时落实，勿在每批重复演出。",
        moment.chars().take(320).collect::<String>()
    );
    if !mode.is_empty() && mode != "hybrid" {
        note.push_str("遵守项目单画风设定，保留动作与视觉动机。");
        return note;
    }
    if mode == "hybrid" {
        let trigger = assets["style_switch_trigger"]
            .as_str()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or("按本章实际变身节点");
        let alt = assets["alt_visual_style"].as_str().unwrap_or_default();
        note.push_str(&format!(
            "项目双画风，触发条件为{trigger}，第二画风为{alt}。"
        ));
    }
    let mut variants: Vec<_> = super::shotlist_postprocess::collect_visual_asset_tokens(assets)
        .into_iter()
        .filter(|s| s.contains("__outfit-"))
        .collect();
    variants.sort_by_key(|s| {
        !s.split_once(':')
            .and_then(|(_, name)| name.split('·').next())
            .is_some_and(|n| moment.contains(n))
    });
    variants.truncate(8);
    note.push_str("若明确要求形态或画风变化，正文写清触发、持续范围与恢复，区分全景风格和角色换形。按阶段使用已有匹配变体，避免同人双挂。资产缺失须报告，不能仅用光效替代指定风格。");
    if list && !variants.is_empty() {
        note.push_str(&format!("形态候选（按需）{}。", variants.join("、")));
    }
    note
}

/// 在终审前复用最终验收口径提供可写回的引用。只检查副本，禁止机械补图或猜测未知装备。
pub(super) fn binding_gaps(ep: &Value, assets: &Value) -> String {
    use std::collections::{BTreeMap, BTreeSet};
    let tokens = super::shotlist_postprocess::collect_visual_asset_tokens(assets);
    let mut gaps: BTreeMap<usize, BTreeSet<&str>> = BTreeMap::new();
    let mut add = |n: usize, id: &str| {
        let key = format!("@drama{{{id}:");
        if let Some(token) = tokens.iter().find(|s| s.starts_with(&key)) {
            gaps.entry(n).or_default().insert(token);
        }
    };
    for (i, block) in ep["video_15s_blocks"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        let mut copy = serde_json::json!({"row_id":block["row_id"],"gear_states":block["gear_states"],"referenced_assets":block["referenced_assets"]});
        for issue in super::asset_gear_policy::resolve_and_validate_block_gear(&mut copy, assets) {
            if issue["kind"] == "missing_active_gear_ref" {
                if let Some(id) = issue["prop_id"].as_str() {
                    add(i + 1, id);
                }
            }
        }
    }
    let plot = super::plot_fidelity::verify_plot_fidelity(ep, assets);
    for issue in plot["issues"].as_array().into_iter().flatten() {
        if let (Some(n), Some(id)) = (
            issue["block_index"].as_u64(),
            issue["missing_entity_id"].as_str(),
        ) {
            add(n as usize, id);
        }
    }
    if gaps.is_empty() {
        return String::new();
    }
    format!("\n【逐镜缺失引用候选】{}。按镜号核对，在画装备和必要角色同步补主体定义、正文指代与引用，匹配当前形态。仅真实画外者可按规则标明。不要挤掉必要参考。",serde_json::json!(gaps))
}

/// 根据本批视觉引用取回身份，覆盖无对白角色以及带自定义 ID 的换装。
pub(super) fn cast_hint(batch: &[Value], assets: &Value) -> String {
    let ids: std::collections::HashSet<_> = batch
        .iter()
        .flat_map(|b| b["referenced_assets"].as_array().into_iter().flatten())
        .filter_map(Value::as_str)
        .filter_map(|s| {
            s.trim()
                .trim_start_matches("@drama{")
                .split([':', '#', '}'])
                .next()
        })
        .filter(|id| !id.is_empty())
        .collect();
    let mut rows = Vec::new();
    for card in assets["character_sheets"].as_array().into_iter().flatten() {
        let Some(id) = card["asset_id"].as_str().filter(|id| !id.is_empty()) else {
            continue;
        };
        let referenced = ids.contains(id)
            || ids.iter().any(|key| {
                key.strip_prefix(id)
                    .is_some_and(|s| s.starts_with("__outfit-"))
            })
            || card["outfit_variants"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|v| v["asset_id"].as_str().is_some_and(|key| ids.contains(key)));
        if referenced {
            if let Some(label) = card["gender_age"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                rows.push(format!(
                    "{}({id}) {}",
                    card["name"].as_str().unwrap_or(""),
                    label
                ));
            }
        }
    }
    if rows.is_empty() {
        return String::new();
    }
    format!(
        "【本批角色身份，仅供消歧】{}。按角色卡和原文核对各形态的代词，身份不明时用主体编号。\n",
        rows.join("、")
    )
}

#[cfg(test)]
#[test]
fn batch_gets_gender_for_non_speaking_and_variant_characters() {
    let cards = serde_json::json!({"character_sheets":[
        {"asset_id":"char-007","name":"船长","gender_age":"42岁女性"},
        {"asset_id":"char-003","name":"旅客","gender_age":"20岁男性"}]});
    let item = serde_json::json!({"referenced_assets":["@drama{char-007__outfit-02:船长·雨衣}"]});
    let hint = cast_hint(&[item], &cards);
    assert!(hint.contains("船长") && hint.contains("42岁女性") && !hint.contains("旅客"));
}

/// 只展示本章人物的少量换装事实，让选图同时考虑变体附带的事件痕迹。
pub(super) fn outfit_evidence(
    chapter_text: &str,
    roster: Option<&Value>,
    assets: &Value,
) -> String {
    describe(chapter_text, roster, assets, None)
}

fn describe(
    chapter_text: &str,
    roster: Option<&Value>,
    assets: &Value,
    allow: Option<&[String]>,
) -> String {
    let names = roster.and_then(|v| v["present_character_names"].as_array());
    let mut rows = Vec::new();
    for c in assets["character_sheets"].as_array().into_iter().flatten() {
        let Some(id) = c["asset_id"].as_str().filter(|id| !id.is_empty()) else {
            continue;
        };
        let Some(name) = c["name"].as_str().filter(|s| !s.is_empty()) else {
            continue;
        };
        if !chapter_text.contains(name) && !names.is_some_and(|a| a.iter().any(|n| n == name)) {
            continue;
        }
        for (i, v) in c["outfit_variants"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            if rows.len() >= 8 {
                break;
            }
            let Some(desc) = v["outfit_prompt"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let fallback = format!("{id}__outfit-{:02}", i + 1);
            let key = v["asset_id"]
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or(&fallback);
            if allow.is_some_and(|ts| !ts.iter().any(|t| token_id(t) == key)) {
                continue;
            }
            rows.push(format!(
                "{name}({key}) {}",
                desc.chars().take(96).collect::<String>()
            ));
        }
    }
    if rows.is_empty() {
        return String::new();
    }
    format!("\n【换装卡状态摘录，仅供选图，不能作为剧情证据】{}。按原文及已发生事件核对附带的伤损、装备和形态，不得只因天气或名称相似提前选用后态。无匹配图时报告差异，不得补写剧情迁就参考。",rows.join("、"))
}

#[cfg(test)]
#[test]
fn outfit_evidence_limits_cast_and_keeps_state_details() {
    let cards = serde_json::json!({"character_sheets":[
        {"asset_id":"char-007","name":"船长","outfit_variants":[{"variant_name":"雨衣","outfit_prompt":"背部撕裂，袖口有血迹"}]},
        {"asset_id":"char-003","name":"旅客","outfit_variants":[{"variant_name":"正装","outfit_prompt":"带奖牌"}]}]});
    let roster = serde_json::json!({"present_character_names":["船长"]});
    let note = outfit_evidence("下雨了。", Some(&roster), &cards);
    assert!(
        note.contains("char-007__outfit-01")
            && note.contains("袖口有血迹")
            && !note.contains("奖牌")
    );
    assert_eq!(note, outfit_evidence("船长进门。", None, &cards));
}

fn token_id(t: &str) -> &str {
    t.trim_start_matches("@drama{")
        .split([':', '}'])
        .next()
        .unwrap_or("")
}

/// 终审与前两阶段共用变体可见性，避免复核时重新引入编剧没见过的伤后造型。
pub(super) fn audit_hint(
    ep: &Value,
    n: u32,
    bible: &Value,
    assets: &Value,
    text: &str,
    roster: Option<&Value>,
) -> String {
    if !super::screenplay::is_supported_version(&ep["director_version"]) {
        return chapter_direction(n, bible, assets) + &outfit_evidence(text, roster, assets);
    }
    let tokens = chapter_tokens(
        super::shotlist_postprocess::collect_visual_asset_tokens(assets),
        assets,
        text,
        true,
    );
    direction(n, bible, assets, false) + &describe(text, roster, assets, Some(&tokens))
}
