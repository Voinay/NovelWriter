//! 多语种小说与短剧出海（Overseas Multilingual Content）语言规范与母语写作指令生成器。
//!
//! 核心原则：
//! 1. 「软件界面语言（中文/English）」与「作品创作语言（`content_language`）」完全解耦；
//! 2. 创作者可用中文或英文输入脑洞/改向指令，主笔、场记与编剧自动使用地道商业级目标母语产出正文、台词与歌词；
//! 3. 自动换算不同语种的章节体量单位（汉字数 vs 英文/西语/德语词数 vs 日韩文字数）与章节切分正则。

use serde::{Deserialize, Serialize};

/// 支持的作品创作目标语种元数据。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContentLanguageOption {
    pub code: String,
    pub label_zh: String,
    pub label_en: String,
    pub default_voice_tag: String,
}

/// 返回前端立项室与设定抽屉可选的出海创作目标语种清单。
pub fn get_supported_content_languages() -> Vec<ContentLanguageOption> {
    vec![
        ContentLanguageOption {
            code: "zh-CN".into(),
            label_zh: "🇨🇳 简体中文（国内网文/短剧）".into(),
            label_en: "🇨🇳 Simplified Chinese (zh-CN)".into(),
            default_voice_tag: "中文·普通话".into(),
        },
        ContentLanguageOption {
            code: "zh-TW".into(),
            label_zh: "🇭🇰 繁體中文（港台/东南亚繁中）".into(),
            label_en: "🇭🇰 Traditional Chinese (zh-TW)".into(),
            default_voice_tag: "中文·台湾腔".into(),
        },
        ContentLanguageOption {
            code: "en".into(),
            label_zh: "🇺🇸 英语 English（欧美网文 / ReelShort 出海）".into(),
            label_en: "🇺🇸 English (Global / ReelShort)".into(),
            default_voice_tag: "英语 (English)".into(),
        },
        ContentLanguageOption {
            code: "ja".into(),
            label_zh: "🇯🇵 日语 日本語（日本轻小说 / Piccoma 短剧）".into(),
            label_en: "🇯🇵 Japanese (日本語 / Light Novel & Drama)".into(),
            default_voice_tag: "日语 (日本語)".into(),
        },
        ContentLanguageOption {
            code: "ko".into(),
            label_zh: "🇰🇷 韩语 한국어（韩国 웹소설 / Kakao 出海）".into(),
            label_en: "🇰🇷 Korean (한국어 / Webnovel & K-Drama)".into(),
            default_voice_tag: "韩语 (한국어)".into(),
        },
        ContentLanguageOption {
            code: "es".into(),
            label_zh: "🇪🇸 西班牙语 Español（拉美/西语短剧出海）".into(),
            label_en: "🇪🇸 Spanish (Español / LATAM & Spain)".into(),
            default_voice_tag: "西班牙语 (Español)".into(),
        },
        ContentLanguageOption {
            code: "de".into(),
            label_zh: "🇩🇪 德语 Deutsch（欧洲德语区精品出海）".into(),
            label_en: "🇩🇪 German (Deutsch / DACH Market)".into(),
            default_voice_tag: "德语 (Deutsch)".into(),
        },
    ]
}

/// 判断目标创作语言是否属于中文系（决定是否检测散落英文词）。
pub fn is_chinese_content(code: &str) -> bool {
    let c = code.trim().to_ascii_lowercase();
    c.is_empty() || c.starts_with("zh")
}

/// 判断目标创作语言是否属于拉丁字母按词计数语系（英/西/德/法/葡等）。
pub fn is_word_counted_language(code: &str) -> bool {
    matches!(
        code.trim().to_ascii_lowercase().as_str(),
        "en" | "es" | "de" | "fr" | "pt"
    )
}

/// 推导作品默认的配音语种标签。
pub fn default_voice_tag_for_lang(code: &str) -> &'static str {
    match code.trim().to_ascii_lowercase().as_str() {
        "zh-tw" | "zh_tw" => "中文·台湾腔",
        "en" => "英语 (English)",
        "ja" => "日语 (日本語)",
        "ko" => "韩语 (한국어)",
        "es" => "西班牙语 (Español)",
        "de" => "德语 (Deutsch)",
        _ => "中文·普通话",
    }
}

/// 按目标创作语种换算单章体量范围描述（避免在英语/西语小说里错误要求“3000个汉字”）。
pub fn format_chapter_length_target(code: &str, base_cn_words: u32) -> String {
    let clamped = base_cn_words.clamp(1500, 5000);
    if is_word_counted_language(code) {
        let target_words = ((clamped as f64) * 0.68) as u32;
        let min_w = ((target_words as f64) * 0.85) as u32;
        let max_w = ((target_words as f64) * 1.15) as u32;
        format!("{min_w}～{max_w} 个外文单词 (words)")
    } else if code.eq_ignore_ascii_case("ko") {
        let target = ((clamped as f64) * 0.9) as u32;
        format!("{}～{} 个韩文字符", (target * 85) / 100, (target * 115) / 100)
    } else if code.eq_ignore_ascii_case("ja") {
        let target = ((clamped as f64) * 1.1) as u32;
        format!("{}～{} 个日文字符", (target * 85) / 100, (target * 115) / 100)
    } else {
        format!(
            "{}～{} 汉字",
            ((clamped as f64) * 0.85) as u32,
            ((clamped as f64) * 1.15) as u32
        )
    }
}

/// 构建注入给总编、小说主笔、场记与分镜师的【目标创作母语硬约束】。
pub fn build_content_language_directives(code: &str) -> String {
    match code.trim().to_ascii_lowercase().as_str() {
        "zh-tw" => "【作品输出语言：繁體中文（台灣/港澳商業出版與短劇母語）】\n\
- 無論創作者用簡中或英文輸入靈感，書名、人物姓名、小說正文、章節簡要、分集劇本與台詞一律使用地道繁體中文詞彙與語感（避免大陸直譯詞彙硬套）。".into(),
        "en" => "【TARGET OUTPUT LANGUAGE: NATIVE COMMERCIAL ENGLISH (US/Global Fiction & Short Drama)】\n\
- Regardless of whether the creator's prompt is in Chinese or English, ALL story titles, character names, novel chapters, chapter synopses, episode scripts, dialogue lines, and song lyrics MUST be written in 100% idiomatic, gripping commercial English!\n\
- Strictly ZERO Chinglish or stiff translationese. Adapt cultural/social tropes naturally for Anglophone readers/viewers.\n\
- Strictly FORBID English AI clichés: 'a shiver ran down her spine', 'let out a breath she didn't know she was holding', 'his eyes darkened', 'a testament to', 'couldn't help but'.".into(),
        "ja" => "【作品出力言語：ネイティブ商業日本語（日本のWeb小説・ライトノベル・縦型ショートドラマ基準）】\n\
- クリエイターの入力が中国語・英語であっても、作品タイトル、登場人物名、小説本文、各話あらすじ、脚本・セリフ、主題歌歌詞はすべて100%自然で没入感の高いネイティブ商業日本語で執筆すること！\n\
- 機械翻訳調（不自然な「彼／彼女」の連発や中国語直訳表現）を厳禁とし、日本の読者・視聴者に刺さる自然な会話テンポと役割語を用いること。".into(),
        "ko" => "【작품 출력 언어: 네이티브 상업 한국어 (한국 웹소설 / 숏폼 드라마 기준)】\n\
- 창작자의 입력이 중국어나 영어이더라도 작품 제목, 등장인물 이름, 소설 본문, 회차 요약, 대본 및 대사, OST 가사는 모두 100% 자연스럽고 몰입감 넘치는 한국어 원어민 상업 문체로 집필하십시오!\n\
- 번역투 어미나 직역체 표현을 절대 금지하며, 한국 독자와 시청자에게 익숙한 호흡과 대사 리듬을 살리십시오.".into(),
        "es" => "【IDIOMA DE SALIDA: ESPAÑOL COMERCIAL NATIVO (Novela Web y Drama Corto para LATAM/España)】\n\
- Aunque las instrucciones del creador estén en chino o inglés, TODOS los títulos, nombres de personajes, capítulos de novela, sinopsis, guiones, diálogos y letras deben escribirse 100% en español nativo, fluido, dramático y comercial.\n\
- Prohibido cualquier tono de traducción literal o frases robóticas.".into(),
        "de" => "【ZIELSPRACHE DES WERKS: NATIVES KOMMERZIELLES DEUTSCH (Serienroman & Kurz-Drama)】\n\
- Unabhängig davon, ob der Input auf Chinesisch oder Englisch erfolgt: Alle Titel, Figurennamen, Romankapitel, Zusammenfassungen, Drehbücher, Dialoge und Songtexte MÜSSEN zu 100% in flüssigem, idiomatischem, packendem Deutsch verfasst werden (keine steifen Übersetzungsfloskeln).".into(),
        _ => "【作品输出语言：简体中文（白金级商业连载网文与短剧母语）】\n\
- 即使创作者夹杂英文关键词，小说正文、人物对白与分集剧本一律使用地道鲜活的简体中文母语创作。".into(),
    }
}
