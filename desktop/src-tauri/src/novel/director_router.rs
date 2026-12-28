//! LLM 叙事导演定调官与 Skills 智能推荐器 —— 取代僵硬的关键词硬编码路由。
//!
//! 关键职责：
//! 1. 将全部可用创作 Skills 目录（含详细描述与适用环节）及方法论资料喂给 LLM，由 LLM 结合用户灵感自主定调；
//! 2. 输出可读可微调的《AI 导演策划卡》：叙事骨架、开篇入戏法、读者零门槛落地计划、推荐完结档位与章数、以及 3~5 个最匹配的 Skills（附人话理由）；
//! 3. 供前端立项页交互式“AI 导演推荐 → 用户增删拍板”，也供 `express_create` 在缺省时自动路由。

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use std::path::Path;

use crate::novel::llm::LLMClient;
use crate::novel::presets::{get_genre_presets, CreationProfile};
use crate::novel::skills_store::{list_skills, load_project_enabled_ids, set_project_enabled_skills};
use crate::response::AppResult;

/// 单个被 LLM 推荐的 Skill 及人话推荐理由。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecommendedSkillItem {
    pub id: String,
    pub name: String,
    pub reason: String,
    pub scopes: Vec<String>,
}

/// AI 导演定调官输出的完整结构化推荐方案（可持久化至 `CreationProfile.director_plan`）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectorRecommendation {
    pub recommended_genre_id: String,
    pub recommended_genre_label: String,
    pub recommended_sub_flavors: Vec<String>,
    pub narrative_framework_id: String,
    pub narrative_framework_label: String,
    pub opening_strategy_id: String,
    pub opening_strategy_label: String,
    pub engine_dna: String,
    pub opening_curve: String,
    pub tone_summary: String,
    pub reader_onboarding_plan: String,
    pub core_conflict_and_twist_seed: String,
    pub suggested_ending_mode: String,
    pub suggested_total_chapters: u32,
    pub ending_reason: String,
    pub recommended_skills: Vec<RecommendedSkillItem>,
}

/// 组装可供 LLM 审阅的 Skills 完整清单（过滤掉明显无关的纯商业硬广或留由 LLM 按题材挑选）。
fn build_skills_catalog_text(workspace_root: &Path) -> (String, Vec<(String, String, Vec<String>)>) {
    let skills = list_skills(workspace_root, None).unwrap_or_default();
    let mut lines = Vec::new();
    let mut index = Vec::new();
    for sk in skills {
        let scopes = sk.scopes.join(",");
        lines.push(format!(
            "- `{}` | 名称：{} | 分类：{} | 生效环节：[{}] | 说明：{}",
            sk.id, sk.name, sk.category, scopes, sk.description
        ));
        index.push((sk.id, sk.name, sk.scopes));
    }
    (lines.join("\n"), index)
}

/// 组装 18 大题材母类目录供 LLM 参考选择。
fn build_genres_catalog_text() -> String {
    get_genre_presets()
        .into_iter()
        .filter(|g| g.id != "auto")
        .map(|g| format!("- `{}` ({})：{}", g.id, g.label, g.summary))
        .collect::<Vec<_>>()
        .join("\n")
}

/// 调用 LLM 导演定调官，基于用户灵感、已有题材偏好与完整 Skills 目录，输出叙事策划与 Skills 推荐。
pub async fn recommend_director_setup(
    client: &LLMClient,
    raw_idea: &str,
    profile: &CreationProfile,
    flavor_ids: &[String],
) -> AppResult<DirectorRecommendation> {
    let (skills_catalog, skills_index) = build_skills_catalog_text(&client.workspace_root);
    let genres_catalog = build_genres_catalog_text();

    let sys = format!(
        "你是顶级商业小说总编剧兼「AI 导演定调与 Skills 配菜官」。\n\
请完整阅读创作者的灵感与设定（注意区分“严禁/不要”等否定句，绝不被否定词误导！），基于下方专业方法论资料自主定调，禁止套用死板模板。\n\n\
【可选叙事骨架（6 选 1，按作品真实气质挑）】：\n\
- `kishotenketsu_warm`（东方起承转合·暖愈奇谭）：适合都市轻奇幻、暖愈怪谈、单元奇谭，用人情秘密与视角翻转制造惊喜；\n\
- `tv_season_dual_track`（美剧双轨季播）：A 线单元事件+整季大悬念，B 线主角群像日常化学反应，季终留彩蛋；\n\
- `three_act_conflict`（经典三幕强对抗）：明确对手、赌注层层升级、中点大反转与终局对决；\n\
- `webnovel_golden3`（网文黄金三章爽感）：开局困境/反差→金手指/底牌→当众翻盘打脸→大钩子；\n\
- `slice_comedy_discovery`（市井烟火轻喜探奇）：小人物生活困境、密集冷幽默斗嘴与日常破局；\n\
- `mystery_layered_reveal`（悬疑多重视角反转）：层层误导、信息差博弈、认知颠覆式真相揭秘。\n\n\
【可选开篇入戏法（6 选 1，必须解决“读者零前置知识看不懂”痛点）】：\n\
- `cold_open_flashback`（冷开场大场面 + 马上轻倒叙补背景）：前 400 字用零黑话的日常常识写高燃/离奇画面抓人，随后自然倒叙或补叙交代主角来历与搭档关系；\n\
- `save_the_cat_daily`（救猫咪烟火日常切入）：前 300 字用真实生活痛感或圈粉小举动立住主角，再让异变踹开门；\n\
- `daily_anomaly_shift`（熟悉日常突生离奇错位）：从接地气的日常生活切入，突然闯入一件颠覆常识的怪委托/怪物件；\n\
- `result_first_rewind`（离谱结果倒置开局）：第一句抛出极具冲击力的结果，再倒推怎么走到这一步；\n\
- `dramatic_irony_setup`（戏剧反讽信息差开局）：先让读者比主角或配角多知道一个秘密，拉满悬念或喜剧反差；\n\
- `grounded_in_medias_res`（居中进戏 + 300字内常识落地）：直接进冲突但严禁堆术语，300 字内交代清“是谁、在哪、要干嘛、输了会怎样”。\n\n\
【兼容内部引擎标签映射（请按真实气质与呈现导向诚实挑选，绝不把暖愈轻奇幻误判成规则怪谈！）】：\n\
- **特别注意**：若用户当前导向为 `ai_visual`（AI 视觉奇观导向），说明最终要拍成强画面/强动作/强特效的 AI 漫剧短剧！此时请优先选用 `SPECTACLE_ACTION`（高燃奇观动作），绝不要把故事拉成“社区查档/办公室聊单据”的低魔市井文书戏，且务必在推荐 Skills 中优先纳入 `ai-drama-visual-kinetic`！\n\
- `engine_dna` 取值：`SPECTACLE_ACTION`（高燃奇观/AI漫剧动作冒险/都市奇幻大场面）| `SLICE_COMEDY_RULE`（偏纯阅读的烟火轻喜/市井日常）| `COMEDY_MISUNDERSTANDING_GROWTH`（迪化轻喜/新手反差）| `EMOTION_COUNTERATTACK`（逆袭博弈/权谋打脸）| `MYSTERY_RULE_HORROR`（仅限真正硬核诡秘/规则怪谈/刑侦）\n\
- `opening_curve` 取值：`SLICE_COMEDY_DISCOVERY` | `SLICE_MANAGEMENT` | `NOVICE_AWAKENING_GROWTH` | `VETERAN_DIRECT_ACTION`\n\n\
【可选题材母类目录】：\n{genres_catalog}\n\n\
【全部可用创作 Skills 目录（请从中精选 3~5 个最贴合本书正文创作、且彼此不冲突的 Skills；若为 `ai_visual` 导向请优先包含 `ai-drama-visual-kinetic` 与 `opening-grounding-and-anchor`；不要把仅限 `storyboard` 的 `short-drama-rhythm-adaptation` 当正文规则乱推）】：\n{skills_catalog}\n\n\
严格输出单个 JSON Object：\n\
{{\n\
  \"recommended_genre_id\": \"题材id\",\n\
  \"recommended_genre_label\": \"题材名称\",\n\
  \"recommended_sub_flavors\": [\"叠加风味1\", \"叠加风味2\"],\n\
  \"narrative_framework_id\": \"6选1的id\",\n\
  \"narrative_framework_label\": \"骨架中文名\",\n\
  \"opening_strategy_id\": \"6选1的id\",\n\
  \"opening_strategy_label\": \"开篇入戏法中文名\",\n\
  \"engine_dna\": \"上述5选1\",\n\
  \"opening_curve\": \"上述4选1\",\n\
  \"tone_summary\": \"一句话定调（含情绪温度、幽默尺度、奇观呈现原则）\",\n\
  \"reader_onboarding_plan\": \"2~3句具体方案：前500字如何用日常常识翻译陌生概念？在哪一段用倒叙/补叙自然交代主角来历、前史与搭档关系？\",\n\
  \"core_conflict_and_twist_seed\": \"2句指出本书活生生的阻力/对手来源（严禁全员好人修机器）与至少1个核心认知反转方向\",\n\
  \"suggested_ending_mode\": \"ongoing|season_stinger|season_warm|final_ending\",\n\
  \"suggested_total_chapters\": 10,\n\
  \"ending_reason\": \"一句话说明为何建议该完结模式与章数\",\n\
  \"recommended_skills\": [{{\"id\": \"skill-id\", \"reason\": \"一句话说明为什么本书极需要这个Skill\"}}]\n\
}}"
    );

    let user = format!(
        "【用户当前选择的题材】：{}（{}）\n【用户当前风味标签】：{:?}\n【用户当前导向】：{} | 计划章数：{} | 完结模式：{}\n\n【创作者原始灵感与设定】：\n{}",
        profile.genre_id,
        profile.genre_label,
        flavor_ids,
        profile.orientation,
        profile.planned_total_chapters,
        if profile.ending_mode.is_empty() { "未指定（请建议）" } else { &profile.ending_mode },
        raw_idea.chars().take(4000).collect::<String>()
    );

    let raw = match client.call_json("fast", "director_curate_setup", &sys, &user, Some(2200)).await {
        Ok(v) => v,
        Err(_) => client.call_json("reasoning", "director_curate_setup_fb", &sys, &user, Some(2200)).await?,
    };

    Ok(parse_and_validate_recommendation(&raw, profile, &skills_index))
}

fn parse_and_validate_recommendation(
    raw: &Value,
    profile: &CreationProfile,
    skills_index: &[(String, String, Vec<String>)],
) -> DirectorRecommendation {
    let gs = |k: &str, def: &str| {
        raw.get(k).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).unwrap_or(def).to_string()
    };
    let valid_dnas = [
        "SLICE_COMEDY_RULE",
        "SPECTACLE_ACTION",
        "COMEDY_MISUNDERSTANDING_GROWTH",
        "EMOTION_COUNTERATTACK",
        "MYSTERY_RULE_HORROR",
    ];
    let dna_raw = gs("engine_dna", "SLICE_COMEDY_RULE");
    let engine_dna = if valid_dnas.contains(&dna_raw.as_str()) { dna_raw } else { "SLICE_COMEDY_RULE".into() };

    let valid_curves = [
        "SLICE_COMEDY_DISCOVERY",
        "SLICE_MANAGEMENT",
        "NOVICE_AWAKENING_GROWTH",
        "VETERAN_DIRECT_ACTION",
    ];
    let curve_raw = gs("opening_curve", "SLICE_COMEDY_DISCOVERY");
    let opening_curve = if valid_curves.contains(&curve_raw.as_str()) { curve_raw } else { "SLICE_COMEDY_DISCOVERY".into() };

    let mut seen = HashSet::new();
    let mut rec_skills = Vec::new();
    if let Some(arr) = raw.get("recommended_skills").and_then(Value::as_array) {
        for item in arr {
            let sid = item.get("id").and_then(Value::as_str).unwrap_or("").trim();
            if sid.is_empty() || !seen.insert(sid.to_string()) {
                continue;
            }
            if let Some((_, name, scopes)) = skills_index.iter().find(|(id, _, _)| id == sid) {
                let reason = item.get("reason").and_then(Value::as_str).unwrap_or("贴合本书叙事需求").trim().to_string();
                rec_skills.push(RecommendedSkillItem {
                    id: sid.to_string(),
                    name: name.clone(),
                    reason,
                    scopes: scopes.clone(),
                });
            }
            if rec_skills.len() >= 5 {
                break;
            }
        }
    }
    if rec_skills.is_empty() {
        for fallback_id in ["opening-grounding-and-anchor", "mru-interiority-and-breath", "anti-dialogue-bloat", "twist-and-suspense-chain"] {
            if let Some((_, name, scopes)) = skills_index.iter().find(|(id, _, _)| id == fallback_id) {
                rec_skills.push(RecommendedSkillItem {
                    id: fallback_id.into(),
                    name: name.clone(),
                    reason: "核心小说可读性与节奏保障".into(),
                    scopes: scopes.clone(),
                });
            }
        }
    }

    let sub_flavors = raw
        .get("recommended_sub_flavors")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).take(3).collect())
        .unwrap_or_default();

    let ending_raw = gs("suggested_ending_mode", if profile.planned_total_chapters > 0 { "season_stinger" } else { "season_stinger" });
    let suggested_ending_mode = if matches!(ending_raw.as_str(), "ongoing" | "season_stinger" | "season_warm" | "final_ending") {
        ending_raw
    } else {
        "season_stinger".into()
    };
    let suggested_total_chapters = raw
        .get("suggested_total_chapters")
        .and_then(Value::as_u64)
        .map(|n| (n as u32).clamp(0, 60))
        .unwrap_or(if profile.planned_total_chapters > 0 { profile.planned_total_chapters } else { 10 });

    DirectorRecommendation {
        recommended_genre_id: gs("recommended_genre_id", &profile.genre_id),
        recommended_genre_label: gs("recommended_genre_label", &profile.genre_label),
        recommended_sub_flavors: sub_flavors,
        narrative_framework_id: gs("narrative_framework_id", "tv_season_dual_track"),
        narrative_framework_label: gs("narrative_framework_label", "美剧双轨季播"),
        opening_strategy_id: gs("opening_strategy_id", "cold_open_flashback"),
        opening_strategy_label: gs("opening_strategy_label", "冷开场 + 马上轻倒叙补背景"),
        engine_dna,
        opening_curve,
        tone_summary: gs("tone_summary", "鲜活有趣、零阅读门槛、张弛有度"),
        reader_onboarding_plan: gs("reader_onboarding_plan", "前500字用日常常识呈现核心画面，紧接着自然补叙主角来历与人物关系，绝不堆陌生黑话。"),
        core_conflict_and_twist_seed: gs("core_conflict_and_twist_seed", "明确活人阻力与隐藏私心，每单元至少安排一次认知反转。"),
        suggested_ending_mode,
        suggested_total_chapters,
        ending_reason: gs("ending_reason", "10 章左右最适合完成首季主线闭环并留出第二季彩蛋。"),
        recommended_skills: rec_skills,
    }
}

/// 若项目尚未由用户提前生成 AI 导演定调卡，则在编译圣经前自动调用 LLM 路由定调（彻底替代死关键词路由）；
/// 若该项目尚未手动勾选任何 Skills，还会自动启用 LLM 推荐的 3~5 个最贴合 Skills。
pub async fn ensure_director_plan(
    client: &LLMClient,
    proj_dir: &Path,
    raw_setting: &str,
    profile: &CreationProfile,
    flavor_ids: &[String],
) -> Option<Value> {
    if let Some(existing) = &profile.director_plan {
        if existing.is_object() && !existing.as_object().is_some_and(|m| m.is_empty()) {
            return Some(existing.clone());
        }
    }
    let rec = recommend_director_setup(client, raw_setting, profile, flavor_ids).await.ok()?;
    let slug = proj_dir.file_name().and_then(|s| s.to_str()).unwrap_or("");
    if !slug.is_empty() && load_project_enabled_ids(&client.workspace_root, Some(proj_dir)).is_empty() {
        let ids: Vec<String> = rec.recommended_skills.iter().map(|s| s.id.clone()).collect();
        if !ids.is_empty() {
            let _ = set_project_enabled_skills(&client.workspace_root, slug, &ids);
        }
    }
    serde_json::to_value(rec).ok()
}

/// 将 `DirectorRecommendation`（或持久化 JSON）格式化为注入给总编圣经与小说主笔的柔性导演指南。
pub fn format_director_plan_prompt(plan: &Value) -> String {
    let gs = |k: &str| plan.get(k).and_then(Value::as_str).unwrap_or("").trim();
    let fw = gs("narrativeFrameworkLabel").if_empty_or(|| gs("narrative_framework_label"));
    let op = gs("openingStrategyLabel").if_empty_or(|| gs("opening_strategy_label"));
    let tone = gs("toneSummary").if_empty_or(|| gs("tone_summary"));
    let onboard = gs("readerOnboardingPlan").if_empty_or(|| gs("reader_onboarding_plan"));
    let twist = gs("coreConflictAndTwistSeed").if_empty_or(|| gs("core_conflict_and_twist_seed"));
    if fw.is_empty() && op.is_empty() && onboard.is_empty() {
        return String::new();
    }
    format!(
        "\n【AI 导演定调卡（请以本策划卡作为本书最高叙事指引）】：\n\
- 叙事骨架：{fw}\n\
- 开篇入戏法：{op}\n\
- 情绪与奇观调性：{tone}\n\
- 读者零门槛锚定方案：{onboard}\n\
- 活人阻力与反转种子：{twist}\n"
    )
}

trait StrExt<'a> {
    fn if_empty_or<F: FnOnce() -> &'a str>(self, f: F) -> &'a str;
}
impl<'a> StrExt<'a> for &'a str {
    fn if_empty_or<F: FnOnce() -> &'a str>(self, f: F) -> &'a str {
        if self.is_empty() { f() } else { self }
    }
}
