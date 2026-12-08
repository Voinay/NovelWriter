//! 场景空间锚定（Spatial Anchoring）导出注入器。
//!
//! 跨题材通用规则：
//! 1. 仅将显式锚定到某场景的「固定器物角色（`is_object_speaker: true`）」与
//!    「大型固定布景道具（`placement: "scene_fixture"`）」注入对应场景母版与反打提示词；
//! 2. 活人/动物与随身便携道具（`placement: "portable"`）绝不写入空场场景母版；
//! 3. 单场景硬上限 `MAX_ANCHORS_PER_SCENE = 4`，避免生图参考图过多导致材质串图；
//! 4. 普通小说若无任何锚定资产，保持零改动透传。

use serde_json::Value;
use std::collections::HashMap;

/// 单个场景母版最多注入的 `@drama` 固定锚定物数量。
pub const MAX_ANCHORS_PER_SCENE: usize = 4;

/// 单个「同景变化」/「同人换装」节点最多注入的显式勾选道具 `@drama` 数量（含母图共 <= 5 张参考图）。
pub const MAX_VARIANT_PROPS_PER_SCENE: usize = 4;

fn resolve_explicit_variant_props(styled: &Value, var: &Value) -> Vec<(String, String)> {
    let mut props: Vec<(String, String)> = styled
        .get("prop_sheets")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|p| {
                    let id = p.get("asset_id").and_then(Value::as_str)?.trim();
                    let name = p.get("name").and_then(Value::as_str)?.trim();
                    (!id.is_empty() && !name.is_empty()).then(|| (id.to_string(), name.to_string()))
                })
                .collect()
        })
        .unwrap_or_default();
    props.sort_by(|a, b| b.1.chars().count().cmp(&a.1.chars().count()));

    let mut selected: Vec<(String, String)> = Vec::new();
    if let Some(ids) = var.get("referenced_prop_ids").and_then(Value::as_array) {
        for raw_id in ids {
            if selected.len() >= MAX_VARIANT_PROPS_PER_SCENE {
                break;
            }
            let Some(pid) = raw_id.as_str().map(str::trim).filter(|s| !s.is_empty()) else { continue };
            if selected.iter().any(|(id, _)| id == pid) {
                continue;
            }
            if let Some((_, pname)) = props.iter().find(|(id, _)| id == pid) {
                selected.push((pid.to_string(), pname.to_string()));
            }
        }
    }
    selected
}

fn inject_prop_mentions_into_body(vprompt: &str, selected: &[(String, String)]) -> (String, Vec<String>) {
    let mut body = vprompt.to_string();
    let mut header_extras: Vec<String> = Vec::new();
    for (pid, pname) in selected {
        let token = format!("@drama{{{pid}:{pname}}}");
        if body.contains(&format!("@drama{{{pid}:")) {
            continue;
        }
        if let Some(pos) = find_outside_drama_mention(&body, pname) {
            body.replace_range(pos..pos + pname.len(), &token);
        } else {
            header_extras.push(token);
        }
    }
    (body, header_extras)
}

/// 在不破坏已有 `@drama{...}` 胶囊的前提下，查找第一个独立出现的 `needle` 字节偏移。
fn find_outside_drama_mention(text: &str, needle: &str) -> Option<usize> {
    if needle.is_empty() {
        return None;
    }
    let mut scan = 0usize;
    while scan < text.len() {
        let Some(rel) = text[scan..].find(needle) else {
            return None;
        };
        let pos = scan + rel;
        let in_mention = match text[..pos].rfind("@drama{") {
            Some(open) => text[open..pos].find('}').is_none(),
            None => false,
        };
        if !in_mention {
            return Some(pos);
        }
        scan = pos + needle.len();
    }
    None
}

/// 构造「同景变化」节点提示词：采用纯正向 2×2 满铺版式约束（避免否定触发词引发底栏拼贴），
/// 仅在变体显式勾选 `referenced_prop_ids` 时才注入对应 `@drama{prop_id:道具名}` 参考。
pub fn build_scene_variant_prompt(
    styled: &Value,
    sid: &str,
    sname: &str,
    tod_tag: &str,
    label: &str,
    var: &Value,
    vprompt: &str,
) -> String {
    let selected = resolve_explicit_variant_props(styled, var);
    let (body, header_extras) = inject_prop_mentions_into_body(vprompt, &selected);
    let extra_block = if header_extras.is_empty() {
        String::new()
    } else {
        format!("；本状态新增道具参考：{}", header_extras.join("、"))
    };
    let prop_hint = if selected.is_empty() {
        ""
    } else {
        "；将所引用道具仅提取主体外观按真实透视自然融入房间实景中"
    };
    format!(
        "整幅16:9画布严格仅由2行×2列共4个等大实景房间格子满铺（左上顶视、右上轴测、左下主立面、右下反打立面，全图仅有4个场景格，画布底边直接为第2行两格的房间画面），继承@drama{{{sid}:{sname}}}的建筑户型、墙体、门窗与地砖结构；四个视图必须全部同步执行以下状态变化（含灯光、时间及陈设增删/搬空，绝不可只改其中一格），严禁出现活人或动物{prop_hint}{extra_block}。目标状态{tod_tag}（{label}）：{body}"
    )
}

/// 构造「同人换装」节点提示词：纯正向 4:5 上二下三 5 格满铺约束，仅在显式勾选 `referenced_prop_ids` 时注入道具胶囊。
pub fn build_outfit_variant_prompt(
    styled: &Value,
    cid: &str,
    name: &str,
    label: &str,
    var: &Value,
    vprompt: &str,
) -> String {
    let selected = resolve_explicit_variant_props(styled, var);
    let (body, header_extras) = inject_prop_mentions_into_body(vprompt, &selected);
    let extra_block = if header_extras.is_empty() {
        String::new()
    } else {
        format!("；本造型穿戴/手持道具参考：{}", header_extras.join("、"))
    };
    let prop_hint = if selected.is_empty() {
        ""
    } else {
        "；将所引用道具仅提取主体外观自然穿戴或手持于人物身上"
    };
    format!(
        "整幅4:5竖版画布严格仅由上二下三共5个独立人物格满铺（上排2格正/侧头肩特写，下排3格颈以下正/侧/背全身图，全图仅有这5个格子），继承@drama{{{cid}:{name}}}的五官骨相与发型100%一致，仅更换造型服装（{label}）{prop_hint}{extra_block}：{body}"
    )
}

/// 按 `scene_id` 收集所有显式锚定到该场景的 `(asset_id, name)` 列表（已去重并限制上限）。
pub fn collect_scene_anchors(styled: &Value) -> HashMap<String, Vec<(String, String)>> {
    let mut map: HashMap<String, Vec<(String, String)>> = HashMap::new();
    let mut push_anchor = |sid: &str, aid: &str, name: &str| {
        let entry = map.entry(sid.to_string()).or_default();
        if entry.len() < MAX_ANCHORS_PER_SCENE && !entry.iter().any(|(id, _)| id == aid) {
            entry.push((aid.to_string(), name.to_string()));
        }
    };

    if let Some(chars) = styled.get("character_sheets").and_then(Value::as_array) {
        for ch in chars {
            if ch.get("is_object_speaker").and_then(Value::as_bool) != Some(true) {
                continue;
            }
            let Some(sid) = ch.get("anchored_scene_id").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) else {
                continue;
            };
            let Some(aid) = ch.get("asset_id").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) else {
                continue;
            };
            let name = ch.get("name").and_then(Value::as_str).unwrap_or("器物").trim();
            push_anchor(sid, aid, name);
        }
    }

    if let Some(props) = styled.get("prop_sheets").and_then(Value::as_array) {
        for pr in props {
            if pr.get("placement").and_then(Value::as_str) != Some("scene_fixture") {
                continue;
            }
            let Some(sid) = pr.get("anchored_scene_id").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) else {
                continue;
            };
            let Some(aid) = pr.get("asset_id").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) else {
                continue;
            };
            let name = pr.get("name").and_then(Value::as_str).unwrap_or("道具").trim();
            push_anchor(sid, aid, name);
        }
    }

    map
}

/// 若该场景存在固定锚定物，在提示词前部自动附加标准 `@drama{id:name}` 胶囊引用（无锚定则原样透传）。
pub fn apply_scene_anchor_mentions(prompt: &str, anchors: Option<&Vec<(String, String)>>) -> String {
    let Some(list) = anchors.filter(|a| !a.is_empty()) else {
        return prompt.to_string();
    };
    let missing: Vec<String> = list
        .iter()
        .filter(|(aid, _)| !prompt.contains(&format!("@drama{{{aid}:")))
        .map(|(aid, name)| format!("@drama{{{aid}:{name}}}"))
        .collect();
    if missing.is_empty() {
        return prompt.to_string();
    }
    format!(
        "【场景内固定器物/大件陈设锚点（请严格对齐以下已定妆造型与材质，仅禁活人与动物）】{}。\n{}",
        missing.join("、"),
        prompt
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_scene_anchors_zero_op_for_normal_novels_and_strict_filtering() {
        let styled = json!({
            "character_sheets": [
                { "asset_id": "char-001", "name": "主角", "is_object_speaker": false, "anchored_scene_id": "scene-001" },
                { "asset_id": "char-003", "name": "座钟", "is_object_speaker": true, "anchored_scene_id": "scene-001" },
                { "asset_id": "char-007", "name": "藤椅", "is_object_speaker": true, "anchored_scene_id": "scene-001" },
                { "asset_id": "char-008", "name": "沙发", "is_object_speaker": true, "anchored_scene_id": "scene-001" }
            ],
            "prop_sheets": [
                { "asset_id": "prop-001", "name": "保温杯", "placement": "portable", "anchored_scene_id": "scene-001" },
                { "asset_id": "prop-007", "name": "收废品三轮车", "placement": "scene_fixture", "anchored_scene_id": "scene-003" },
                { "asset_id": "prop-008", "name": "立柜", "placement": "scene_fixture", "anchored_scene_id": "scene-001" },
                { "asset_id": "prop-009", "name": "第5件超出上限", "placement": "scene_fixture", "anchored_scene_id": "scene-001" }
            ]
        });
        let map = collect_scene_anchors(&styled);
        assert_eq!(map["scene-001"].len(), 4);
        assert!(!map["scene-001"].iter().any(|(id, _)| id == "char-001" || id == "prop-001"));
        assert_eq!(map["scene-003"], vec![("prop-007".to_string(), "收废品三轮车".to_string())]);
        assert!(!map.contains_key("scene-002"));

        // 无锚定场景原样透传
        assert_eq!(apply_scene_anchor_mentions("原始空场提示词", map.get("scene-002")), "原始空场提示词");
        // 有锚定场景自动注入 @drama 且去重
        let out = apply_scene_anchor_mentions("客厅四视图", map.get("scene-001"));
        assert!(out.contains("@drama{char-003:座钟}"));
        assert!(out.contains("@drama{prop-008:立柜}"));
        assert!(!out.contains("prop-009"));
        // 已包含的不再重复叠加
        assert_eq!(apply_scene_anchor_mentions(&out, map.get("scene-001")), out);
    }

    #[test]
    fn test_scene_variant_prompt_uses_positive_2x2_and_opt_in_props_only() {
        let styled = json!({
            "prop_sheets": [
                { "asset_id": "prop-001", "name": "超大号保温杯" },
                { "asset_id": "prop-002", "name": "黄色警示胶带" },
                { "asset_id": "prop-015", "name": "睡袋" }
            ]
        });

        // 1. 未显式勾选道具时，不自动塞入灰底道具图，且采用纯正向 2×2 满铺约束（无反向触发词）
        let var_default = json!({ "variant_name": "入夜胶带布防态" });
        let p_def = build_scene_variant_prompt(
            &styled,
            "scene-001",
            "凶宅客厅",
            "（深夜）",
            "入夜胶带布防态",
            &var_default,
            "仅在入户门框叠加三层黄色警示胶带围挡，沙发前地毯铺开深色薄睡袋。",
        );
        assert!(p_def.contains("@drama{scene-001:凶宅客厅}"));
        assert!(p_def.contains("整幅16:9画布严格仅由2行×2列共4个等大实景房间格子满铺"));
        assert!(p_def.contains("四个视图必须全部同步"));
        assert!(!p_def.contains("@drama{prop-"));
        assert!(!p_def.contains("灰底道具图"));
        assert!(!p_def.contains("产品特写格"));
        assert!(!p_def.contains("核心陈设不变"));

        // 2. 用户显式勾选道具且正文含全名时，原地替换为 @drama 胶囊，并附加正向融入说明
        let var_opt_in = json!({
            "variant_name": "入夜胶带布防态",
            "referenced_prop_ids": ["prop-002", "prop-015"]
        });
        let p_opt = build_scene_variant_prompt(
            &styled,
            "scene-001",
            "凶宅客厅",
            "（深夜）",
            "入夜胶带布防态",
            &var_opt_in,
            "仅在入户门框叠加三层黄色警示胶带围挡，沙发前地毯铺开深色薄睡袋。",
        );
        assert!(p_opt.contains("三层@drama{prop-002:黄色警示胶带}围挡"));
        assert!(p_opt.contains("深色薄@drama{prop-015:睡袋}"));
        assert!(p_opt.contains("仅提取主体外观按真实透视自然融入房间实景中"));
        assert!(!p_opt.contains("灰底道具图"));

        // 3. 显式勾选了正文未直呼全名的道具时，自动补在头部参考区
        let var_explicit = json!({
            "variant_name": "茶歇态",
            "referenced_prop_ids": ["prop-001"]
        });
        let p_exp = build_scene_variant_prompt(
            &styled,
            "scene-001",
            "凶宅客厅",
            "（午后）",
            "茶歇态",
            &var_explicit,
            "茶几上放着装满热茶的杯子。",
        );
        assert!(p_exp.contains("本状态新增道具参考：@drama{prop-001:超大号保温杯}"));

        // 4. 同人换装支持按需显式绑定穿戴/手持道具（默认不自动塞入，勾选后原地替换或头部补齐）
        let ov_plain = json!({ "variant_name": "试睡全副武装" });
        let p_ov_plain = build_outfit_variant_prompt(
            &styled,
            "char-001",
            "陆拾",
            "试睡全副武装",
            &ov_plain,
            "冲锋衣外加黄色警示胶带斜挎，怀抱保温杯。",
        );
        assert!(p_ov_plain.contains("上二下三共5个独立人物格满铺"));
        assert!(p_ov_plain.contains("@drama{char-001:陆拾}"));
        assert!(!p_ov_plain.contains("@drama{prop-"));

        let ov_opt = json!({
            "variant_name": "试睡全副武装",
            "referenced_prop_ids": ["prop-002", "prop-001"]
        });
        let p_ov_opt = build_outfit_variant_prompt(
            &styled,
            "char-001",
            "陆拾",
            "试睡全副武装",
            &ov_opt,
            "冲锋衣外加黄色警示胶带斜挎，怀抱保温杯。",
        );
        assert!(p_ov_opt.contains("外加@drama{prop-002:黄色警示胶带}斜挎"));
        assert!(p_ov_opt.contains("本造型穿戴/手持道具参考：@drama{prop-001:超大号保温杯}"));
        assert!(p_ov_opt.contains("自然穿戴或手持于人物身上"));
    }
}
