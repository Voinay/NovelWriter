//! `nw-styled-assets/2.0` 角色/场景/道具造型定妆提示词工厂与可视化编辑持久化。
//!
//! 职责：
//! 1. 提供标准 `4:5` 上二下三人物卡、`16:9` 四视图场景卡、`1:1` `#808080` 独立原子化道具卡构造器；
//! 2. 供「单章场记 Agent（`drama::archivist`）」与整剧编译共用，确保所有资产严禁合并打包、尺寸清晰。

use serde_json::{json, Value};
use std::path::Path;

use crate::novel::detail::{get_project_detail, ProjectDetail};
use crate::novel::llm::LLMClient;
use crate::novel::presets::CreationProfile;
use crate::novel::storage::{atomic_write_json, utc_now_iso};
use crate::response::AppResult;
use crate::security::path_policy::resolve_project_dir;

const CHARACTER_4X5_HEADER: &str = "生成一张4:5竖版人物设定图，严格采用上二下三的两排布局，共五个独立视图。上排占画面高度45%（左右两格等宽）：左格为正面面部与头肩特写，右格为严格90度正侧面面部与头肩特写；整张图恰好只有上排这两个可见头部。下排占画面高度55%（左中右三列等宽）：依次为正面、严格90度正侧面、背面身体图，统一从颈根裁切至脚底（neck-down body crops），下排三格画框外零头部，中性灰无缝摄影棚背景，无文字水印。";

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

/// 生成标准 `4:5` 角色设定卡 JSON。
pub fn build_character_card(asset_id: &str, raw: &Value, v_style: &str) -> Value {
    let name = raw.get("name").and_then(Value::as_str).unwrap_or("角色");
    let role = raw.get("role").and_then(Value::as_str).unwrap_or("");
    let app = raw.get("appearance").or_else(|| raw.get("vivid_traits")).and_then(Value::as_str).unwrap_or("");
    let ward = raw.get("wardrobe_default").and_then(Value::as_str).unwrap_or("贴合角色身份的日常实穿常服");
    let is_obj = raw.get("is_object_speaker").and_then(Value::as_bool).unwrap_or(false);
    let prompt = if is_obj {
        format!("生成一张4:5器物/草木异形角色多角度设定图（#808080中性灰摄影棚背景，正/侧/背与局部微距特写，严禁画成人类身体）：视觉风格：{v_style}。本体特征：{name}，{app}。")
    } else {
        format!("{CHARACTER_4X5_HEADER}\n视觉风格：{v_style}。\n人物身份与骨相特征：{name}，{app}。\n默认锁定常服（五格完全一致）：{ward}。")
    };
    json!({
        "asset_id": asset_id,
        "name": name,
        "aliases": raw.get("aliases").cloned().unwrap_or_else(|| json!([])),
        "role": role,
        "is_object_speaker": is_obj,
        "appearance": app,
        "wardrobe_default": ward,
        "aspect_ratio": "4:5",
        "primary_sheet_prompt": prompt,
        "outfit_variants": raw.get("outfit_variants").cloned().unwrap_or_else(|| json!([])),
        "weapon_ids": raw.get("weapon_ids").cloned().unwrap_or_else(|| json!([]))
    })
}

/// 生成标准 `16:9` 四宫格与反打空镜场景卡 JSON。
pub fn build_scene_card(asset_id: &str, raw: &Value, v_style: &str) -> Value {
    let name = raw.get("name").and_then(Value::as_str).unwrap_or("场景");
    let pt = raw.get("place_type").and_then(Value::as_str).unwrap_or("内景");
    let tod = raw.get("time_of_day").and_then(Value::as_str).unwrap_or("夜晚");
    let notes = raw.get("spatial_notes").and_then(Value::as_str).unwrap_or("");
    json!({
        "asset_id": asset_id,
        "name": name,
        "place_type": pt,
        "time_of_day": tod,
        "spatial_notes": notes,
        "aspect_ratio": "16:9",
        "four_view_prompt": format!(
            "生成一张16:9四宫格场景设定图（画面严禁出现任何人物或动物），左上顶视平面图、右上45度轴测俯视、左下主机位正交立面、右下180度反打立面。风格：{v_style}。场景：{name}（{pt}·{tod}）。空间陈设锚点：{notes}。"
        ),
        "reverse_angle_prompt": format!("16:9无人物电影空镜（180度反打机位），{name}：{notes}。风格：{v_style}。")
    })
}

/// 生成单件独立原子化 `1:1` 道具卡 JSON（严禁把多件物品合并在一张卡）。
pub fn build_prop_card(asset_id: &str, raw: &Value, v_style: &str) -> Value {
    let name = raw.get("name").and_then(Value::as_str).unwrap_or("道具");
    let desc = raw.get("description").and_then(Value::as_str).unwrap_or("");
    let owner = raw.get("owner_name").and_then(Value::as_str).unwrap_or("");
    let scale = raw
        .get("scale_cm_note")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("长/高约 20 厘米，成年人单手可稳固抓握");
    let gray = raw
        .get("neutral_gray_808080_required")
        .and_then(Value::as_bool)
        .unwrap_or_else(|| needs_gray_808080(name, desc) || true);
    let is_w = raw
        .get("is_weapon")
        .and_then(Value::as_bool)
        .unwrap_or_else(|| detect_weapon(name, desc));
    let bg = if gray {
        "#808080 中性中灰无缝摄影棚背景（保留透明折射高光与浅色轮廓，严禁纯白底）"
    } else {
        "#E6E6E6 浅中性灰纯净摄影棚背景"
    };
    json!({
        "asset_id": asset_id,
        "name": name,
        "is_weapon": is_w,
        "owner_name": owner,
        "neutral_gray_808080_required": gray,
        "scale_cm_note": scale,
        "description": desc,
        "aspect_ratio": "1:1",
        "image_generation_prompt": format!(
            "生成一张1:1单件独立道具设定图（严禁出现人物或合并多件杂物），主视图45度斜侧特写+右侧微距细节。背景：{bg}。风格：{v_style}。单件道具：{name}，{desc}。物理尺寸参照：{scale}。"
        )
    })
}

/// 默认视觉锚点推导。
pub fn default_visual_style(profile: &CreationProfile) -> &'static str {
    if profile.orientation == "ai_visual" {
        "高张力奇观视效电影质感，空间纵深宏大，生物/法器/材质光影细节锐利鲜明"
    } else {
        "写实35mm电影镜头质感，自然冷暖光影，真实皮肤肌理与生活烟火器物细节"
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
        "你是资深影视美术总监。请根据故事圣经与章节线索提炼【人物造型(`character_sheets`)】、【常驻场景(`scene_sheets`)】与【单件独立道具(`prop_sheets`，严禁把多件物品合并成一条)】。\n\
默认视觉锚点参考：{style_hint}\n\
严格输出单个 JSON Object：\n\
{{\n\
  \"visual_style_anchor\": str,\n\
  \"character_sheets\": [{{\"name\": str, \"aliases\": [str], \"role\": str, \"is_object_speaker\": false, \"appearance\": str, \"wardrobe_default\": str, \"outfit_variants\": [{{\"variant_name\": str, \"outfit_prompt\": str}}]}}],\n\
  \"scene_sheets\": [{{\"name\": str, \"place_type\": \"内景|外景\", \"time_of_day\": str, \"spatial_notes\": str}}],\n\
  \"prop_sheets\": [{{\"name\": str, \"is_weapon\": bool, \"owner_name\": str, \"scale_cm_note\": str, \"description\": str}}]\n\
}}"
    );
    let user = format!(
        "【最新故事圣经】：\n{}\n\n【章节线索】：\n{chapters_digest}",
        serde_json::to_string_pretty(bible).unwrap_or_default()
    );
    let raw = client.call_json("reasoning", "drama_styled_assets", &sys, &user, Some(5400)).await?;
    let v_style = raw.get("visual_style_anchor").and_then(Value::as_str).filter(|s| !s.trim().is_empty()).unwrap_or(style_hint);

    let char_sheets: Vec<Value> = raw.get("character_sheets").and_then(Value::as_array).cloned().unwrap_or_default()
        .iter().enumerate().map(|(i, c)| build_character_card(&format!("char-{:03}", i + 1), c, v_style)).collect();
    let scene_sheets: Vec<Value> = raw.get("scene_sheets").and_then(Value::as_array).cloned().unwrap_or_default()
        .iter().enumerate().map(|(i, s)| build_scene_card(&format!("scene-{:03}", i + 1), s, v_style)).collect();
    let prop_sheets: Vec<Value> = raw.get("prop_sheets").and_then(Value::as_array).cloned().unwrap_or_default()
        .iter().enumerate().map(|(i, p)| build_prop_card(&format!("prop-{:03}", i + 1), p, v_style)).collect();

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

/// 保存用户在「角色·场景·道具台」对 `styled_assets.json` 所做的任意可视化增删改。
pub fn save_styled_assets_doc(
    workspace_root: &Path,
    slug: &str,
    mut styled_assets: Value,
) -> AppResult<ProjectDetail> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    styled_assets["from_bible_seed"] = json!(false);
    styled_assets["updated_at"] = json!(utc_now_iso());
    atomic_write_json(&proj_dir.join("drama").join("styled_assets.json"), &styled_assets)?;
    get_project_detail(workspace_root, slug)
}
