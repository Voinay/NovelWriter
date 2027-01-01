//! 短作品立项，选用 IP 时沿用授权素材。旧请求保留原二步写稿和编导目标。
//! 新稿只在选稿成功后写入章节，后续编导沿用短稿写法或用户显式选择。

mod product;
mod legacy;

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
    /// 独立创作选择。旧请求省略字段以保留恢复指纹与用量。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creative_mode: Option<crate::novel::story_room::CreativeMode>,
    /// 短篇与活动草稿共用声音约定。无对白、无拟音和无配乐含义不同。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sound: Option<super::campaign::SoundConstraint>,
    /// User-selected adaptation. Absent for legacy projects.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adaptation_goal: Option<crate::novel::adaptation_goal::AdaptationGoal>,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_mode: Option<crate::novel::cut_length::DurationMode>,
    #[serde(default)]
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


fn story_type_label(st: &str) -> (&'static str, &'static str) {
    match st {
        "merch_soul" => (
            "周边赋魂迷你番（Chiikawa 式微苦治愈，0 推销词）",
            "将所选周边/伴生体写成 60% 以上戏份的情感主角或高光信物，绝不出现价格、链接或说明书式推销。",
        ),
        "brand_creative" => (
            "创意广告 / 产品故事",
            crate::novel::adaptation_goal::PRODUCT_STORY,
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

/// 启动短作品，先落安全草稿，再生成正文并登记已选素材。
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

    let skills = if input.enabled_skill_ids.is_empty() && input.creative_mode.is_none() {
        let mut defaults = vec!["drama-compliance-anti-hardsell".into()];
        // 广告可以无词。主动选择口语技能仍按用户设置注入。
        if story_type != "brand_creative" {
            defaults.push("cn-viral-banter-currency".into());
        }
        defaults
    } else {
        input.enabled_skill_ids.clone()
    };
    set_project_enabled_skills(workspace_root, &input.slug, &skills)?;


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

    let mode_label = story_type_label(story_type).0;
    let mode_label = if input.creative_mode.is_none() {mode_label} else {
        match story_type {
            "brand_creative"=>"创意广告", "holiday_promo"=>"活动宣传", "merch_soul"=>"周边故事", _=>"独立短篇"
        }
    };
    let target_chars = input.target_story_chars.clamp(450, 2000);
    let duration_sec = input.target_duration_sec;
    let length = crate::novel::cut_length::CutLength { seconds:duration_sec, mode:input.duration_mode.unwrap_or_default() };
    let pacing = length.brief();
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

    emit_progress(app, &input.slug, "ip_story", "正在为这篇作品构思写法…", 25);
    use crate::novel::adaptation_goal::AdaptationGoal;
    let goal = if input.creative_mode.is_some() {
        Some(AdaptationGoal::for_short(input.adaptation_goal, story_type))
    } else {
        AdaptationGoal::for_project(input.adaptation_goal, story_type)
    };
    let client = LLMClient::new(workspace_root, Some(proj_dir.join("logs"))).with_progress(app, &input.slug, "ip_story", 45);
    let hybrid_story_note = if style_mode == "hybrid" {
        format!("\n【感官异变节点（仅用文学感官描写，绝不写“切二次元/镜头”等词）】：日常保持冷暖真实的现实质感；当触发【{}】时，用色彩饱和度骤升、光晕粒子浮现、世界边界仿佛被重新勾勒等感官体验写出进入高燃异质状态的瞬间，解除后再通过眨眼或雨滴落回现实细节。", switch_trigger)
    } else { String::new() };
    let intent = match input.sound.as_ref().filter(|_|input.creative_mode.is_some()) {
        Some(sound) => {
            let rules = [(sound.no_dialogue,"无对白"), (sound.no_character_voice,"无角色发声"),
                (sound.no_narration,"无旁白"), (sound.no_sfx,"无音效")]
                .into_iter().filter_map(|(yes,rule)|yes.then_some(rule)).collect::<Vec<_>>();
            if rules.is_empty() {input.episode_idea.trim().to_owned()}
            else {format!("{}\n声音要求：{}",input.episode_idea.trim(),rules.join("、"))}
        },
        None => input.episode_idea.trim().to_owned()
    };
    let ip_context = if input.creative_mode.is_some() {
        let mut facts = json!({"创作委托":intent});
        if !ip.id.is_empty() {
            facts["背景资料"]=json!({"作品":ip.name,"世界":ip.world_hook,"风格约定":hybrid_story_note,
                "人设红线":ip.red_lines,"关系":ip.personality_contrast});
        }
        if !members.is_empty(){facts["本次角色"]=json!(member_brief);}
        if !scenes.is_empty(){facts["场景"]=json!(scene_brief);}
        if !sig_props.is_empty(){facts["道具"]=json!(prop_brief);}
        if !products.is_empty(){facts["物件或产品"]=json!(prod_brief);}
        facts.to_string()
    } else {format!(
        "【常驻 IP】：{}（{}）\n【目标创作语种】：{lang} | 【目标成片时长】：{pacing}\n【世界观与活动舞台】：{}{}\n【性格反差】：{}\n【人设红线】：{}\n【本集参演人物（背景参考，严禁排着队念口癖打卡）】：\n{}\n【本集带入的熟悉招牌场景】：\n{}\n【本集带入的标志道具/武器】：\n{}\n【本集自然融入的商品/周边（只写用法与情绪，严禁背诵材质/印字规格）】：\n{}\n【本集灵感/活动主题】：{}",
        ip.name, ip.english_name, ip.world_hook, hybrid_story_note, ip.personality_contrast, ip.red_lines, member_brief, scene_brief, prop_brief, prod_brief, input.episode_idea.trim()
    )};
    let (plan,raw_story) = if let Some(mode)=input.creative_mode {
        let task=crate::novel::story_room::Commission {
            mode,kind:story_type,goal,
            no_dialogue:input.sound.as_ref().is_some_and(|s|s.no_dialogue || s.no_character_voice),
            lang,pacing:if duration_sec==0 {""} else {&pacing},target:(duration_sec==0 && input.target_story_chars>0).then_some(input.target_story_chars),context:&ip_context,skills:&skills,
        };
        let name=format!("creative-{}.json",draft.attempt_request_id);
        match task.write(&client,&proj_dir.join("state").join(&name)).await{
            Ok(done)=>{
                for phase in ["plan","prose"]{
                    if !draft.completed_phases.iter().any(|p|p==phase){draft.completed_phases.push(phase.into());}
                }
                done
            }
            Err(mut error)=>{
                let amb=["可能已计费","超时","流中断"].iter().any(|s|error.message.contains(s));
                if proj_dir.join("state").join(&name).is_file(){
                    error.message.push_str(&format!(" 试读记录见 state/{name}"));
                }
                write_ip_run_state(&proj_dir,&draft.original_request_id,&draft.attempt_request_id,&draft.input_hash,
                    "failed_creative",&draft.completed_phases,Some(&error.message),amb)?;
                return Err(error)
            }
        }
    } else {
        legacy::compose(app, workspace_root, &input, &client, &mut draft, lang, &pacing, target_chars, &ip_context).await?
    };
    let series_title = plan.get("series_title").and_then(Value::as_str).filter(|s| !s.trim().is_empty())
        .unwrap_or(if input.creative_mode.is_some() {&input.slug} else {&ip.name}).trim().to_string();
    let ch_title = plan.get("chapter_title").and_then(Value::as_str).filter(|s| !s.trim().is_empty()).unwrap_or("第1集").trim().to_string();
    let logline = plan.get("logline").and_then(Value::as_str).unwrap_or("").trim().to_string();
    let story_text = if input.creative_mode.is_some() {raw_story} else {
        raw_story.trim().strip_prefix(&format!("# {ch_title}")).unwrap_or(raw_story.trim()).trim().to_string()
    };
    if story_text.is_empty() {
        return Err(AppError::io("模型返回的故事正文为空，请重试"));
    }

    let now = utc_now_iso();
    let profile = CreationProfile {
        adaptation_goal: goal,
        episode_length: (duration_sec > 0).then_some(length),
        orientation: "ai_visual".into(),
        target_chapter_words: target_chars,
        content_language: lang.into(),
        ..Default::default()
    };
    let chars_bible: Vec<Value> = members.iter().map(|m| json!({"name": m.name, "role": m.role, "personality": m.personality, "appearance": m.appearance})).collect();
    let mut bible = json!({
        "series_title": series_title,
        "genre_and_tone": if input.creative_mode.is_some() {mode_label.into()} else {format!("IP 独立故事 · {mode_label}")},
        "logline": logline,
        "creative_intent": intent,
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
    if let Some(mode) = input.creative_mode {
        if let Some(sound)=&input.sound{bible["sound_constraints"]=json!(sound);}
        bible["creative_mode"]=json!(mode);
        bible["creative_record"]=json!(format!("creative-{}.json",draft.attempt_request_id));
    }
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
    emit_progress(app, &input.slug, "idle", "短稿已保存，可阅读正文。", 100);
    get_project_detail(workspace_root, &input.slug)
}
