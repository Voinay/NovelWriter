//! `nw-styled-assets/2.0` 角色/场景/道具造型定妆提示词工厂与可视化编辑持久化。
//!
//! 职责：
//! 1. 提供标准 `4:5` 上二下三人物卡、`16:9` 四视图场景卡、`1:1` `#808080` 独立原子化道具卡构造器；
//! 2. 供「单章场记 Agent（`drama::archivist`）」与整剧编译共用，确保所有资产严禁合并打包、尺寸清晰。

use serde_json::{json, Value};
use std::path::Path;

use crate::drama::asset_dedup::{
    outfit_duplicates_default, prop_names_match, record_prop_alias, should_admit_prop,
    variant_names_overlap, MAX_INITIAL_HERO_PROPS, MAX_PROP_STATE_VARIANTS,
};
use crate::drama::normalizer::sanitize_scene_parent_links;
use crate::novel::detail::{get_project_detail, ProjectDetail};
use crate::novel::llm::LLMClient;
use crate::novel::presets::CreationProfile;
use crate::novel::storage::{atomic_write_json, utc_now_iso};
use crate::response::AppResult;
use crate::security::path_policy::resolve_project_dir;

const CHARACTER_4X5_HEADER: &str = "生成一张4:5竖版人物设定图，严格采用上二下三的两排布局，共五个独立视图。上排占画面高度45%（左右两格等宽）：左格为正面面部与头肩特写，右格为严格90度正侧面面部与头肩特写；整张图恰好只有上排这两个可见头部。下排占画面高度55%（左中右三列等宽）：依次为正面、严格90度正侧面、背面身体图，统一从颈根裁切至脚底（neck-down body crops），下排三格画框外零头部，中性灰无缝摄影棚背景，无文字水印。";
const REALMAN_CHAR_TEXTURE: &str = "\n质感约束：保留真实皮肤毛孔、眼下微细纹、自然碎发、衣物织物褶皱与轻度磨损痕迹，柔和自然影棚光，严禁磨皮塑胶感与过度网红打光。";
const REALMAN_OBJECT_TEXTURE: &str = "质感约束：保留真实材质包浆、细微划痕、接缝与环境落灰，拒绝崭新塑料CG渲染感。";
const REALMAN_SCENE_TEXTURE: &str = "质感约束：保留真实建筑墙面旧痕、地面磨损、器物落灰与自然光衰减过渡，拒绝洁净样板间CG感。";
const REALMAN_PROP_TEXTURE: &str = "质感约束：保留真实材质纹理、轻微使用磨损、边角划痕与自然包浆反光，拒绝崭新塑胶渲染感。";

/// 判断视觉风格是否属于非实拍风格化题材（动漫/二次元/水墨/手绘/卡通等），避免强加真人毛孔约束。
pub fn is_stylized_non_live_action(v_style: &str) -> bool {
    let lower = v_style.to_ascii_lowercase();
    let cn_terms = ["动漫", "二次元", "番剧", "日漫", "国漫", "卡通", "像素", "水墨", "手绘", "赛璐璐", "粘土", "绘本", "漫画", "皮克斯", "动画", "羊毛毡", "毛毡", "毛绒", "手办", "定格"];
    let en_terms = ["2d", "anime", "cartoon", "cel-shad", "pixel", "watercolor", "ink wash", "felt", "plush", "stop-motion"];
    cn_terms.iter().any(|k| v_style.contains(k)) || en_terms.iter().any(|k| lower.contains(k))
}

/// 判断道具是否需要 `#808080` 纯中性中灰背景以保留透明/反光/浅色轮廓。
pub fn needs_gray_808080(name: &str, desc: &str) -> bool {
    let terms = ["玻璃", "透明", "水晶", "冰", "水", "罐", "瓶", "玉", "白瓷", "夜明珠", "发光", "荧光", "镜", "银", "纸", "幡"];
    let blob = format!("{name} {desc}");
    terms.iter().any(|k| blob.contains(k))
}

/// 判断道具是否属于手持武器/法器类。
pub fn detect_weapon(name: &str, desc: &str) -> bool {
    let terms = ["剑", "刀", "尺", "印", "唢呐", "罗盘", "枪", "棍", "锤", "匕首", "弓", "弩", "符", "法器", "钉"];
    let blob = format!("{name} {desc}");
    terms.iter().any(|k| blob.contains(k))
}

/// 生成标准 `4:5` 角色设定卡 JSON（强制注入性别年龄、骨相锚点与独立单人定妆半身照 `portrait_ref_prompt`）。
pub fn build_character_card(asset_id: &str, raw: &Value, v_style: &str) -> Value {
    let name = raw.get("name").and_then(Value::as_str).unwrap_or("角色");
    let role = raw.get("role").and_then(Value::as_str).unwrap_or("");
    let gender_age = raw.get("gender_age").and_then(Value::as_str).unwrap_or("").trim();
    let app = raw.get("appearance").or_else(|| raw.get("vivid_traits")).and_then(Value::as_str).unwrap_or("").trim();
    let anchors = raw.get("signature_anchors").and_then(Value::as_str).unwrap_or("").trim();
    let ward = raw.get("wardrobe_default").and_then(Value::as_str).filter(|s| !s.trim().is_empty()).unwrap_or("贴合角色身份的日常实穿常服");
    let is_obj = raw.get("is_object_speaker").and_then(Value::as_bool).unwrap_or(false);
    let anchored = if is_obj { raw.get("anchored_scene_id").and_then(Value::as_str).unwrap_or("").trim() } else { "" };
    let live = !is_stylized_non_live_action(v_style);
    let identity_head = if gender_age.is_empty() { name.to_string() } else { format!("{name}（{gender_age}）") };
    let anchor_seg = if anchors.is_empty() { String::new() } else { format!("固定防变脸锚点：{anchors}。") };
    let (prompt, portrait_prompt) = if is_obj {
        let tex = if live { REALMAN_OBJECT_TEXTURE } else { "" };
        let p = format!("生成一张4:5器物/草木异形角色多角度设定图（#808080中性灰摄影棚背景，正/侧/背与局部微距特写，严禁画成人类身体）：视觉风格：{v_style}。本体特征：{name}，{app}。{anchor_seg}{tex}");
        (p.clone(), p)
    } else {
        let tex = if live { REALMAN_CHAR_TEXTURE } else { "" };
        let gear = crate::drama::asset_gear_policy::character_gear_decoupling_note(raw);
        let p = format!("{CHARACTER_4X5_HEADER}\n视觉风格：{v_style}。\n人物身份、性别年龄与骨相特征：{identity_head}，{app}。{anchor_seg}\n默认锁定常服（五格完全一致）：{ward}。{gear}{tex}");
        let single = format!("生成一张3:4单人正面半身定妆照（纯中性灰无缝影棚背景、柔和均匀影棚平光、无强阴影、无拼贴分格、无文字水印），专供视频模型锁定五官与服装。视觉风格：{v_style}。人物：{identity_head}，{app}。{anchor_seg}服装：{ward}。{gear}{tex}");
        (p, single)
    };
    let mut card = json!({
        "asset_id": asset_id, "name": name, "aliases": raw.get("aliases").cloned().unwrap_or_else(|| json!([])),
        "role": role, "gender_age": gender_age, "is_object_speaker": is_obj, "appearance": app, "signature_anchors": anchors,
        "wardrobe_default": ward, "aspect_ratio": "4:5", "primary_sheet_prompt": prompt, "portrait_ref_prompt": portrait_prompt,
        "outfit_variants": raw.get("outfit_variants").cloned().unwrap_or_else(|| json!([])),
        "weapon_ids": raw.get("weapon_ids").cloned().unwrap_or_else(|| json!([]))
    });
    if !anchored.is_empty() { card["anchored_scene_id"] = json!(anchored); }
    card
}

/// 生成场景卡 JSON：`16:9` 四视图供空间规划，`plate_aspect_ratio`（默认 `9:16` 竖屏）单幅满画幅主景母版与反打空镜供视频模型直参。
pub fn build_scene_card(asset_id: &str, raw: &Value, v_style: &str) -> Value {
    let name = raw.get("name").and_then(Value::as_str).unwrap_or("场景");
    let pt = raw.get("place_type").and_then(Value::as_str).unwrap_or("内景");
    let tod = raw.get("time_of_day").and_then(Value::as_str).unwrap_or("夜晚");
    let notes = raw.get("spatial_notes").and_then(Value::as_str).unwrap_or("");
    let light = raw.get("lighting_anchor").and_then(Value::as_str).unwrap_or("").trim();
    let plate_ar = raw.get("plate_aspect_ratio").and_then(Value::as_str).filter(|s| !s.trim().is_empty()).unwrap_or("9:16");
    let light_seg = if light.is_empty() { String::new() } else { format!("主光与色温锚点：{light}。") };
    let tex = if !is_stylized_non_live_action(v_style) { REALMAN_SCENE_TEXTURE } else { "" };
    let mut card = json!({
        "asset_id": asset_id, "name": name, "place_type": pt, "time_of_day": tod,
        "spatial_notes": notes, "lighting_anchor": light, "aspect_ratio": "16:9", "plate_aspect_ratio": plate_ar,
        "master_plate_prompt": format!(
            "生成一张{plate_ar}单幅满画幅电影全景空场主景母版图（非拼贴、非四宫格、严格保持真实建筑物理比例与透视、严禁出现任何人物/路人/动物/文字水印），广角建立机位展示完整空间纵深、地平线与固定参照物方位。风格：{v_style}。场景：{name}（{pt}·{tod}）。空间结构与尺度：{notes}。{light_seg}{tex}"
        ),
        "four_view_prompt": format!(
            "生成一张16:9四宫格空场场景母版设定图（严禁出现任何人物、主角、路人、群演、随机车辆或动物），左上顶视平面图、右上45度轴测俯视、左下主机位正交立面、右下180度反打立面；四视图严格保持门窗家具、空间内外侧别与主光源方向一致。风格：{v_style}。场景：{name}（{pt}·{tod}）。空间陈设锚点：{notes}。{light_seg}{tex}"
        ),
        "reverse_angle_prompt": format!("{plate_ar}单幅纯空场电影反打参考图（180度反打机位，非拼贴，真实建筑尺度，无人物无路人，门窗家具与主光源方向与母版一致），{name}：{notes}。{light_seg}风格：{v_style}。{tex}"),
        "reverse_angle_optional": true,
        "state_variants": raw.get("state_variants").cloned().unwrap_or_else(|| json!([]))
    });
    if let Some(pid) = raw.get("parent_scene_id").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty() && *s != asset_id) {
        let rel = if raw.get("parent_scene_relation").and_then(Value::as_str) == Some("sub_area") { "sub_area" } else { "adjacent" };
        card["parent_scene_id"] = json!(pid);
        card["parent_scene_relation"] = json!(rel);
    }
    card
}

/// 生成单件独立原子化 `1:1` 道具卡 JSON（严禁把多件物品合并在一张卡）。
pub fn build_prop_card(asset_id: &str, raw: &Value, v_style: &str) -> Value {
    let name = raw.get("name").and_then(Value::as_str).unwrap_or("道具");
    let desc = raw.get("description").and_then(Value::as_str).unwrap_or("");
    let owner = raw.get("owner_name").and_then(Value::as_str).unwrap_or("");
    let scale = raw.get("scale_cm_note").and_then(Value::as_str).filter(|s| !s.trim().is_empty()).unwrap_or("长/高约 20 厘米，成年人单手可稳固抓握");
    let gray = raw.get("neutral_gray_808080_required").and_then(Value::as_bool).unwrap_or_else(|| needs_gray_808080(name, desc) || true);
    let is_w = raw.get("is_weapon").and_then(Value::as_bool).unwrap_or_else(|| detect_weapon(name, desc));
    let bg = if gray { "#808080 中性中灰无缝摄影棚背景（保留透明折射高光与浅色轮廓，严禁纯白底）" } else { "#E6E6E6 浅中性灰纯净摄影棚背景" };
    let placement = if raw.get("placement").and_then(Value::as_str) == Some("scene_fixture") { "scene_fixture" } else { "portable" };
    let anchored = if placement == "scene_fixture" { raw.get("anchored_scene_id").and_then(Value::as_str).unwrap_or("").trim() } else { "" };
    let prop_tex = if !is_stylized_non_live_action(v_style) { REALMAN_PROP_TEXTURE } else { "" };
    let mut card = json!({
        "asset_id": asset_id, "name": name, "is_weapon": is_w, "placement": placement, "owner_name": owner,
        "neutral_gray_808080_required": gray, "scale_cm_note": scale, "description": desc, "aspect_ratio": "1:1",
        "image_generation_prompt": format!("生成一张1:1单件独立道具设定图（严禁出现人物或合并多件杂物），主视图45度斜侧特写+右侧微距细节。背景：{bg}。风格：{v_style}。单件道具：{name}，{desc}。物理尺寸参照：{scale}。{prop_tex}"),
        "state_variants": raw.get("state_variants").cloned().unwrap_or_else(|| json!([]))
    });
    if raw["is_hero_product"] == true { card["is_hero_product"] = json!(true); }
    if !anchored.is_empty() { card["anchored_scene_id"] = json!(anchored); }
    card
}

/// 解析场景的母场景归属 `(parent_scene_id, parent_scene_relation)`（禁自指，按名称或 ID 匹配）。
pub fn resolve_parent_scene_link(scenes: &[Value], self_id: &str, raw: &Value) -> Option<(String, &'static str)> {
    let rel = if raw.get("parent_scene_relation").and_then(Value::as_str) == Some("sub_area") { "sub_area" } else { "adjacent" };
    if let Some(id) = raw.get("parent_scene_id").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty() && *s != self_id) {
        if scenes.iter().any(|s| s.get("asset_id").and_then(Value::as_str) == Some(id)) { return Some((id.to_string(), rel)); }
    }
    let name = raw.get("parent_scene_name").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())?;
    scenes.iter().find_map(|s| {
        let sid = s.get("asset_id").and_then(Value::as_str)?;
        let sn = s.get("name").and_then(Value::as_str)?.trim();
        (sid != self_id && (sn == name || sn.contains(name) || name.contains(sn))).then(|| (sid.to_string(), rel))
    })
}

/// 将 LLM 输出的 `anchored_scene_name` 按场景名匹配解析为 `anchored_scene_id`。
pub fn resolve_scene_anchor_id(scenes: &[Value], raw: &Value) -> Option<String> {
    if let Some(id) = raw.get("anchored_scene_id").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
        if scenes.iter().any(|s| s.get("asset_id").and_then(Value::as_str) == Some(id)) { return Some(id.to_string()); }
    }
    let name = raw.get("anchored_scene_name").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())?;
    scenes.iter().find_map(|s| {
        let sn = s.get("name").and_then(Value::as_str)?.trim();
        let sid = s.get("asset_id").and_then(Value::as_str)?;
        (sn == name || sn.contains(name) || name.contains(sn)).then(|| sid.to_string())
    })
}

/// 增量合并单章场记产出的「场景变化」与「道具变化」到母资产 `state_variants`。
pub fn merge_scene_and_prop_variants(scene_arr: &mut [Value], prop_arr: &mut [Value], delta: &Value) {
    let matches_name = |existing: &str, target: &str| {
        let (e, t) = (existing.trim(), target.trim());
        !t.is_empty() && (e == t || e.contains(t) || t.contains(e))
    };
    for up in delta.get("scene_state_updates").and_then(Value::as_array).into_iter().flatten() {
        let (nm, v_name, v_prompt, tod) = (
            up.get("name").and_then(Value::as_str).unwrap_or("").trim(),
            up.get("variant_name").and_then(Value::as_str).unwrap_or("").trim(),
            up.get("state_prompt").and_then(Value::as_str).unwrap_or("").trim(),
            up.get("time_of_day").and_then(Value::as_str).unwrap_or("").trim(),
        );
        if nm.is_empty() || v_name.is_empty() || v_prompt.is_empty() { continue; }
        if let Some(sc) = scene_arr.iter_mut().find(|s| matches_name(s.get("name").and_then(Value::as_str).unwrap_or(""), nm)) {
            let mut vars = sc.get("state_variants").and_then(Value::as_array).cloned().unwrap_or_default();
            if !vars.iter().any(|v| variant_names_overlap(v.get("variant_name").and_then(Value::as_str).unwrap_or(""), v_name)) {
                let mut ref_ids: Vec<String> = Vec::new();
                for rn in up.get("referenced_prop_names").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
                    if let Some(pid) = prop_arr.iter().find_map(|p| matches_name(p.get("name").and_then(Value::as_str).unwrap_or(""), rn).then(|| p.get("asset_id").and_then(Value::as_str)).flatten()) {
                        if !ref_ids.iter().any(|id| id == pid) { ref_ids.push(pid.to_string()); }
                    }
                }
                let mut item = json!({ "variant_name": v_name, "time_of_day": tod, "state_prompt": format!("{v_prompt}（须与母场景基础态在建筑结构、损毁或光照上产生显著物理差异，严禁仅调色复用旧图）") });
                if !ref_ids.is_empty() { item["referenced_prop_ids"] = json!(ref_ids); }
                vars.push(item);
                sc["state_variants"] = json!(vars);
            }
        }
    }
    for up in delta.get("prop_state_updates").and_then(Value::as_array).into_iter().flatten() {
        let (nm, v_name, v_prompt, cond) = (
            up.get("name").and_then(Value::as_str).unwrap_or("").trim(),
            up.get("variant_name").and_then(Value::as_str).unwrap_or("").trim(),
            up.get("state_prompt").and_then(Value::as_str).unwrap_or("").trim(),
            up.get("condition").and_then(Value::as_str).unwrap_or("").trim(),
        );
        if nm.is_empty() || v_name.is_empty() || v_prompt.is_empty() { continue; }
        if let Some(pr) = prop_arr.iter_mut().find(|p| {
            let al: Vec<String> = p.get("aliases").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect()).unwrap_or_default();
            prop_names_match(p.get("name").and_then(Value::as_str).unwrap_or(""), &al, nm)
        }) {
            let mut vars = pr.get("state_variants").and_then(Value::as_array).cloned().unwrap_or_default();
            if vars.len() < MAX_PROP_STATE_VARIANTS && !vars.iter().any(|v| variant_names_overlap(v.get("variant_name").and_then(Value::as_str).unwrap_or(""), v_name)) {
                vars.push(json!({ "variant_name": v_name, "condition": cond, "state_prompt": v_prompt }));
                pr["state_variants"] = json!(vars);
            }
        }
    }
}

/// 默认视觉锚点推导。
pub fn default_visual_style(profile: &CreationProfile) -> &'static str {
    if profile.orientation == "ai_visual" {
        "高张力奇观视效电影质感，空间纵深宏大，生物/法器/材质光影细节锐利鲜明"
    } else {
        "实拍35mm胶片质感，自然冷暖主光与柔和不过曝高光，保留真实皮肤毛孔、衣物织物褶皱与器物磨损包浆"
    }
}

/// 从故事圣经构建初始种子视觉设定（后续由单章场记 Agent 逐章无截断增量补全）。
pub async fn compile_styled_assets(
    client: &LLMClient,
    proj_dir: &Path,
    bible: &Value,
    profile: &CreationProfile,
    chapters_digest: &str,
) -> AppResult<Value> {
    let style_hint = default_visual_style(profile);
    let sys = format!(
        "你是资深影视美术总监。请根据故事圣经与章节线索提炼【人物造型(`character_sheets`)】、【常驻场景(`scene_sheets`)】与【核心复用道具(`prop_sheets`，严禁合并多件，总量严格控制在 3～8 件)】。\n\
【人物定妆 8 维硬门禁（严禁缺项导致生错性别/撞脸）】：\n\
- 每位活人角色必须明确填写 `gender_age`（如“31岁女性”“24岁女性”“42岁男性”，**绝不允许留空**）；\n\
- `appearance` 必须写清：脸型骨相、眉眼特征、发型与发色、身高体型比例；\n\
- `signature_anchors` 写 2 处跨镜头防变脸锚点（如“左眼尾小泪痣、银色耳骨夹”或“右眉尾浅疤、左腕燕尾金属扣”）；\n\
- `wardrobe_default` 必须写具体分层服装（外套/内搭/下装/鞋履的具体款式、材质与颜色，主角与反派/搭档颜色明显区分），**严禁写“贴合角色身份的日常实穿常服”等空话**！\n\
【场景空间与布光蓝图铁律】：\n\
- `spatial_notes` 写清固定空间参照物与大致尺度方位（如“双向两车道宽8m、右侧护栏高1.1m、上方龙门桁架距路面6m、左侧为黑海”）；\n\
- `lighting_anchor` 写清本场主光方向、色温、轮廓光颜色与空气介质（雨/雾/反光路面）。\n\
【道具与换装克制铁律】：\n\
- `prop_sheets` 只收录反复出场的武器、标志装备或主线核心信物；其识别特征必须**中景清晰可见**（色块/轮廓/发光纹路，禁依赖2mm隐形划痕）；严禁收录一次性纸张文书与同物异名重复建卡，已入角色表的器物角色不得再建道具卡；\n\
- `outfit_variants` 默认留空 `[]`，仅真正更换截然不同服装或显著战损时建卡；活人 `anchored_scene_name` 留空，有对白或独立行动的器物角色（含可移动者）标 `is_object_speaker: true`；场景母子关系单向无环。\n\
默认视觉锚点参考：{style_hint}\n\
严格输出单个 JSON Object：\n\
{{\n\
  \"visual_style_anchor\": str,\n\
  \"character_sheets\": [{{\"name\": str, \"aliases\": [str], \"role\": str, \"gender_age\": str, \"is_object_speaker\": false, \"anchored_scene_name\": \"\", \"appearance\": str, \"signature_anchors\": str, \"wardrobe_default\": str, \"outfit_variants\": [{{\"variant_name\": str, \"outfit_prompt\": str}}]}}],\n\
  \"scene_sheets\": [{{\"name\": str, \"place_type\": \"内景|外景\", \"time_of_day\": str, \"parent_scene_name\": \"\", \"parent_scene_relation\": \"adjacent|sub_area\", \"spatial_notes\": str, \"lighting_anchor\": str}}],\n\
  \"prop_sheets\": [{{\"name\": str, \"is_weapon\": bool, \"importance\": \"hero|minor\", \"placement\": \"portable|scene_fixture\", \"anchored_scene_name\": \"\", \"owner_name\": str, \"scale_cm_note\": str, \"description\": str}}]\n\
}}"
    );
    let user = format!(
        "【最新故事圣经】：\n{}\n\n【章节线索】：\n{chapters_digest}",
        serde_json::to_string_pretty(bible).unwrap_or_default()
    );
    let raw = client.call_json("reasoning", "drama_styled_assets", &sys, &user, Some(5400)).await?;
    let v_style = raw.get("visual_style_anchor").and_then(Value::as_str).filter(|s| !s.trim().is_empty()).unwrap_or(style_hint);

    let raw_scenes = raw.get("scene_sheets").and_then(Value::as_array).cloned().unwrap_or_default();
    let mut scene_sheets: Vec<Value> = raw_scenes.iter().enumerate().map(|(i, s)| build_scene_card(&format!("scene-{:03}", i + 1), s, v_style)).collect();
    let scene_snapshot = scene_sheets.clone();
    for (i, raw_sc) in raw_scenes.iter().enumerate() {
        let sid = format!("scene-{:03}", i + 1);
        if let Some((pid, rel)) = resolve_parent_scene_link(&scene_snapshot, &sid, raw_sc) {
            scene_sheets[i]["parent_scene_id"] = json!(pid);
            scene_sheets[i]["parent_scene_relation"] = json!(rel);
        }
    }
    sanitize_scene_parent_links(&mut scene_sheets);
    let char_sheets: Vec<Value> = raw.get("character_sheets").and_then(Value::as_array).cloned().unwrap_or_default()
        .iter().enumerate().map(|(i, c)| {
            let mut item = c.clone();
            let wd = item.get("wardrobe_default").and_then(Value::as_str).unwrap_or("").to_string();
            if let Some(arr) = item.get("outfit_variants").and_then(Value::as_array) {
                let kept: Vec<Value> = arr.iter().filter(|v| !outfit_duplicates_default(&wd, v.get("outfit_prompt").and_then(Value::as_str).unwrap_or(""))).cloned().collect();
                item["outfit_variants"] = json!(kept);
            }
            if let Some(sid) = resolve_scene_anchor_id(&scene_sheets, &item) { item["anchored_scene_id"] = json!(sid); }
            build_character_card(&format!("char-{:03}", i + 1), &item, v_style)
        }).collect();
    let mut prop_sheets: Vec<Value> = Vec::new();
    for p in raw.get("prop_sheets").and_then(Value::as_array).into_iter().flatten() {
        if !should_admit_prop(p) { continue; }
        let nm = p.get("name").and_then(Value::as_str).unwrap_or("").trim();
        if nm.is_empty() { continue; }
        if crate::drama::asset_identity::matching_character(&char_sheets, p, nm).is_some() { continue; }
        if let Some(ex) = prop_sheets.iter_mut().find(|ep| {
            let al: Vec<String> = ep.get("aliases").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect()).unwrap_or_default();
            prop_names_match(ep.get("name").and_then(Value::as_str).unwrap_or(""), &al, nm)
        }) { record_prop_alias(ex, nm); continue; }
        if prop_sheets.len() >= MAX_INITIAL_HERO_PROPS && p.get("is_weapon").and_then(Value::as_bool) != Some(true) { continue; }
        let mut item = p.clone();
        if let Some(sid) = resolve_scene_anchor_id(&scene_sheets, &item) { item["anchored_scene_id"] = json!(sid); }
        prop_sheets.push(build_prop_card(&format!("prop-{:03}", prop_sheets.len() + 1), &item, v_style));
    }

    let doc = json!({
        "schema_version": "nw-styled-assets/2.0",
        "generated_at": utc_now_iso(),
        "series_title": bible.get("series_title").cloned().unwrap_or_else(|| json!("")),
        "visual_style_anchor": v_style,
        "character_sheets": char_sheets,
        "scene_sheets": scene_sheets,
        "prop_sheets": prop_sheets
    });
    atomic_write_json(&proj_dir.join("drama").join("styled_assets.json"), &doc)?;
    Ok(doc)
}

/// 若项目尚未生成美术总监正式定妆卡（无文件或仅由圣经种子生成），则先跑 `compile_styled_assets` 补齐核心主角造型。
/// 失败时返回显式降级原因，禁止静默吞错。
pub async fn ensure_initial_styled_assets(client: &LLMClient, proj_dir: &Path, chapter_nums: &[u32]) -> Option<String> {
    let assets_path = proj_dir.join("drama").join("styled_assets.json");
    let existing = crate::novel::storage::read_json_opt(&assets_path);
    let need = existing.is_none() || existing.as_ref().and_then(|d| d.get("from_bible_seed")).and_then(Value::as_bool) == Some(true);
    if !need { return None; }
    let bible = crate::novel::storage::read_json_opt(&proj_dir.join("story_bible.json")).unwrap_or_else(|| json!({}));
    let profile = crate::novel::presets::load_creation_profile(proj_dir, &bible);
    let digest = chapter_nums.iter().take(3).filter_map(|n| {
        let clip: String = std::fs::read_to_string(proj_dir.join("chapters").join(format!("ch_{n:03}.md"))).ok()?.chars().take(1800).collect();
        Some(format!("### 第 {n} 章\n{clip}"))
    }).collect::<Vec<_>>().join("\n\n");
    match compile_styled_assets(client, proj_dir, &bible, &profile, &digest).await {
        Ok(_) => None,
        Err(e) => Some(format!("初始美术定妆降级（沿用圣经种子继续文本流程）：{}", e.message)),
    }
}

/// 保存用户在「角色·场景·道具台」对 `styled_assets.json` 所做的任意可视化增删改。
pub fn save_styled_assets_doc(workspace_root: &Path, slug: &str, mut styled_assets: Value) -> AppResult<ProjectDetail> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    crate::drama::campaign::locks::with_project_lock(&proj_dir, || {
        crate::novel::workspace_descriptor::ensure_project_writable(&proj_dir)?;
        if let Some(arr) = styled_assets.get_mut("scene_sheets").and_then(Value::as_array_mut) { sanitize_scene_parent_links(arr); }
        styled_assets["from_bible_seed"] = json!(false);
        styled_assets["updated_at"] = json!(utc_now_iso());
        atomic_write_json(&proj_dir.join("drama").join("styled_assets.json"), &styled_assets)
    })?;
    get_project_detail(workspace_root, slug)
}

#[cfg(test)]
#[path = "asset_stylist_tests.rs"]
mod tests;
