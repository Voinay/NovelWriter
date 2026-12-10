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
use crate::novel::storage::{atomic_write_json, utc_now_iso};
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
        preset("zh_female_shuangkuaisisi_emo_v2_mars_bigtts", "🇨🇳 清冷利落毒舌女声·多情感", "female", "中文·普通话", "chinese_dialect", "飒爽女主、古井水灵、御姐"),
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

    let sys = "你是资深多语种与全方言影视声音设计师。请为【本书专属旁白（`char-narrator`）】及每位角色完成稳定、可直接用于 Voice Design 捏音色的声音设定：\n\
0. **数组第 1 条必须输出 `character_id: \"char-narrator\"`, `name: \"旁白\"`, `role: \"旁白 / 讲述人\"`, `is_narrator: true`**：必须根据本书的题材类型（`genre_and_tone`）、叙事腔调（`narrative_voice_guide`）与主角视角量身定制旁白的性别、年龄段、音色质感与语速节奏（严禁套用千篇一律的万能模板！例如：西幻/悬疑/权谋宜用沉稳克制带电影讲述感的男声或清冷知性女声，民俗恐怖宜用低沉微哑、缓缓道来的讲书人，女频情感宜用细腻温润或清冷克制女声，市井轻喜剧才用松弛风趣的讲书人）；其 `primary_timbre_line` 须贴合本书的文风与氛围（25~40字，自然讲述句）；\n\
1. 准确标注每位角色的 `gender_age`（如“23岁女”“26岁男”“60岁老年男”）与口音/语种 `language_or_dialect`（如“中文·普通话”“中文·东北话”“中文·四川话”“中文·粤语”“英语 (English)”）；\n\
2. 严格按【Breeze-TTS-2 官方选角笔记风格】撰写 `voice_design_prompt`（20~42 字自然完整句）：\n\
   公式：`一位[声音质感词]的[年龄段+性别(年轻女性/年轻女孩/中年男性/中老年女性/年迈老年男性)]，[使用标准普通话/带有XX方言口音]，声音[2个直白听感词]，语速[偏快/适中/偏慢]，语气[2个性格态度词]。`\n\
   【五项严禁】：①严禁写否定词（如“无混响”“不发虚”“不刺耳”“不喊叫”）；②严禁写录音棚工程黑话（如“近场棚录纯干声”“胸腔共鸣”“头腔共鸣”）；③严禁写剧情梗、职业职能、引号示范台词或外貌材质；④严禁写两种互相冲突的双重情绪；⑤提示词语言须与台词语言一致。\n\
   正确示例：“一位声音清脆明亮的年轻女性，使用标准普通话，语速轻快，语气礼貌自然、带着亲和力。” / “一位声音低沉粗犷的中老年男性，带点沙哑质感，中气十足，说话干脆直爽、语速偏快有力。”。\n\
3. 从给定音色库挑选与性别严格一致的 `doubao_voice_id` 与 `minimax_voice_id`；\n\
4. 为角色设计 1 句纯口语试音台词 `primary_timbre_line`（20~35字，必须是角色直接开口说出的自然原话，严禁写文学旁白、话术总结或括号动作说明）。\n\
严格输出单个 JSON Object：\n\
{\"characters\": [{\"character_id\": \"char-narrator\", \"name\": \"旁白\", \"role\": \"旁白 / 讲述人\", \"is_narrator\": true, \"gender_age\": str, \"language_or_dialect\": str, \"voice_design_prompt\": str, \"singing_vocal_tags\": str, \"doubao_voice_id\": str, \"minimax_voice_id\": str, \"speed\": 1.0, \"primary_timbre_line\": str}]}";

    let user = format!(
        "【全剧角色名册】：\n{}\n\n【故事圣经补充】：\n{}\n\n【可用双平台音色目录】：\n{}",
        serde_json::to_string_pretty(roster_source).unwrap_or_default(),
        serde_json::to_string_pretty(bible).unwrap_or_default(),
        serde_json::to_string_pretty(&catalog).unwrap_or_default()
    );
    let raw = client.call_json("reasoning", "drama_voice_cast", sys, &user, Some(7800)).await?;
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
            out_chars.push(json!({
                "character_id": if is_narr { "char-narrator".to_string() } else { cid.clone() },
                "name": if is_narr { "旁白" } else { c.get("name").and_then(Value::as_str).unwrap_or("角色") },
                "role": c.get("role").and_then(Value::as_str).unwrap_or(if is_narr { "旁白 / 讲述人" } else { "" }),
                "is_narrator": is_narr,
                "gender_age": c.get("gender_age").and_then(Value::as_str).unwrap_or(""),
                "dialect_tag": lang,
                "language_or_dialect": lang,
                "voice_design_prompt": c.get("voice_design_prompt").and_then(Value::as_str).unwrap_or(""),
                "singing_vocal_tags": c.get("singing_vocal_tags").and_then(Value::as_str).unwrap_or("cinematic expressive vocal"),
                "doubao_tts_2_0": { "voice_id": c.get("doubao_voice_id").and_then(Value::as_str).unwrap_or("zh_male_yangguangqingnian_emo_v2_mars_bigtts"), "voice_label": lang, "speed": speed },
                "minimax_speech_2_8": { "voice_id": c.get("minimax_voice_id").and_then(Value::as_str).unwrap_or("male-qn-qingse"), "voice_label": lang, "speed": speed, "emotion": "neutral" },
                "voice_samples": {
                    "primary_timbre": { "clip_id": format!("voice-{cid}-timbre"), "kind": "timbre", "label": "主干参考声纹", "minimax_emotion": "neutral", "vocal_bracket": format!("（{lang}口音）"), "transcript": primary },
                    "emotion_clips": []
                }
            }));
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
