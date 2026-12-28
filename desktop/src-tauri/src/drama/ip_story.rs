//! IP 独立微故事 / 周边赋魂 / 创意广告项目生成器 —— 复用 NovelWriter 全套底座（1 个小说/IP宇宙可开 N 个剧本）。
//!
//! 两段式纯文学架构：
//! 1. 先选定常驻 IP 的子集资产（人物 + 招牌场景 + 标志武器道具 + 主角商品），自动锁定参考图与参考声纹；
//! 2. 第 1 步（`fast` 槽位 `call_json`）定出硬因果铺垫与人物火花骨架；
//! 3. 第 2 步（`prose` 槽位 `call_text`）脱离 JSON 撰写纯粹、耐读的小说正文。

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::Path;
use tauri::AppHandle;

pub use crate::drama::ip_story_assets::generate_ip_merch_concept;
use crate::drama::ip_story_assets::build_seeded_assets;
pub(crate) use crate::drama::ip_story_draft::{prepare_ip_story_draft, write_ip_run_state};
use crate::drama::ip_vault::{IpHeroProduct, IpMember, IpSignatureProp, IpSignatureScene};
use crate::novel::detail::{get_project_detail, ProjectDetail};
use crate::novel::llm::{emit_progress, LLMClient};
use crate::novel::presets::CreationProfile;
use crate::novel::skills_store::{build_active_skills_prompt_block, set_project_enabled_skills};
use crate::novel::storage::{atomic_write_json, atomic_write_text, read_json_opt, utc_now_iso};
use crate::response::{AppError, AppResult};
use crate::security::path_policy::checked_projects_root;

/// 新建「IP 独立故事 / 商业种草」项目请求。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchIpStoryInput {
    pub slug: String,
    pub ip_id: String,
    /// `"unit_story"`（单元故事）| `"merch_soul"`（周边赋魂）| `"brand_creative"`（创意广告）
    pub story_type: String,
    pub episode_idea: String,
    #[serde(default)]
    pub selected_member_ids: Vec<String>,
    #[serde(default)]
    pub role_names: std::collections::BTreeMap<String,String>,
    #[serde(default)]
    pub selected_scene_ids: Vec<String>,
    #[serde(default)]
    pub selected_prop_ids: Vec<String>,
    #[serde(default)]
    pub selected_product_ids: Vec<String>,
    #[serde(default = "default_story_chars")]
    pub target_story_chars: u32,
    #[serde(default = "default_duration_sec")]
    pub target_duration_sec: u32,
    #[serde(default)]
    pub enabled_skill_ids: Vec<String>,
    #[serde(default)]
    pub content_language: String,
    /// `"primary"`（全片主画风）| `"alt"`（全片第二画风）| `"hybrid"`（同集固定节点动态切换）。
    #[serde(default)]
    pub visual_style_mode: String,
    #[serde(default)]
    pub style_switch_trigger: String,
}

fn default_story_chars() -> u32 { 800 }
fn default_duration_sec() -> u32 { 60 }

fn story_type_label(st: &str) -> (&'static str, &'static str) {
    match st {
        "merch_soul" => (
            "周边赋魂迷你番（Chiikawa 式微苦治愈，0 推销词）",
            "将所选周边/伴生体写成 60% 以上戏份的情感主角或高光信物，绝不出现价格、链接或说明书式推销。",
        ),
        "brand_creative" => (
            "创意广告 / 选品反转小剧场（非硬广植入）",
            "写一个本身就极好看、有强反转或高概念奇观的独立故事，让所选商品自然充当破局关键物品，严禁广告法极限词。",
        ),
        "holiday_promo" => (
            "节日与活动宣传短故事（零硬广，重情感与辨识度）",
            "围绕节日或节点打造情绪饱满、画面可拍的独立短故事，确保新观众一眼看懂人物关系与行动结果。",
        ),
        _ => (
            "IP 独立单元故事（零穿越/零重生/零逆袭）",
            "以 IP 既有人设与关系反差演绎一个完整独立的小故事或宏大奇遇活动，确保新观众刷到即能入坑。",
        ),
    }
}

/// 基于全局 IP 启动一部独立微故事 / 商业种草项目（先落安全草稿，再生成正文并自动锁定资产与声纹）。
pub async fn launch_ip_story_project(
    app: Option<&AppHandle>,
    workspace_root: &Path,
    input: LaunchIpStoryInput,
) -> AppResult<ProjectDetail> {
    let projects_root = checked_projects_root(workspace_root)?;
    let mut draft = prepare_ip_story_draft(workspace_root, &input)?;
    let proj_dir = draft.proj_dir.clone();
    let ip = draft.ip.clone();
    let missing_media = draft.missing_media.clone();
    let story_type = draft.story_type;

    let skills = if input.enabled_skill_ids.is_empty() {
        vec!["drama-compliance-anti-hardsell".into(), "cn-viral-banter-currency".into()]
    } else {
        input.enabled_skill_ids.clone()
    };
    let _ = set_project_enabled_skills(workspace_root, &input.slug, &skills);
    let skills_block = build_active_skills_prompt_block(workspace_root, &proj_dir, &["premise", "writing"], &["commercial"]);

    let members: Vec<&IpMember> = if input.selected_member_ids.is_empty() {
        ip.members.iter().collect()
    } else {
        ip.members.iter().filter(|m| input.selected_member_ids.contains(&m.id)).collect()
    };
    let scenes: Vec<&IpSignatureScene> = ip.signature_scenes.iter().filter(|s| input.selected_scene_ids.contains(&s.id)).collect();
    let sig_props: Vec<&IpSignatureProp> = ip.signature_props.iter().filter(|p| input.selected_prop_ids.contains(&p.id)).collect();
    let products: Vec<&IpHeroProduct> = ip.hero_products.iter().filter(|p| input.selected_product_ids.contains(&p.id)).collect();

    let raw_mode = input.visual_style_mode.trim();
    let style_mode = if matches!(raw_mode, "alt" | "hybrid") && !ip.alt_visual_style.trim().is_empty() { raw_mode } else { "primary" };
    let switch_trigger = if !input.style_switch_trigger.trim().is_empty() {
        input.style_switch_trigger.trim().to_string()
    } else if !ip.style_switch_trigger.trim().is_empty() {
        ip.style_switch_trigger.trim().to_string()
    } else {
        "合体/感官共鸣变身瞬间整体切换至二次元3D世界，变身解除后无缝切回实拍现实世界".to_string()
    };
    let active_style = if style_mode == "alt" { ip.alt_visual_style.as_str() } else { ip.visual_style.as_str() };
    let (styled, voices) = build_seeded_assets(
        &projects_root, &proj_dir, &ip, &members, &scenes, &sig_props, &products, style_mode, &switch_trigger, &input.role_names,
    );
    atomic_write_json(&proj_dir.join("drama").join("styled_assets.json"), &styled)?;
    atomic_write_json(&proj_dir.join("drama").join("voice_casting.json"), &voices)?;
    super::casting::save_initial(&projects_root, &proj_dir.join("drama"), &members, &styled, &input.role_names)?;

    let (mode_label, mode_rule) = story_type_label(story_type);
    let target_chars = input.target_story_chars.clamp(450, 2000);
    let duration_sec = input.target_duration_sec.clamp(10, 300);
    let lang = if input.content_language.trim().is_empty() { "zh-CN" } else { input.content_language.trim() };
    let member_brief = members.iter().map(|m| format!("- {}（{}）：外貌「{}」；性格「{}」；口癖「{}」；特点「{}」；可选表演「{}」", m.name, m.role, m.appearance, m.personality, m.catchphrase, m.ability_or_trait, m.performance)).collect::<Vec<_>>().join("\n");
    let scene_brief = if scenes.is_empty() {
        "（未锁定旧场景，可根据本集灵感自由展开全新外部大场景）".into()
    } else {
        scenes.iter().map(|s| format!("- {}（{}·{}）：{}", s.name, s.place_type, s.time_of_day, s.spatial_notes)).collect::<Vec<_>>().join("\n")
    };
    let prop_brief = if sig_props.is_empty() {
        "（未指定旧武器/道具）".into()
    } else {
        sig_props.iter().map(|p| format!("- {}（归属：{}）：{}", p.name, p.owner_name, p.description)).collect::<Vec<_>>().join("\n")
    };
    let prod_brief = if products.is_empty() {
        "（本集无指定实体商品，专注塑造 IP 人设与精彩剧情）".into()
    } else {
        products.iter().map(|p| format!("- {}：外观「{}」；情感切入「{}」", p.name, p.description, p.emotional_hook)).collect::<Vec<_>>().join("\n")
    };

    emit_progress(app, &input.slug, "ip_story", &format!("正在构思 IP《{}》本集因果与人物火花...", ip.name), 25);
    let client = LLMClient::new(workspace_root, Some(proj_dir.join("logs"))).with_progress(app, &input.slug, "ip_story", 45);
    let hybrid_story_note = if style_mode == "hybrid" {
        format!("\n【感官异变节点（仅用文学感官描写，绝不写“切二次元/镜头”等词）】：日常保持冷暖真实的现实质感；当触发【{}】时，用色彩饱和度骤升、光晕粒子浮现、世界边界仿佛被重新勾勒等感官体验写出进入高燃异质状态的瞬间，解除后再通过眨眼或雨滴落回现实细节。", switch_trigger)
    } else { String::new() };
    let ip_context = format!(
        "【常驻 IP】：{}（{}）\n【目标创作语种】：{lang} | 【目标成片时长】：约 {duration_sec} 秒\n【世界观与活动舞台】：{}{}\n【性格反差】：{}\n【人设红线】：{}\n【本集参演人物（背景参考，严禁排着队念口癖打卡）】：\n{}\n【本集带入的熟悉招牌场景】：\n{}\n【本集带入的标志道具/武器】：\n{}\n【本集自然融入的商品/周边（只写用法与情绪，严禁背诵材质/印字规格）】：\n{}\n【本集灵感/活动主题】：{}",
        ip.name, ip.english_name, ip.world_hook, hybrid_story_note, ip.personality_contrast, ip.red_lines, member_brief, scene_brief, prop_brief, prod_brief, input.episode_idea.trim()
    );
    let plan_sys = format!(
        "你是一流短篇故事策划（目标语种：{lang}；目标成片节奏：约 {duration_sec} 秒）。请围绕常驻 IP 与本集灵感，先定出克制、可信、好读的故事骨架（创作类型：{mode_label}；要求：{mode_rule}）。\n\
严格输出单个 JSON Object：{{\"series_title\": str, \"chapter_title\": str, \"logline\": str, \"causal_anchor\": str, \"character_spark\": str, \"social_hook_quote\": str}}。\n\
- `causal_anchor`：本集奇观或反转的硬现实/物理铺垫逻辑（拒绝机械降神）；\n\
- `character_spark`：主角间本集具体的一处性格摩擦、冷吐槽或默契细节（让人物真正立住）。"
    );
    let plan = match client.call_json("fast", "ip_story_plan", &plan_sys, &ip_context, Some(1200)).await {
        Ok(v) => {
            if !draft.completed_phases.iter().any(|p| p == "plan") {
                draft.completed_phases.push("plan".into());
            }
            let _ = write_ip_run_state(&proj_dir, &draft.original_request_id, &draft.attempt_request_id, &draft.input_hash, "plan_completed", &draft.completed_phases, None, false);
            v
        }
        Err(e) => {
            let amb = e.message.contains("可能已计费") || e.message.contains("超时") || e.message.contains("流中断");
            let _ = write_ip_run_state(&proj_dir, &draft.original_request_id, &draft.attempt_request_id, &draft.input_hash, "failed_plan", &draft.completed_phases, Some(&e.message), amb);
            return Err(e);
        }
    };
    let series_title = plan.get("series_title").and_then(Value::as_str).filter(|s| !s.trim().is_empty()).unwrap_or(&ip.name).trim().to_string();
    let ch_title = plan.get("chapter_title").and_then(Value::as_str).filter(|s| !s.trim().is_empty()).unwrap_or("第1集").trim().to_string();
    let logline = plan.get("logline").and_then(Value::as_str).unwrap_or("").trim().to_string();
    let causal_anchor = plan.get("causal_anchor").and_then(Value::as_str).unwrap_or("").trim().to_string();
    let character_spark = plan.get("character_spark").and_then(Value::as_str).unwrap_or("").trim().to_string();

    emit_progress(app, &input.slug, "ip_story", &format!("正在撰写《{ch_title}》纯故事正文..."), 60);
    let prose_sys = format!(
        "你是一流短篇故事作者（目标创作语种：{lang}；目标成片时长：约 {duration_sec} 秒，动作密度须适配该时长）。请直接输出一篇纯粹、耐读、有人味的完整短篇故事正文（长度严格控制在 {}±20% 字/词；只输出故事正文，不要 JSON，不要重复输出标题，不要任何前言或解释）。\n\
【创作类型】：{mode_label}\n【核心要求】：{mode_rule}\n\
【故事纯净度铁律】：\n\
1. **纯故事叙事，零影视/剧本词**：严禁出现任何`【第一镜】`、`【闪回】`、`【尾声】`、`【彩蛋】`小标题或时间码；正文严禁出现「镜头」「特写」「广角」「上摇」「主观视角」「画面定格」「切到」等导演术语！\n\
2. **反设定打卡 & 反商品说明书**：角色口癖与外貌仅为背景参考，**全篇最多自然出现 1 句最契合当下情境的口癖**，严禁排着队一人念一句设定台词；严禁“第一件…第二件…第三件…”报流水账；物品/周边只写它在人手里的真实用法与情绪落点，严禁背诵商品全名、印字或扣环材质参数。\n\
3. **硬因果 + 活人物**：严格落实给定的因果铺垫与人物碰撞细节，让角色鲜活互动、自然推进，拒绝赶流程和机械降神。\n\
4. **去 AI 套话与廉价结尾**：严禁堆砌套路化 AI 形容词与广播剧旁白问句收尾，用一件克制的小动作或有余味的对话干脆落笔；严守合规红线（无硬广极限词）。{skills_block}",
        target_chars
    );
    let prose_user = format!(
        "{ip_context}\n\n【本集已定骨架】：\n- 标题：{ch_title}\n- 一句话梗概：{logline}\n- 硬因果铺垫：{causal_anchor}\n- 人物碰撞火花：{character_spark}\n\n请直接开始写正文："
    );
    let raw_story = match client.call_text("prose", "ip_micro_story", &prose_sys, &prose_user, Some(3600)).await {
        Ok(s) => {
            if !draft.completed_phases.iter().any(|p| p == "prose") {
                draft.completed_phases.push("prose".into());
            }
            s
        }
        Err(e) => {
            let amb = e.message.contains("可能已计费") || e.message.contains("超时") || e.message.contains("流中断");
            let _ = write_ip_run_state(&proj_dir, &draft.original_request_id, &draft.attempt_request_id, &draft.input_hash, "failed_prose", &draft.completed_phases, Some(&e.message), amb);
            return Err(e);
        }
    };
    let story_text = raw_story.trim().strip_prefix(&format!("# {ch_title}")).unwrap_or(raw_story.trim()).trim().to_string();
    if story_text.is_empty() {
        return Err(AppError::io("模型返回的故事正文为空，请重试"));
    }

    let now = utc_now_iso();
    let profile = CreationProfile {
        orientation: "ai_visual".into(),
        target_chapter_words: target_chars,
        content_language: lang.into(),
        ..Default::default()
    };
    let chars_bible: Vec<Value> = members.iter().map(|m| json!({"name": m.name, "role": m.role, "personality": m.personality, "appearance": m.appearance})).collect();
    let bible = json!({
        "series_title": series_title,
        "genre_and_tone": format!("IP 独立故事 · {mode_label}"),
        "logline": logline,
        "creative_intent": input.episode_idea.trim(),
        "visual_style": active_style,
        "world_rules": ip.world_hook,
        "ip_id": ip.id,
        "ip_name": ip.name,
        "project_mode": "ip_story",
        "story_type": story_type,
        "target_duration_sec": duration_sec,
        "social_hook_quote": plan.get("social_hook_quote").and_then(Value::as_str).unwrap_or(""),
        "characters": chars_bible,
        "chapter_outline": [{"chapter_num": 1, "title": ch_title, "summary": logline}],
    });
    atomic_write_json(&proj_dir.join("story_bible.json"), &bible)?;
    atomic_write_text(&proj_dir.join("chapters").join("ch_001.md"), &format!("# {ch_title}\n\n{story_text}\n"))?;
    let prev_meta = read_json_opt(&proj_dir.join("project.json")).unwrap_or_else(|| json!({}));
    atomic_write_json(&proj_dir.join("project.json"), &json!({
        "schema_version": "2.1",
        "project_id": prev_meta["project_id"].as_str().unwrap_or(&input.slug),
        "slug": input.slug,
        "series_title": series_title,
        "project_mode": "ip_story",
        "story_type": story_type,
        "workflow_state": "approved",
        "ip_id": ip.id,
        "ip_name": ip.name,
        "episode_idea": input.episode_idea.trim(),
        "target_duration_sec": duration_sec,
        "missing_media_warnings": missing_media,
        "latest_chapter": 1,
        "creation_profile": profile,
        "created_at": prev_meta["created_at"].as_str().unwrap_or(&now),
        "updated_at": now,
    }))?;
    let _ = write_ip_run_state(&proj_dir, &draft.original_request_id, &draft.attempt_request_id, &draft.input_hash, "completed", &draft.completed_phases, None, false);
    emit_progress(app, &input.slug, "idle", "IP 微故事已生成，资产与参考图声纹已自动锁定！", 100);
    get_project_detail(workspace_root, &input.slug)
}
