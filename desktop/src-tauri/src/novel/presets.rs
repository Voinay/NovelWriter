//! 正交创作预设与外部原稿导入 —— 解耦「故事题材（写什么）」与「叙事/呈现导向（怎么写）」。
//!
//! 核心不变量：
//! 1. 11 大题材全部平级开放，每个题材仅给出智能推荐导向（`ai_visual` 或 `human_novel`），绝不锁死组合；
//! 2. `CreationProfile` 持久化在 `project.json["creation_profile"]` 中，供立项、续写、美术与分镜全链路读取；
//! 3. 支持直接导入外部已有 `.txt` / `.md` 小说原稿按章切分建书。

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::novel::detail::{build_overview, ProjectOverview};
use crate::novel::languages::{
    build_content_language_directives, format_chapter_length_target,
};
use crate::novel::storage::{
    atomic_write_json, atomic_write_text, init_project_dir, read_json_opt, rebuild_manuscripts,
    utc_now_iso,
};
use crate::response::{AppError, AppResult};
use crate::security::path_policy::resolve_project_dir;

/// 平级题材预设元数据（含推荐导向但允许用户自由切换）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GenrePreset {
    pub id: String,
    pub label: String,
    pub recommended_orientation: String,
    pub summary: String,
}

/// 项目级创作基线配置（正交双轴 + 细粒度可调参数）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CreationProfile {
    /// 题材标识（如 `"eastern_xuanhuan"` / `"urban_folklore"` / `"custom"`）。
    pub genre_id: String,
    /// 题材显示名称或用户自定义题材描述。
    pub genre_label: String,
    /// 核心叙事与呈现导向：`"ai_visual"`（AI视觉奇观导向）或 `"human_novel"`（真人细腻小说导向）。
    pub orientation: String,
    /// 叙事视角：`"third"`（第三人称限制）或 `"first"`（第一人称代入）。
    pub perspective: String,
    /// 单章目标字数（1500 ~ 5000）。
    pub target_chapter_words: u32,
    /// 情节推进与转折密度：`"fast"` | `"balanced"` | `"immersive"`。
    pub pacing_density: String,
    /// 幽默与反差包袱浓度：`"serious"` | `"witty"` | `"dense"`。
    pub humor_weight: String,
    /// 是否将 80% 戏份收敛在 3~5 个高复用主场景内。
    pub scene_convergence: bool,
    /// 作品创作与出海输出目标语种：`"zh-CN"` | `"zh-TW"` | `"en"` | `"ja"` | `"ko"` | `"es"` | `"de"`。
    pub content_language: String,
}

impl Default for CreationProfile {
    fn default() -> Self {
        Self {
            genre_id: "auto".into(),
            genre_label: "✨ 智能匹配（按灵感自动定题材）".into(),
            orientation: "human_novel".into(),
            perspective: "third".into(),
            target_chapter_words: 3000,
            pacing_density: "balanced".into(),
            humor_weight: "witty".into(),
            scene_convergence: true,
            content_language: "zh-CN".into(),
        }
    }
}

/// 返回前端新建向导展示的题材预设目录（首项为智能匹配，避免默认题材污染灵感）。
pub fn get_genre_presets() -> Vec<GenrePreset> {
    vec![
        GenrePreset { id: "auto".into(), label: "✨ 智能匹配（推荐）".into(), recommended_orientation: "human_novel".into(), summary: "按你的灵感文本与口味标签自动匹配世界观，不强行套用其他题材".into() },
        GenrePreset { id: "street_suspense_comedy".into(), label: "市井烟火·悬疑轻喜".into(), recommended_orientation: "human_novel".into(), summary: "小人物算账博弈、生活反差包袱与接地气悬念".into() },
        GenrePreset { id: "urban_counterattack".into(), label: "都市逆袭·豪门职场".into(), recommended_orientation: "human_novel".into(), summary: "身份落差、现实利益修罗场与高密度打脸反转".into() },
        GenrePreset { id: "crime_psychology".into(), label: "悬疑刑侦·人性博弈".into(), recommended_orientation: "human_novel".into(), summary: "蛛丝马迹推理、多方心理拉扯与层层剥茧真相".into() },
        GenrePreset { id: "ancient_court".into(), label: "古风宅斗·朝堂权谋".into(), recommended_orientation: "human_novel".into(), summary: "礼法暗箭、台词潜台词机锋与宿命权衡".into() },
        GenrePreset { id: "realistic_era".into(), label: "现实情感·年代故事".into(), recommended_orientation: "human_novel".into(), summary: "时代质感、家庭人情冷暖与强共鸣人物弧光".into() },
        GenrePreset { id: "eastern_xuanhuan".into(), label: "东方玄幻·仙侠神魔".into(), recommended_orientation: "ai_visual".into(), summary: "天地异象、宗门大道、法宝神通与境界碰撞（亦可切真人细腻凡人流）".into() },
        GenrePreset { id: "western_fantasy".into(), label: "西方奇幻·魔法史诗".into(), recommended_orientation: "ai_visual".into(), summary: "秘术序列、巨龙遗迹、诡秘法则与奇观冒险".into() },
        GenrePreset { id: "scifi_mecha".into(), label: "科幻末世·废土机甲".into(), recommended_orientation: "ai_visual".into(), summary: "极端生存法则、巨构机械奇观与高燃危机突围".into() },
        GenrePreset { id: "rule_weird".into(), label: "规则怪谈·异兽克系".into(), recommended_orientation: "ai_visual".into(), summary: "诡异认知冲击、怪诞生物外观压迫与生死破局".into() },
        GenrePreset { id: "urban_folklore".into(), label: "国风志怪·器物奇谭".into(), recommended_orientation: "ai_visual".into(), summary: "民俗奇物、山海异客与现实交界（切真人重烟火温情，切AI重异兽奇观）".into() },
        GenrePreset { id: "superpower_action".into(), label: "高燃异能·热血战斗".into(), recommended_orientation: "ai_visual".into(), summary: "能力克制、快节奏高频交手与名场面爆发".into() },
    ]
}

/// 读取项目已保存的 `CreationProfile`（兼容旧项目回退推导）。
pub fn load_creation_profile(proj_dir: &std::path::Path, bible: &Value) -> CreationProfile {
    if let Some(meta) = read_json_opt(&proj_dir.join("project.json")) {
        if let Some(cp) = meta.get("creation_profile") {
            if let Ok(parsed) = serde_json::from_value::<CreationProfile>(cp.clone()) {
                return parsed;
            }
        }
    }
    let mut fallback = CreationProfile::default();
    if let Some(gt) = bible.get("genre_and_tone").and_then(Value::as_str) {
        if !gt.trim().is_empty() {
            fallback.genre_label = gt.trim().to_string();
        }
    }
    fallback
}

/// 将 `CreationProfile` 编译为注入给总编、小说主笔和分镜师的差异化硬指令。
pub fn build_profile_prompt_directives(profile: &CreationProfile) -> String {
    let pov = if profile.perspective == "first" {
        "第一人称（“我”）强代入叙事视角"
    } else {
        "第三人称限制视角（紧贴主角感官与行动）"
    };
    let humor = match profile.humor_weight.as_str() {
        "serious" => "严肃正剧质感，克制冷峻，不强行插科打诨",
        "dense" => "高密度反差包袱与爽感节奏，每场戏必有亮眼趣味点",
        _ => "自然冷幽默与人物性格反差趣味，张弛有度",
    };
    let orientation_rules = if profile.orientation == "ai_visual" {
        "【当前叙事与视觉导向：🌌 AI 视觉奇观导向】\n\
         - 核心重心：强化快速密集的情节转折、宏大空间与环境异变奇观、异兽/生物/法器/关键道具的具象视觉外观细节、以及干净利落的人物动作交锋；\n\
         - 严禁慢热冗长的站桩聊天或纯脑内纠结内耗，把等级压迫、危机感与规则碰撞全部外化为极强画面冲击力的视觉动作场面。"
    } else {
        "【当前叙事与视觉导向：🎭 真人细腻小说导向】\n\
         - 核心重心：深挖人物弧光与微妙情绪变化、生活烟火气与人情世故细节、耐人寻味的对话潜台词机锋、以及心理拉扯与读者强代入感；\n\
         - 严禁假大空的口号式特效堆砌，让奇幻或悬疑设定自然长在真实可信的人物处境、利益权衡与日常肌理之上。"
    };
    let scene_rule = if profile.scene_convergence {
        "单章场景预算硬锁：每章严格控制在 1～2 个主场景地点，主冲突现场必须占全章 ≥ 65% 篇幅，严禁 3 个及以上无因果走马灯切场。"
    } else {
        "场景调度约束：允许随剧情推进展开新场景，但单章仍应聚焦主冲突，避免零碎水过场。"
    };

    let lang_directives = build_content_language_directives(&profile.content_language);
    let len_target = format_chapter_length_target(&profile.content_language, profile.target_chapter_words);
    let genre_line = if profile.genre_id.trim().is_empty() || profile.genre_id == "auto" {
        "严格忠于创作者原始灵感与所选口味标签（严禁擅自强塞国风志怪、青铜篆文、废土机甲等无关题材元素）"
    } else {
        profile.genre_label.as_str()
    };

    format!(
        "{lang_directives}\n【作品题材基调】：{genre_line}\n{orientation_rules}\n- 叙事人称：{pov}\n- 单章目标体量：约 {len_target}\n- 喜剧/情绪调性：{humor}\n- {scene_rule}"
    )
}

/// 导入本地现成小说 `.txt` / `.md` 文本并自动按多语种章节标题切分建书。
pub fn import_external_novel(
    workspace_root: &std::path::Path,
    slug: &str,
    series_title: &str,
    raw_manuscript: &str,
    profile: CreationProfile,
) -> AppResult<ProjectOverview> {
    let check_dir = resolve_project_dir(workspace_root, slug, false)?;
    if check_dir.join("chapters").join("ch_001.md").is_file() {
        return Err(AppError::exists("该项目标识已存在正文，请更换一个新的项目英文标识"));
    }
    let proj_dir = init_project_dir(workspace_root, slug)?;
    let split_re = Regex::new(
        r"(?im)^(?:#+\s*)?(?:第[一二三四五六七八九十百千0-9]+[章集回話话]|제?\s*[0-9]+\s*[화장]|(?:Chapter|Episode|Capítulo|Capitulo|Episodio|Kapitel|Folge)\s+[0-9IVXLC]+)[^\n]*$",
    )
    .unwrap();

    let mut chapters: Vec<(String, String)> = Vec::new();
    let matches: Vec<_> = split_re.find_iter(raw_manuscript).collect();
    if matches.is_empty() {
        let body = raw_manuscript.trim();
        if body.is_empty() {
            return Err(AppError::invalid("导入的小说文本不能为空"));
        }
        chapters.push(("开篇".to_string(), body.to_string()));
    } else {
        for (idx, m) in matches.iter().enumerate() {
            let title_line = m.as_str().trim().trim_start_matches('#').trim().to_string();
            let start = m.end();
            let end = matches.get(idx + 1).map(|nm| nm.start()).unwrap_or(raw_manuscript.len());
            let body = raw_manuscript[start..end].trim().to_string();
            if !body.is_empty() {
                chapters.push((title_line, body));
            }
        }
    }

    let mut plans = Vec::new();
    for (i, (title, body)) in chapters.iter().take(50).enumerate() {
        let num = (i + 1) as u32;
        atomic_write_text(
            &proj_dir.join("chapters").join(format!("ch_{num:03}.md")),
            &format!("{body}\n"),
        )?;
        plans.push(json!({
            "chapter_num": num,
            "title": title,
            "scene_1_detail": "外部导入原稿章节",
            "scene_2_detail": "",
            "comedy_and_payoff_highlight": "",
            "chapter_end_hook": ""
        }));
    }

    let clean_title = if series_title.trim().is_empty() { slug } else { series_title.trim() };
    let bible = json!({
        "series_title": clean_title,
        "genre_and_tone": profile.genre_label,
        "narrative_voice_guide": build_profile_prompt_directives(&profile),
        "logline": format!("《{clean_title}》导入原稿项目（共 {} 章）", plans.len()),
        "ch1_opening_forbidden_terms": [],
        "forbidden_premature_spoilers": [],
        "show_dont_tell_playbook": [],
        "characters": [],
        "chapters_plan": plans
    });
    atomic_write_json(&proj_dir.join("story_bible.json"), &bible)?;

    let mut meta = read_json_opt(&proj_dir.join("project.json")).unwrap_or_else(|| json!({"slug": slug}));
    meta["creation_profile"] = serde_json::to_value(&profile).unwrap_or_else(|_| json!({}));
    meta["updated_at"] = json!(utc_now_iso());
    atomic_write_json(&proj_dir.join("project.json"), &meta)?;

    rebuild_manuscripts(&proj_dir)?;
    build_overview(&proj_dir).ok_or_else(|| AppError::io("导入成功但读取项目摘要失败"))
}
