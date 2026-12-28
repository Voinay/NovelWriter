//! 纯声学 6 维捏音色提示词确定性清洗器与试音台词防污染守卫。
//!
//! 解决三大历史痛点：
//! 1. 剧情梗/文学性格/视觉外貌被误填进 `voice_design_prompt`；
//! 2. 引号示范台词与互相冲突的双重情绪导致 Voice Design 抽卡音色飘忽；
//! 3. 文学描述（`speech_style`）被当成试音台词直接念出来。

use regex::Regex;
use serde_json::Value;
use std::sync::OnceLock;

const NON_ACOUSTIC_NOISE: &[&str] = &[
    // 视觉外观与实物道具描写
    "人造皮", "藤条", "高约", "公分", "包浆", "坐簧", "侧板漆", "不锈钢", "油渍", "旋钮",
    "铁轴", "油腻", "手持话筒", "冲锋衣", "面包车", "货架", "体型极小", "尾尖", "开叉车",
    "有房", "举着手机", "转圈拍摄", "三尺界线", "水汽中", "旧海螺", "双头燃气灶",
    // 剧情剧透 / 人物职能 / 文学话术梗
    "本章", "线索提供者", "见证者", "指证", "未出场", "仅由", "口述", "到场采访", "搬走",
    "记账员", "算钱机器", "打工人", "话术", "网络吐槽", "心里话", "嘴上话", "严重分裂",
    "不说话", "触手拼字", "字数极省", "对海底生物", "像换个人", "啃老", "色厉内荏", "批注体",
    "生意黑话", "和稀泥", "条款腔", "书面语", "假客气", "带钩子", "口头禅", "回忆里",
    "感叹句连发", "骂人不带脏字", "骂人和夸人", "急得替他", "会说话的", "老家具", "走廊家具",
    "应届毕业生", "临时掌柜", "前房主", "揭面后", "事发败露后", "执念消散", "临灭切换",
    "护主燃命", "收剑后", "一旦成交", "还原", "托付身后事", "口中喊", "随电视台",
    // 破坏声学稳定性的混响/杂音/双人格跳切词
    "空腔混响", "咔嗒底噪", "发霉的瓮音", "水泡破裂", "双重杂音", "无缝切换", "瞬息跳切",
    "声音发颤发虚", "气多声少", "气若游丝", "如隔着十年", "血字里", "指甲蘸血", "戏腔拼贴",
    "渗人的合唱", "近次声波",
];

const ACOUSTIC_QUALITY_CUES: &[&str] = &[
    "清亮", "清脆", "清澈", "干净", "通透", "温润", "温和", "沉稳", "低沉", "浑厚", "沙哑",
    "微哑", "苍老", "磁性", "饱满", "厚实", "干脆", "利落", "松弛", "明亮", "脆亮", "高音",
    "中音", "低音", "音区", "鼻音", "胸腔", "口腔", "头腔", "共鸣", "气声", "颗粒", "咬字",
    "吐字", "语速", "语调", "句尾", "收沉", "上扬", "从容", "轻快", "播讲", "口语", "烟火气",
    "亲切", "干声", "声线", "嗓音",
];

const DIRTY_TRANSCRIPT_MARKERS: &[&str] = &[
    "话术", "网络吐槽", "批注体", "口头禅", "触手拼字", "不说话", "一板一眼", "官腔",
    "感叹句连发", "书面语", "条款腔", "假客气", "生意黑话", "带钩子", "严重分裂", "和稀泥",
    "大喇叭式", "包工头式", "主持腔", "审讯腔", "官方温柔体", "零台词", "反问句", "冷短句",
    "方言味普通话",
];

fn quote_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"['‘“『「][^'’”』」]{1,60}['’”』」]?").expect("valid quote regex")
    })
}

fn paren_meta_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"[（(][^）)]{0,40}(?:拟人|本章|搬走|未出场|仅由)[^）)]*[）)]").expect("valid paren regex")
    })
}

fn clean_dialect_phrase(dialect: &str) -> Option<String> {
    let no_q = quote_re().replace_all(dialect.trim(), "");
    let d = no_q.trim();
    if d.is_empty()
        || d == "中文·普通话"
        || d == "柔和自然普通话"
        || d == "标准自然普通话"
        || d.contains("男声")
        || d.contains("女声")
        || d.contains("质感")
    {
        return None;
    }
    let stripped = d.strip_prefix("中文·").unwrap_or(d).trim();
    let stripped = stripped.split(['（', '(']).next().unwrap_or(stripped).trim();
    if stripped.is_empty() || stripped == "普通话" || stripped == "标准普通话" {
        return None;
    }
    Some(stripped.to_string())
}

fn infer_gender_age(item: &Value, raw: &str) -> (bool, bool, String) {
    let ga = item.get("gender_age").and_then(Value::as_str).unwrap_or("").trim();
    let age_band = item.get("age_band").and_then(Value::as_str).unwrap_or("").trim();
    let gender = item.get("gender").and_then(Value::as_str).unwrap_or("").trim().to_ascii_lowercase();
    let role = item.get("role").and_then(Value::as_str).unwrap_or("").trim();
    let db_vid = item.pointer("/doubao_tts_2_0/voice_id").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
    let mm_vid = item.pointer("/minimax_speech_2_8/voice_id").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();

    let is_female = ga.contains('女')
        || gender == "female"
        || gender == "女"
        || role.contains("女主")
        || role.contains("女配")
        || role.contains("阿姨")
        || role.contains("姐姐")
        || role.contains("婶")
        || role.contains("少女")
        || role.contains("妈妈")
        || raw.contains("女声")
        || raw.contains("女性")
        || raw.contains("少女")
        || db_vid.contains("female")
        || mm_vid.contains("female");
    let is_male = !is_female
        && (ga.contains('男')
            || gender == "male"
            || gender == "男"
            || role.contains("男主")
            || role.contains("男配")
            || role.contains("大爷")
            || role.contains("大叔")
            || role.contains("老头")
            || role.contains("舅公")
            || role.contains("工头")
            || role.contains("叔")
            || raw.contains("男声")
            || raw.contains("男性")
            || db_vid.contains("male")
            || mm_vid.contains("male"));

    let age_src = if !ga.is_empty() { ga } else if !age_band.is_empty() { age_band } else { role };
    let age_label = if age_src.contains("老年") || age_src.contains("老人") || age_src.contains("60") || age_src.contains("70") || age_src.contains("大爷") || age_src.contains("老太") || age_src.contains("舅公") {
        "老年"
    } else if age_src.contains("中老年") || age_src.contains("50") || age_src.contains("婶") || age_src.contains("阿姨") {
        "中老年"
    } else if age_src.contains("中年") || age_src.contains("40") || age_src.contains("35") || age_src.contains("大叔") || age_src.contains("工头") {
        "中年"
    } else if age_src.contains("少年") || age_src.contains("少女") || age_src.contains("18") || age_src.contains("19") {
        if is_female { "少女" } else { "少年" }
    } else {
        "青年"
    };
    (is_female, is_male, age_label.to_string())
}

fn default_breeze_casting_note(is_female: bool, age_label: &str, dialect: Option<&str>) -> String {
    let d_part = match dialect {
        Some(d) => format!("带有{d}口音"),
        None => "使用标准普通话".to_string(),
    };
    match (is_female, age_label) {
        (true, "少女") => format!("一位声音清脆甜美的年轻女孩，{d_part}，语速轻快，语气充满朝气与活力。"),
        (true, "中老年" | "老年") => format!("一位声音温暖亲切的中老年女性，{d_part}，吐字清楚，语气热络自然、富有生活感。"),
        (true, _) => format!("一位声音清脆明亮的年轻女性，{d_part}，语速轻快，语气礼貌自然、带着亲和力。"),
        (false, "老年") => format!("一位声音低沉苍老的老年男性，{d_part}，带点沙哑质感，语速偏慢，语气沉稳厚重。"),
        (false, "中年" | "中老年") => format!("一位声音浑厚沉稳的中年男性，{d_part}，带有磁性质感，语速稳健，语气自然有说服力。"),
        (false, "少年") => format!("一位声音清爽明亮的少年男性，{d_part}，语速轻快，语气真诚自然、充满朝气。"),
        (false, _) => format!("一位声音清晰自然的年轻男性，{d_part}，语速适中，语气松弛真诚、口语流畅。"),
    }
}

fn has_prompt_pollution(raw: &str) -> bool {
    let t = raw.trim();
    if t.is_empty() {
        return true;
    }
    if t.contains('\'') || t.contains('"') || t.contains('“') || t.contains('‘') || t.contains('『') || t.contains('「') {
        return true;
    }
    if t.contains("女性女声") || t.contains("男性男声") || t.contains("柔和自然普通话") || t.contains("标准自然普通话") {
        return true;
    }
    if paren_meta_re().is_match(t) {
        return true;
    }
    NON_ACOUSTIC_NOISE.iter().any(|bad| t.contains(bad))
}

/// 将任意历史或 LLM 生成的音色描述清洗为稳定、纯声学、30~65 字以内的标准捏音色提示词；
/// 若用户已手写干净无污染的自定义描述，则原样保留（仅在明确缺失性别/方言时温和补齐）。
pub fn sanitize_voice_design_prompt(item: &Value, raw_prompt: &str) -> String {
    if item.get("no_dialogue").and_then(Value::as_bool).unwrap_or(false) {
        return "无对白静音角色（无需语音合成）".to_string();
    }
    let trimmed = raw_prompt.trim();
    if !has_prompt_pollution(trimmed) {
        let mut prompt = trimmed.to_string();
        let dialect = item.get("language_or_dialect").or_else(|| item.get("dialect_tag")).and_then(Value::as_str).unwrap_or("");
        if let Some(d) = clean_dialect_phrase(dialect) {
            if !prompt.contains(&d) {
                prompt = format!("{d}，{prompt}");
            }
        }
        let low = prompt.to_ascii_lowercase();
        let has_gender = ["女声", "女性", "少女", "御姐", "阿姨", "奶奶", "老太", "男声", "男性", "少年", "大叔", "老头", "大爷", "爷爷", "female", "male"]
            .iter()
            .any(|k| prompt.contains(k) || low.contains(k));
        if !has_gender {
            let (is_female, is_male, age_label) = infer_gender_age(item, &prompt);
            if is_female {
                prompt = format!("{age_label}女声，{prompt}");
            } else if is_male {
                prompt = format!("{age_label}男声，{prompt}");
            }
        }
        return prompt;
    }
    let is_narrator = item.get("is_narrator").and_then(Value::as_bool).unwrap_or(false)
        || item.get("name").and_then(Value::as_str).is_some_and(|n| matches!(n.trim(), "旁白" | "叙述" | "叙述者" | "Narrator"));
    let pre = paren_meta_re().replace_all(raw_prompt.trim(), "");
    let no_quotes = quote_re().replace_all(&pre, "");
    let cleaned_raw = no_quotes
        .replace("女性女声", "女声")
        .replace("男性男声", "男声")
        .replace("（拟人）性", "")
        .replace("柔和自然普通话", "标准普通话")
        .replace("标准自然普通话", "标准普通话");

    let mut kept: Vec<String> = Vec::new();
    for seg in cleaned_raw.split(['；', '。', '，', ',', '|', '·', '\n']) {
        let mut s = seg.trim().trim_end_matches(['：', ':', '—', '-', '、']).trim().to_string();
        if s.is_empty() || s.chars().count() < 2 {
            continue;
        }
        if let Some((head, _)) = s.split_once('：').or_else(|| s.split_once(':')) {
            s = head.trim().to_string();
            if s.chars().count() < 2 { continue; }
        }
        if NON_ACOUSTIC_NOISE.iter().any(|bad| s.contains(bad)) {
            continue;
        }
        if !kept.iter().any(|k| k == &s) {
            kept.push(s);
        }
    }

    let (is_female, is_male, age_label) = infer_gender_age(item, &cleaned_raw);
    let dialect = item.get("language_or_dialect").or_else(|| item.get("dialect_tag")).and_then(Value::as_str).unwrap_or("");
    let dialect_phrase = clean_dialect_phrase(dialect);

    let has_acoustic_substance = kept
        .iter()
        .any(|c| ACOUSTIC_QUALITY_CUES.iter().any(|cue| c.contains(cue)));

    if !is_narrator && (!has_acoustic_substance || kept.len() <= 1) {
        return default_breeze_casting_note(is_female, &age_label, dialect_phrase.as_deref());
    }
    let mut out_parts = kept;

    let joined_check = out_parts.join("，");
    let low = joined_check.to_ascii_lowercase();
    let has_gender = ["女声", "女性", "少女", "女孩", "御姐", "阿姨", "奶奶", "老太", "男声", "男性", "少年", "大叔", "老头", "大爷", "爷爷", "female", "male"]
        .iter()
        .any(|k| joined_check.contains(k) || low.contains(k));
    if !has_gender && (is_female || is_male) {
        let prefix = if is_female { format!("一位{age_label}女性") } else { format!("一位{age_label}男性") };
        out_parts.insert(0, prefix.replace("少女女性", "年轻女孩").replace("少年男性", "年轻男孩"));
    }
    if let Some(d) = dialect_phrase {
        let tok = d.split(['（', '(', '，', ',']).next().unwrap_or(&d).trim();
        if !tok.is_empty() && !out_parts.iter().any(|p| p.contains(tok)) {
            let insert_at = usize::from(!out_parts.is_empty());
            out_parts.insert(insert_at, format!("带有{d}口音"));
        }
    }

    // 控制在 92 字以内的专业 7 维声学描述句，绝不追加否定词或数字特效词
    let mut final_parts: Vec<String> = Vec::new();
    let mut char_len = 0usize;
    for p in out_parts {
        let plen = p.chars().count();
        if char_len + plen > 90 && !final_parts.is_empty() {
            break;
        }
        char_len += plen + 1;
        final_parts.push(p);
    }
    let mut result = final_parts.join("，");
    if !result.ends_with('。') {
        result.push('。');
    }
    result
}

/// 兼容旧调用名的导出包装。
pub fn ensure_voice_prompt_gender(item: &Value, raw_prompt: &str) -> String {
    sanitize_voice_design_prompt(item, raw_prompt)
}

fn leading_stage_bracket_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[（(][^）)]{1,60}[）)]\s*").expect("valid stage bracket regex"))
}

/// 防止把 `speech_style` 文学说明或括号发声说明误填为试音朗读台词。
pub fn sanitize_timbre_transcript(raw: &str, name: &str) -> String {
    let stripped = leading_stage_bracket_re().replace(raw.trim(), "");
    let t = stripped.trim();
    let is_dirty = t.is_empty()
        || t.chars().count() < 4
        || DIRTY_TRANSCRIPT_MARKERS.iter().any(|m| t.contains(m))
        || (t.contains('：') && (t.contains('\'') || t.contains('“') || t.contains('『')));
    if !is_dirty {
        return t.to_string();
    }
    if matches!(name.trim(), "旁白" | "叙述" | "叙述者" | "Narrator") {
        "你别说，这事听起来离谱，可真摊到自己头上，换谁都得先愣三秒钟。".to_string()
    } else {
        "这事咱们先不急，把来龙去脉理清楚，该怎么算就怎么算。".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_strips_quotes_plot_and_rebuilds_clean_acoustic_prompt() {
        let item = json!({
            "name": "沈潮生", "gender": "女", "age_band": "青年",
            "language_or_dialect": "柔和自然普通话", "role": "女主，23岁历史系应届毕业生"
        });
        let dirty = "青年女声，柔和自然普通话，现代打工人话术+网络吐槽，对海底生物不自觉地用客服腔：'您好，这边建议您提前预约呢。'心里话与嘴上话严重分裂：心里'我要死了我要死了'，嘴上'稍等，我给您查一下";
        let clean = sanitize_voice_design_prompt(&item, dirty);
        assert!(clean.contains("年轻女性"));
        assert!(!clean.contains("无混响") && !clean.contains("不发虚"));
        assert!(!clean.contains("海底生物") && !clean.contains("打工人") && !clean.contains("我要死了"));
        assert!(clean.chars().count() <= 55);
    }

    #[test]
    fn test_preserves_valid_acoustic_prompt_and_cleans_appliance_noise() {
        let item = json!({ "name": "灶台", "gender": "男", "language_or_dialect": "中文·普通话" });
        let dirty = "极沙哑老年男声，砂纸磨铁皮质感，嵌入式双头燃气灶，不锈钢面板结着烧焦油渍，一个旋钮缺失只剩铁轴";
        let clean = sanitize_voice_design_prompt(&item, dirty);
        assert!(clean.contains("极沙哑老年男声"));
        assert!(!clean.contains("燃气灶") && !clean.contains("油渍") && !clean.contains("旋钮"));
        assert!(!sanitize_timbre_transcript("现代打工人话术+网络吐槽：'您好'", "沈潮生").contains("话术"));
    }
}
