//! 字节豆包 `doubao-tts-2.0` 与 MiniMax `speech-2.8-hd` 全方言 + 海外多语种（英/日/韩/德/西）音色目录。
//!
//! 覆盖范围：
//! 1. 🇨🇳 中文普通话与各地方言（东北、川渝、京味、粤语广普、台湾腔、天津、中原/陕北等）；
//! 2. 🌍 海外多语种（英语 English、日语 日本語、韩语 한국어、德语 Deutsch、西班牙语 Español），适配出海短剧与外语角色；
//! 3. 自动推导 MiniMax `language_boost` 与分镜发声括号母语锁。

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::Path;

use crate::novel::llm::LLMClient;
use crate::novel::storage::{atomic_write_json, read_json_opt, utc_now_iso};
use crate::response::AppResult;

/// 单条标准音色条目元数据（含分组与语种标识）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VoicePreset {
    pub id: String,
    pub label: String,
    pub gender: String,
    pub dialect: String,
    pub group: String,
    pub persona: String,
}

/// 可选语种/方言快捷标签（供角色卡与自建音色库统一选择，也支持手填其他语种）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LanguageDialectOption {
    pub tag: String,
    pub category: String,
    pub language_boost: String,
}

/// 返回给前端的双平台完整音色目录与多语种/方言字典。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceCatalogBundle {
    pub doubao_tts2: Vec<VoicePreset>,
    pub minimax_speech28: Vec<VoicePreset>,
    pub supported_languages: Vec<LanguageDialectOption>,
}

fn preset(id: &str, label: &str, gender: &str, dialect: &str, group: &str, persona: &str) -> VoicePreset {
    VoicePreset {
        id: id.into(),
        label: label.into(),
        gender: gender.into(),
        dialect: dialect.into(),
        group: group.into(),
        persona: persona.into(),
    }
}

/// 根据角色的 `language_or_dialect` 推导 MiniMax `speech-2.8-hd` 的 `language_boost` 参数。
pub fn infer_minimax_language_boost(tag: &str) -> &'static str {
    let lower = tag.to_ascii_lowercase();
    if tag.contains("粤") || tag.contains("广东") || tag.contains("广普") || lower.contains("cantonese") {
        "Chinese,Yue"
    } else if tag.contains("英") || lower.contains("english") {
        "English"
    } else if tag.contains("日") || lower.contains("japanese") {
        "Japanese"
    } else if tag.contains("韩") || lower.contains("korean") {
        "Korean"
    } else if tag.contains("德") || lower.contains("german") || lower.contains("deutsch") {
        "German"
    } else if tag.contains("西班牙") || tag.contains("西语") || lower.contains("spanish") || lower.contains("espanol") {
        "Spanish"
    } else if tag.contains("中") || tag.contains("话") || tag.contains("腔") {
        "Chinese"
    } else {
        "auto"
    }
}

/// 获取双平台中文全方言 + 英/日/韩/德/西多语种预设目录。
pub fn get_voice_catalogs() -> VoiceCatalogBundle {
    let doubao_tts2 = vec![
        // 🇨🇳 中文普通话与各地方言
        preset("zh_male_beijingxiaoye_emo_v2_mars_bigtts", "🇨🇳 京味贫嘴小爷·多情感 (男青)", "male", "中文·京味市井腔", "chinese_dialect", "贫嘴男主、胡同小爷、机灵账房"),
        preset("zh_male_yangguangqingnian_emo_v2_mars_bigtts", "🇨🇳 清爽阳光青年·多情感 (男青)", "male", "中文·普通话", "chinese_dialect", "温和男主、青年学者、清爽少年"),
        preset("zh_male_lengkugege_emo_v2_mars_bigtts", "🇨🇳 清冷克制低沉男声·多情感", "male", "中文·普通话", "chinese_dialect", "木灵、高冷剑修、掌眼先生"),
        preset("zh_male_dongbeilaotie_mars_bigtts", "🇨🇳 地道东北老铁·大碴子男声", "male", "中文·东北话", "chinese_dialect", "东北吹手、豪爽汉子、搞笑搭档"),
        preset("zh_female_dongbeichuanmei_mars_bigtts", "🇨🇳 爽朗东北大妞·方言女声", "female", "中文·东北话", "chinese_dialect", "东北老板娘、直爽女配"),
        preset("zh_female_chuanmeizi_mars_bigtts", "🇨🇳 麻辣川渝妹子·四川话女声", "female", "中文·川渝话", "chinese_dialect", "泼辣女主、川味火锅老板娘"),
        preset("zh_male_chuanwaizi_mars_bigtts", "🇨🇳 巴适川渝老哥·四川话男声", "male", "中文·川渝话", "chinese_dialect", "江湖茶客、川渝市井小哥"),
        preset("zh_male_guangzhou_mars_bigtts", "🇨🇳 岭南粤语/广普·世故男声", "male", "中文·粤语广普", "chinese_dialect", "岭南风水师、港风大佬、茶餐厅老板"),
        preset("zh_female_wanqudashu_mars_bigtts", "🇨🇳 湾区粤语/广普·干练女声", "female", "中文·粤语广普", "chinese_dialect", "港圈女高管、粤语女警"),
        preset("zh_female_wanwanxiaohe_moon_bigtts", "🇨🇳 温婉台腔/柔美少女女声", "female", "中文·台湾腔", "chinese_dialect", "甜妹、温柔学姐、反差客服腔"),
        preset("zh_male_tianjindougen_mars_bigtts", "🇨🇳 天津卫逗哏·相声腔男声", "male", "中文·天津话", "chinese_dialect", "市井包袱王、出租车大哥"),
        preset("zh_male_yuanboxiaoshu_moon_bigtts", "🇨🇳 沧桑沙哑老叔/老家主", "male", "中文·普通话", "chinese_dialect", "豪门老太爷、老掌柜、宗门长老"),
        preset("zh_male_aojiaobazong_moon_bigtts", "🇨🇳 低沉强势世故男声", "male", "中文·普通话", "chinese_dialect", "幕后反派、豪门家主、权谋对手"),
        preset("zh_female_shuangkuaisisi_emo_v2_mars_bigtts", "🇨🇳 清冷利落毒舌女声·多情感", "female", "中文·普通话", "chinese_dialect", "飒爽女主、干练搭档、都市酷姐"),
        preset("zh_female_gaolengyujie_moon_bigtts", "🇨🇳 高冷低沉御姐·冷冽女声", "female", "中文·普通话", "chinese_dialect", "成熟冷面反派、资深执行官、危险女猎手、宗门女首领"),
        preset("zh_female_popo_mars_bigtts", "🇨🇳 市井碎嘴主母/长辈女声", "female", "中文·普通话", "chinese_dialect", "豪门二太、包租婆、街坊大妈"),
        // 🌍 海外多语种（英语 / 日语 / 韩语 / 德语 / 西班牙语）
        preset("en_male_adam_mars_bigtts", "🌍 English · 美式低沉磁性男声 (Adam)", "male", "英语 (English)", "multilingual", "出海霸总、欧美男主、跨国特工"),
        preset("en_female_sarah_mars_bigtts", "🌍 English · 美式自然都市女声 (Sarah)", "female", "英语 (English)", "multilingual", "出海女主、国际记者、外企高管"),
        preset("ja_male_haruto_mars_bigtts", "🌍 日本語 · 日语清朗青年男声 (Haruto)", "male", "日语 (日本語)", "multilingual", "日系少年、热血番男主、日本财阀"),
        preset("ja_female_aoi_mars_bigtts", "🌍 日本語 · 日语灵动少女/女青 (Aoi)", "female", "日语 (日本語)", "multilingual", "日系女主、动漫元气少女"),
        preset("ko_male_minho_mars_bigtts", "🌍 한국어 · 韩语深情都市男声 (Minho)", "male", "韩语 (한국어)", "multilingual", "韩剧财阀男主、都市精英"),
        preset("ko_female_jiyeon_mars_bigtts", "🌍 한국어 · 韩语清亮都市女声 (Jiyeon)", "female", "韩语 (한국어)", "multilingual", "韩系女主、复仇千金"),
        preset("es_male_carlos_mars_bigtts", "🌍 Español · 西班牙语热情男声 (Carlos)", "male", "西班牙语 (Español)", "multilingual", "拉美出海短剧男主、西语硬汉"),
        preset("es_female_lucia_mars_bigtts", "🌍 Español · 西班牙语戏剧张力女声 (Lucia)", "female", "西班牙语 (Español)", "multilingual", "拉美出海短剧女主、西语名媛"),
        preset("de_male_lukas_mars_bigtts", "🌍 Deutsch · 德语沉稳理性男声 (Lukas)", "male", "德语 (Deutsch)", "multilingual", "德国工程师、欧洲贵族、严谨学者"),
        preset("de_female_hanna_mars_bigtts", "🌍 Deutsch · 德语知性干练女声 (Hanna)", "female", "德语 (Deutsch)", "multilingual", "欧洲法庭律师、德语女高管"),
    ];

    let minimax_speech28 = vec![
        // 🇨🇳 中文音色
        preset("male-qn-qingse", "🇨🇳 青涩接地气青年男声", "male", "中文·普通话", "chinese_dialect", "打工人男主、接地气少年"),
        preset("male-qn-jingying", "🇨🇳 沉稳冷峻青年精英男声", "male", "中文·普通话", "chinese_dialect", "冷面高人、掌眼先生、剑修"),
        preset("male-qn-badao", "🇨🇳 张扬浑厚低音男声", "male", "中文·普通话", "chinese_dialect", "霸主、硬汉吹手、强势反派"),
        preset("audiobook_male_2", "🇨🇳 沧桑威严烟嗓老者", "male", "中文·普通话", "chinese_dialect", "老太爷、风水老先生、守夜人"),
        preset("Cantonese_ProfessionalHostMale", "🇨🇳 地道粤语成熟男声", "male", "中文·粤语广普", "chinese_dialect", "粤语大佬、岭南大师"),
        preset("Cantonese_GentleLady", "🇨🇳 地道粤语温婉女声", "female", "中文·粤语广普", "chinese_dialect", "港风女主、粤语名媛"),
        preset("female-shaonv", "🇨🇳 清脆灵动少女音", "female", "中文·普通话", "chinese_dialect", "年轻女主、古灵精怪搭档"),
        preset("female-yujie", "🇨🇳 清冷毒舌御姐音", "female", "中文·普通话", "chinese_dialect", "水灵、强势女主、冷艳宗主"),
        preset("female-chengshu", "🇨🇳 成熟艳丽主母女声", "female", "中文·普通话", "chinese_dialect", "豪门二太、主母、沉稳女配"),
        // 🌍 海外多语种（配合 language_boost 原生支持英/日/韩/德/西发音）
        preset("English_Trustworthy_Man", "🌍 English · 磁性沉稳英语男声", "male", "英语 (English)", "multilingual", "欧美男主、跨国总裁"),
        preset("English_Expressive_Narrator", "🌍 English · 戏剧表现力英语女声", "female", "英语 (English)", "multilingual", "欧美女主、悬疑旁白"),
        preset("Japanese_ColdQueen", "🌍 日本語 · 日语清冷御姐/女青", "female", "日语 (日本語)", "multilingual", "日系高冷女主"),
        preset("Japanese_GentleButler", "🌍 日本語 · 日语沉稳青年男声", "male", "日语 (日本語)", "multilingual", "日系男主、执事/财阀"),
        preset("Korean_SweetGirl", "🌍 한국어 · 韩语自然女声", "female", "韩语 (한국어)", "multilingual", "韩剧女主"),
        preset("Korean_CalmGentleman", "🌍 한국어 · 韩语低沉男声", "male", "韩语 (한국어)", "multilingual", "韩剧财阀男主"),
        preset("Spanish_RomanticMale", "🌍 Español · 西班牙语深情男声", "male", "西班牙语 (Español)", "multilingual", "拉美短剧男主"),
        preset("Spanish_ConfidentWoman", "🌍 Español · 西班牙语张力女声", "female", "西班牙语 (Español)", "multilingual", "拉美短剧女主"),
        preset("German_DeepMale", "🌍 Deutsch · 德语浑厚男声 (配合German增强)", "male", "德语 (Deutsch)", "multilingual", "德语男性角色"),
        preset("German_ClearFemale", "🌍 Deutsch · 德语清晰女声 (配合German增强)", "female", "德语 (Deutsch)", "multilingual", "德语女性角色"),
    ];

    let supported_languages = vec![
        LanguageDialectOption { tag: "中文·普通话".into(), category: "中文与方言".into(), language_boost: "Chinese".into() },
        LanguageDialectOption { tag: "中文·东北话".into(), category: "中文与方言".into(), language_boost: "Chinese".into() },
        LanguageDialectOption { tag: "中文·川渝话".into(), category: "中文与方言".into(), language_boost: "Chinese".into() },
        LanguageDialectOption { tag: "中文·京味市井腔".into(), category: "中文与方言".into(), language_boost: "Chinese".into() },
        LanguageDialectOption { tag: "中文·粤语广普".into(), category: "中文与方言".into(), language_boost: "Chinese,Yue".into() },
        LanguageDialectOption { tag: "中文·台湾腔".into(), category: "中文与方言".into(), language_boost: "Chinese".into() },
        LanguageDialectOption { tag: "中文·天津话".into(), category: "中文与方言".into(), language_boost: "Chinese".into() },
        LanguageDialectOption { tag: "中文·西北/中原方言".into(), category: "中文与方言".into(), language_boost: "Chinese".into() },
        LanguageDialectOption { tag: "英语 (English)".into(), category: "海外多语种".into(), language_boost: "English".into() },
        LanguageDialectOption { tag: "日语 (日本語)".into(), category: "海外多语种".into(), language_boost: "Japanese".into() },
        LanguageDialectOption { tag: "韩语 (한국어)".into(), category: "海外多语种".into(), language_boost: "Korean".into() },
        LanguageDialectOption { tag: "德语 (Deutsch)".into(), category: "海外多语种".into(), language_boost: "German".into() },
        LanguageDialectOption { tag: "西班牙语 (Español)".into(), category: "海外多语种".into(), language_boost: "Spanish".into() },
    ];

    VoiceCatalogBundle {
        doubao_tts2,
        minimax_speech28,
        supported_languages,
    }
}

/// 智能编译全角色音色设定与捏音色 Prompt（自动合并 `styled_assets` 全量角色并识别方言/外语）。
pub async fn compile_voice_cast(
    client: &LLMClient,
    proj_dir: &Path,
    bible: &Value,
    styled_assets: Option<&Value>,
) -> AppResult<Value> {
    let catalog = get_voice_catalogs();
    let roster_source = styled_assets
        .and_then(|s| s.get("character_sheets"))
        .unwrap_or_else(|| bible.get("characters").unwrap_or(&Value::Null));

    let existing_cast = read_json_opt(&proj_dir.join("drama").join("voice_casting.json"));
    let mut locked_by_id: std::collections::HashMap<String, Value> = std::collections::HashMap::new();
    if let Some(arr) = existing_cast.as_ref().and_then(|v| v.get("characters")).and_then(Value::as_array) {
        for ch in arr {
            let is_locked = ch.get("ip_locked").and_then(Value::as_bool) == Some(true)
                || ch.pointer("/local_reference_audio/rel_path").and_then(Value::as_str).is_some_and(|s| !s.trim().is_empty());
            if is_locked {
                if let Some(cid) = ch.get("character_id").and_then(Value::as_str) {
                    locked_by_id.insert(cid.to_string(), ch.clone());
                }
            }
        }
    }

    let sys = "你是资深影视声音导演与 Voice Design 声学架构师（精通 Qwen3-TTS / MiniMax / Breeze / ElevenLabs 声音设计）。请为【本书专属旁白（`char-narrator`）】及每位角色完成高复现、不抽卡的 7 维声学声音设定：\n\
0. **数组第 1 条必须输出 `character_id: \"char-narrator\"`, `name: \"旁白\"`, `role: \"旁白 / 讲述人\"`, `is_narrator: true`**：必须按本书题材与叙事腔调量身定制旁白的精确声龄、音区、纹理与语速（严禁套用万能模板），其 `primary_timbre_line` 须贴合本书氛围（25~40字自然讲述句）；\n\
1. 准确标注每位角色的 `gender_age`（如“24岁女”“22岁女”“45岁男”）与口音/语种 `language_or_dialect`（如“中文·普通话”“中文·东北话”“中文·京味市井腔”“英语 (English)”）；\n\
2. 严格按【专业 7 维声学 Voice Design 黄金公式】撰写 `voice_design_prompt`（38~85 字自然完整句，大幅收敛随机性）：\n\
   公式：`[精确声龄与性别]，[口音背景]，[音高音区(低音区/中低音区/中音区/中高音区)]。[声带纹理与共鸣位(胸腔共鸣/口腔前部共鸣/颗粒感/柔和气声比例)]，[咬字松紧]。[语速节奏与句尾语调走向(句尾自然下沉/句尾微翘)]，[演播或电影对话语境]。`\n\
   【四大严禁】：①严禁写数字音效词（混响/回声/reverb/echo/电话滤波/底噪）；②严禁写否定词（如“不要刺耳”“无混响”“不喊叫”）；③严禁写剧情梗、职业职能总结、引号示范台词或视觉外貌；④严禁塞入互相冲突的双重情绪；⑤提示词语言须与台词语言一致。\n\
   优质示例：“24岁年轻女性，标准普通话，偏中低音区。声线清冷干爽带极轻颗粒质感，发声靠中下胸腔共鸣、气声克制，咬字利落分明。语速沉稳克制，句尾自然收沉，如同都市悬疑电影女主的近距离冷静对白。” / “21岁年轻女孩，标准普通话，偏中高音区。声线清透明亮带轻柔空气感气声，口腔前部共鸣，吐字灵动轻巧。语速偏快有弹性，句尾微微上扬带笑意，如同日系青春电影女主的自然对话。”。\n\
3. 从给定音色库挑选与性别严格一致的 `doubao_voice_id` 与 `minimax_voice_id`；\n\
4. 为角色设计 1 句纯口语试音台词 `primary_timbre_line`（18~35字，必须是角色直接开口说出的自然原话，严禁文学旁白或括号说明），且**台词语气、句式与情绪能量必须与角色人设严格匹配**（例如冷面/严肃/成熟低音角色必须写短促、冷静、低能量的克制命令或判断句，严禁写成轻松寒暄或元气聊天导致克隆参考声纹音高跑偏！）。\n\
严格输出单个 JSON Object：\n\
{\"characters\": [{\"character_id\": \"char-narrator\", \"name\": \"旁白\", \"role\": \"旁白 / 讲述人\", \"is_narrator\": true, \"gender_age\": str, \"language_or_dialect\": str, \"voice_design_prompt\": str, \"singing_vocal_tags\": str, \"doubao_voice_id\": str, \"minimax_voice_id\": str, \"speed\": 1.0, \"primary_timbre_line\": str}]}";

    let user = format!(
        "【全剧角色名册】：\n{}\n\n【故事圣经补充】：\n{}\n\n【可用双平台音色目录】：\n{}",
        serde_json::to_string_pretty(roster_source).unwrap_or_default(),
        serde_json::to_string_pretty(bible).unwrap_or_default(),
        serde_json::to_string_pretty(&catalog).unwrap_or_default()
    );
    let voice_skills = proj_dir
        .parent()
        .and_then(Path::parent)
        .map(|ws| crate::drama::episode_context::build_voice_casting_skills(ws, proj_dir).0)
        .unwrap_or_default();
    let sys_with_skills = format!("{sys}{voice_skills}");
    let raw = client.call_json("reasoning", "drama_voice_cast", &sys_with_skills, &user, Some(7800)).await?;
    let mut sheet_gender_by_id: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    if let Some(arr) = styled_assets.and_then(|s| s.get("character_sheets")).and_then(Value::as_array) {
        for ch in arr {
            if let (Some(id), Some(ga)) = (ch.get("asset_id").and_then(Value::as_str), ch.get("gender_age").and_then(Value::as_str)) {
                if !ga.trim().is_empty() { sheet_gender_by_id.insert(id.to_string(), ga.trim().to_string()); }
            }
        }
    }

    let mut out_chars = Vec::new();
    if let Some(arr) = raw.get("characters").and_then(Value::as_array) {
        for (idx, c) in arr.iter().enumerate() {
            let cid = c.get("character_id").and_then(Value::as_str).unwrap_or(&format!("char-{:03}", idx + 1)).to_string();
            let lang = c.get("language_or_dialect").and_then(Value::as_str).unwrap_or("中文·普通话");
            let primary = c.get("primary_timbre_line").and_then(Value::as_str).unwrap_or("先把规矩摆在桌面上讲清楚。");
            let speed = c.get("speed").and_then(Value::as_f64).unwrap_or(1.0);
            let is_narr = cid == "char-narrator"
                || c.get("is_narrator").and_then(Value::as_bool).unwrap_or(false)
                || matches!(c.get("name").and_then(Value::as_str).unwrap_or("").trim(), "旁白" | "叙述" | "叙述者" | "Narrator");
            let locked = locked_by_id.get(&cid);
            let final_lang = locked.and_then(|l| l.get("language_or_dialect")).and_then(Value::as_str).filter(|s| !s.trim().is_empty()).unwrap_or(lang);
            let final_prompt = locked.and_then(|l| l.get("voice_design_prompt")).and_then(Value::as_str).filter(|s| !s.trim().is_empty()).unwrap_or_else(|| c.get("voice_design_prompt").and_then(Value::as_str).unwrap_or(""));
            let gender_age = sheet_gender_by_id.get(&cid).map(String::as_str)
                .or_else(|| c.get("gender_age").and_then(Value::as_str))
                .unwrap_or("");
            let is_female = gender_age.contains('女') || gender_age.to_ascii_lowercase().contains("female");
            let default_doubao = if is_female { "zh_female_shuangkuaisisi_emo_v2_mars_bigtts" } else { "zh_male_yangguangqingnian_emo_v2_mars_bigtts" };
            let default_mm = if is_female { "female-yujie" } else { "male-qn-qingse" };
            let mut card = json!({
                "character_id": if is_narr { "char-narrator".to_string() } else { cid.clone() },
                "name": if is_narr { "旁白" } else { c.get("name").and_then(Value::as_str).unwrap_or("角色") },
                "role": c.get("role").and_then(Value::as_str).unwrap_or(if is_narr { "旁白 / 讲述人" } else { "" }),
                "is_narrator": is_narr,
                "ip_locked": locked.is_some(),
                "gender_age": gender_age,
                "dialect_tag": final_lang,
                "language_or_dialect": final_lang,
                "voice_design_prompt": final_prompt,
                "singing_vocal_tags": c.get("singing_vocal_tags").and_then(Value::as_str).unwrap_or("cinematic expressive vocal"),
                "doubao_tts_2_0": { "voice_id": c.get("doubao_voice_id").and_then(Value::as_str).unwrap_or(default_doubao), "voice_label": final_lang, "speed": speed },
                "minimax_speech_2_8": { "voice_id": c.get("minimax_voice_id").and_then(Value::as_str).unwrap_or(default_mm), "voice_label": final_lang, "speed": speed, "emotion": "neutral" },
                "voice_samples": {
                    "primary_timbre": { "clip_id": format!("voice-{cid}-timbre"), "kind": "timbre", "label": "主干参考声纹", "minimax_emotion": "neutral", "vocal_bracket": format!("（{final_lang}口音）"), "transcript": primary },
                    "emotion_clips": []
                }
            });
            if let Some(audio) = locked.and_then(|l| l.get("local_reference_audio")).filter(|v| !v.is_null()) {
                card["local_reference_audio"] = audio.clone();
            }
            out_chars.push(card);
        }
    }

    let doc = json!({
        "schema_version": "nw-voice-cast/2.0",
        "generated_at": utc_now_iso(),
        "series_title": bible.get("series_title").cloned().unwrap_or_else(|| json!("")),
        "characters": out_chars
    });
    atomic_write_json(&proj_dir.join("drama").join("voice_casting.json"), &doc)?;
    Ok(doc)
}
