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

/// 平级题材预设元数据（按四大象限分组，仅作为语义标签交由 LLM 自主定调，绝不锁死硬编码引擎）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GenrePreset {
    pub id: String,
    pub group: String,
    pub label: String,
    pub recommended_orientation: String,
    pub summary: String,
}

/// 项目级创作基线配置（正交双轴 + 弹性风味混搭 + 三档完结 + AI 导演定调卡）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CreationProfile {
    /// 仅供转制使用，普通小说可不填。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub episode_length: Option<super::cut_length::CutLength>,
    /// User-selected adaptation. Absent for legacy projects.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adaptation_goal: Option<crate::novel::adaptation_goal::AdaptationGoal>,
    /// 题材标识（如 `"urban_light_fantasy"` / `"auto"` / `"custom"`）。
    pub genre_id: String,
    /// 题材显示名称或用户自定义题材描述。
    pub genre_label: String,
    /// 可选叠加风味标签（支持多题材/风味混搭，如 `["冷幽默反差", "美剧单元悬疑"]`）。
    #[serde(default)]
    pub sub_flavors: Vec<String>,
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
    /// 是否倾向聚焦常驻主场景（作为创作建议而非死锁）。
    pub scene_convergence: bool,
    /// 作品创作与出海输出目标语种：`"zh-CN"` | `"zh-TW"` | `"en"` | `"ja"` | `"ko"` | `"es"` | `"de"`。
    pub content_language: String,
    /// 计划完结总章数：`0` 表示无限连载；`>0`（如 `10`）表示规划整季闭环。
    #[serde(default)]
    pub planned_total_chapters: u32,
    /// 三档完结模式：`""` / `"ongoing"` | `"season_stinger"`（美剧式季终彩蛋）| `"season_warm"`（温情告一段落）| `"final_ending"`（彻底大结局）。
    #[serde(default)]
    pub ending_mode: String,
    /// AI 导演定调官输出的结构化策划卡（叙事骨架、开篇入戏法、读者锚点策略等），持久化供圣经与主笔直接读取。
    #[serde(default)]
    pub director_plan: Option<Value>,
}

impl Default for CreationProfile {
    fn default() -> Self {
        Self {
            genre_id: "auto".into(),
            genre_label: "✨ 智能匹配（按灵感自动定题材）".into(),
            sub_flavors: Vec::new(),
            orientation: "human_novel".into(),
            perspective: "third".into(),
            target_chapter_words: 3000,
            pacing_density: "balanced".into(),
            humor_weight: "witty".into(),
            scene_convergence: false,
            content_language: "zh-CN".into(),
            planned_total_chapters: 0,
            ending_mode: String::new(),
            director_plan: None, adaptation_goal: None, episode_length: None,
        }
    }
}

fn gp(id: &str, group: &str, label: &str, rec: &str, summary: &str) -> GenrePreset {
    GenrePreset { id: id.into(), group: group.into(), label: label.into(), recommended_orientation: rec.into(), summary: summary.into() }
}

/// 返回前端新建向导展示的 18 大平级题材母类 + 智能匹配（覆盖网文、漫剧、短剧与 IP 番剧全象限）。
pub fn get_genre_presets() -> Vec<GenrePreset> {
    vec![
        gp("auto", "auto", "✨ 智能匹配（推荐）", "human_novel", "由 AI 导演读懂你的灵感后自主定调，不强套死模板"),
        // 都市与现实象限
        gp("urban_light_fantasy", "urban", "都市轻奇幻·治愈奇谭", "ai_visual", "现代日常×温柔奇观、契约小店/奇妙伙伴、起承转合人情反转"),
        gp("street_suspense_comedy", "urban", "市井烟火·悬疑轻喜", "human_novel", "小人物算账博弈、生活反差包袱与接地气悬念"),
        gp("urban_romcom_youth", "urban", "都市轻喜·反差甜宠/青春", "human_novel", "双强搭档、欢喜冤家、校园日常与高情绪价值互动"),
        gp("industry_drama", "urban", "行业职场·专业爽剧", "human_novel", "医疗/律政/传媒/商业交锋，靠硬核专业与潜台词博弈取胜"),
        gp("urban_counterattack", "urban", "都市逆袭·豪门博弈", "human_novel", "身份落差、现实利益修罗场与高密度反转打脸"),
        gp("realistic_era", "urban", "现实情感·年代群像", "human_novel", "时代质感、家庭人情冷暖与强共鸣人物弧光"),
        // 悬疑与脑洞象限
        gp("crime_psychology", "suspense", "悬疑刑侦·人性博弈", "human_novel", "蛛丝马迹推理、多方心理拉扯与层层剥茧反转"),
        gp("infinite_flow_survival", "suspense", "无限流·副本智斗", "ai_visual", "高概念副本规则、信息差智斗破局与极限求生反转"),
        gp("time_loop_scifi", "suspense", "时间循环·高概念脑洞", "human_novel", "时间回溯/蝴蝶效应、记忆错位与层层叠叠的真相揭秘"),
        gp("rule_weird", "suspense", "规则怪谈·微恐解谜", "ai_visual", "反常规则压迫、认知错位解谜与克系奇观氛围"),
        // 奇幻、历史与科幻象限
        gp("eastern_xuanhuan", "fantasy_scifi", "东方玄幻·仙侠神魔", "ai_visual", "天地异象、宗门大道、法宝神通与境界碰撞"),
        gp("wuxia_mystery", "fantasy_scifi", "武侠江湖·诡道探案", "human_novel", "江湖恩怨、机关奇案、侠气冷幽默与利落打戏"),
        gp("urban_folklore", "fantasy_scifi", "国风志怪·民俗器物", "ai_visual", "民俗奇物、山海异客与现实交界"),
        gp("ancient_court", "fantasy_scifi", "古风权谋·历史架空/种田", "human_novel", "朝堂机锋、宅斗博弈、历史群像或基建种田爽感"),
        gp("western_fantasy", "fantasy_scifi", "西方奇幻·魔法史诗", "ai_visual", "秘术序列、巨龙遗迹、奇幻冒险与史诗世界观"),
        gp("superpower_action", "fantasy_scifi", "高燃异能·热血战斗", "ai_visual", "能力克制、快节奏高频交手与名场面爆发"),
        gp("scifi_mecha", "fantasy_scifi", "硬核科幻·赛博/星际废土", "ai_visual", "近未来赛博悬疑、星际探索或巨构机械生存奇观"),
        // IP 番剧与商业专属象限
        gp("pet_family_healing", "ip_special", "萌宠拟人·亲子治愈番", "ai_visual", "毛毡/绘本/动物家庭暖萌日常、微小反差喜剧与治愈成长"),
        gp("ip_brand_theater", "ip_special", "IP 创意短片·番外剧场", "ai_visual", "围绕既有 IP 角色展开的独立脑洞小剧场、周边故事或反套路创意片"),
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
        "【当前叙事与视觉导向：🌌 AI 视觉奇观导向（专为 AI 漫剧/短剧视听改编服务的强画面原著）】\n\
         - **每章必可拍铁律**：每章（对应 1 集 120s 漫剧）必须拥有 **1 个宏大/非现实视觉奇观舞台 + 1 场实打实的动作戏（追逐/抢夺/打斗/逃生/破次元异能特效爆发）**，严禁写出“坐在办公室/资料室/茶摊翻单据聊条款”的纯对话水章！\n\
         - **对手必须能追能打**：冲突必须视觉化、物理化、动作化（带着怪奇道具的对手、暴走异象、险境倒计时），绝不靠文书审批或签字扯皮推进主线；\n\
         - **动中对话 + 活人魅力**：开场 20% 保留零门槛人物来历、冷幽默反差与主角内心吐槽（MRU），中段 65% 全速切入视觉动作与高燃奇观，结尾 15% 落回现实代价笑点与一击毙命的视觉反转死卡！"
    } else {
        "【当前叙事与视觉导向：🎭 真人细腻小说导向】\n\
         - 核心重心：深挖人物前史与弧光、生活烟火气与人情反差、耐人寻味的潜台词机锋，以及读者的深度情感代入；\n\
         - 让奇幻或悬疑设定自然长在真实可信的人物处境、利益权衡与日常肌理之上。"
    };
    let scene_rule = if profile.scene_convergence {
        "场景参考建议：尽量围绕核心主场景聚焦推进，避免无意义零碎过场；但开篇倒叙、人物来历补叙或节奏呼吸可灵活切场。"
    } else {
        "场景调度自由：按剧情呼吸与奇观节奏自然切场，保证读者视角连贯清晰即可。"
    };

    let lang_directives = build_content_language_directives(&profile.content_language);
    let len_target = format_chapter_length_target(&profile.content_language, profile.target_chapter_words);
    let genre_line = if profile.genre_id.trim().is_empty() || profile.genre_id == "auto" {
        "严格忠于创作者原始灵感与所选风味标签（由你作为总编自主判断最贴合的叙事调性，绝不强套无关模板）"
    } else {
        profile.genre_label.as_str()
    };
    let flavor_line = if profile.sub_flavors.is_empty() {
        String::new()
    } else {
        format!("\n- 叠加风味标签：{}", profile.sub_flavors.join(" · "))
    };
    let finale_line = if profile.planned_total_chapters > 0 {
        let mode_label = match profile.ending_mode.as_str() {
            "final_ending" => "彻底大结局（100% 回收全部伏笔，不留悬念尾巴）",
            "season_warm" => "温情告一段落（收束本季主线，落回温暖新常态，留出开放成长空间）",
            _ => "美剧式季终告一段落（前 95% 彻底收束本季主线与伏笔，仅在末尾 120~200 字冷不丁抛出一枚第二季硬彩蛋）",
        };
        format!("\n- 【完结规划】：共 {} 章，完结方式：{}。", profile.planned_total_chapters, mode_label)
    } else {
        String::new()
    };

    format!(
        "{lang_directives}\n【作品题材基调】：{genre_line}{flavor_line}\n{orientation_rules}\n- 叙事人称：{pov}\n- 单章目标体量：约 {len_target}\n- 喜剧/情绪调性：{humor}\n- {scene_rule}{finale_line}"
    )
}

/// 将 `CreationProfile` 投影为影视改编/编导环节专用的精简指令。
/// 与普通小说 `build_profile_prompt_directives` 严格隔离：仅保留语种、题材基调、幽默权重与用户指定的奇观风格，
/// 剥离小说单章字数目标、每章固定 120s 奇观+打斗配额与整季完结章数规划。
pub fn build_screenplay_profile_directives(profile: &CreationProfile) -> String {
    let humor = match profile.humor_weight.as_str() {
        "serious" => "严肃正剧质感，克制冷峻，不强行插科打诨",
        "dense" => "高密度反差包袱与爽感节奏，自然落点",
        _ => "自然冷幽默与人物性格反差趣味，张弛有度",
    };
    let lang_directives = build_content_language_directives(&profile.content_language);
    let genre_line = if profile.genre_id.trim().is_empty() || profile.genre_id == "auto" {
        "忠于原稿语境与创作者原始风格，不强套固定模板"
    } else {
        profile.genre_label.as_str()
    };
    let flavor_line = if profile.sub_flavors.is_empty() {
        String::new()
    } else {
        format!("\n- 叠加风味标签：{}", profile.sub_flavors.join(" · "))
    };
    let spectacle_line = if profile.orientation == "ai_visual" {
        "\n- 视觉呈现偏好：创作者指定强视觉/奇观导向；当剧情包含异象或动作冲突时，清晰写出可见异常、正常参照与物理后果（按实际剧情发生呈现，不强加固定奇观或打斗配额）。"
    } else {
        "\n- 视觉呈现偏好：细腻写实表演导向，重人物处境、潜台词与物理因果。"
    };
    format!(
        "{lang_directives}\n【改编题材与调性】：{genre_line}{flavor_line}{spectacle_line}\n- 情绪/反差调性：{humor}"
    )
}

/// 根据当前章号、计划完结总章数与完结档位，生成倒计时收网或最终大结局指令。
pub fn build_finale_chapter_directive_with_mode(ch_num: u32, planned_total: u32, ending_mode: &str) -> String {
    if planned_total == 0 || ending_mode == "ongoing" {
        return String::new();
    }
    if ch_num >= planned_total {
        return match ending_mode {
            "final_ending" => format!(
                "【全书彻底大结局（第 {ch_num}/{planned_total} 章）】必须彻底兑现终局高潮、100% 回收前文所有大中小坑，交代核心人物最终归宿与成长弧光，给读者圆满、干净、不留烂尾悬念的真正大结局！"
            ),
            "season_warm" => format!(
                "【本季温情告一段落（第 {ch_num}/{planned_total} 章）】彻底收束本季主线与全部核心伏笔，让主角情感与生活落回温暖且焕然一新的常态，留出干净余味与未来继续冒险的开放空间（不强塞焦虑硬悬念）。"
            ),
            _ => format!(
                "【第一季/本阶段季终完结铁律（第 {ch_num}/{planned_total} 章 · 美剧式季终闭环）】前 95% 篇幅必须彻底兑现本季主线高潮、回收前文全部核心伏笔、让主角情感与成长落回温暖新常态，给出完整满足的真正完结感（绝不断章烂尾）；仅在全章尘埃落定后的最后 120~200 字，冷不丁落下一枚独立的「美剧式第二季彩蛋钩」（如远方神秘新角色露面/未知新物件或更大世界观信号），既不破坏本季完整性，又吊起下一季期待！"
            ),
        };
    }
    let left = planned_total.saturating_sub(ch_num);
    if planned_total >= 4 && left <= 2 {
        format!(
            "【收官倒计时指令（第 {ch_num}/{planned_total} 章，距本季收官仅剩 {left} 章）】停止开辟无关新支线！请全力收拢前文核心伏笔、引爆主线矛盾与认知反转，为第 {planned_total} 章收官做好蓄力！"
        )
    } else {
        format!("【篇幅进度锚点】全书共 {planned_total} 章，当前第 {ch_num}/{planned_total} 章，请按整体起承转合与伏笔节奏推进。")
    }
}

/// 兼容旧签名（默认按美剧式季终彩蛋收束）。
pub fn build_finale_chapter_directive(ch_num: u32, planned_total: u32) -> String {
    build_finale_chapter_directive_with_mode(ch_num, planned_total, "season_stinger")
}

/// 导入本地现成小说 `.txt` / `.md` 文本并自动按多语种章节标题切分建书。
pub fn import_external_novel(
    workspace_root: &std::path::Path,
    slug: &str,
    series_title: &str,
    raw_manuscript: &str,
    profile: CreationProfile,
) -> AppResult<ProjectOverview> {
    import_text(workspace_root, slug, series_title, raw_manuscript, profile, false)
}
/// A standalone text is one unit even if it contains headings such as "Chapter 2".
pub fn import_text(workspace_root: &std::path::Path, slug: &str, series_title: &str, raw_manuscript: &str,
    profile: CreationProfile, single: bool) -> AppResult<ProjectOverview> {
    let check_dir = resolve_project_dir(workspace_root, slug, false)?;
    if single && check_dir.exists() { return Err(AppError::exists("独立稿请使用新的项目标识，已保留原项目")); }
    if raw_manuscript.trim().is_empty() { return Err(AppError::invalid("原稿不能为空")); }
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
    if single || matches.is_empty() {
        let body = raw_manuscript.trim();
        if body.is_empty() {
            return Err(AppError::invalid("导入的小说文本不能为空"));
        }
        chapters.push((if single { series_title.trim() } else { "开篇" }.to_string(), body.to_string()));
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
