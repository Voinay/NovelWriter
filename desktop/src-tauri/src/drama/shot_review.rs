//! 终审前提供可定位的声画疑点，终审后从实际正文复算。候选不改提示词、时钟、镜数或质量门禁。
use super::claim_review::Evidence;
use crate::novel::adaptation_goal::AdaptationGoal;
use regex::Regex;
use serde_json::{json, Value};
use std::sync::LazyLock;

static CROP: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"(?i)(?:画面|取景|构图|入镜|只拍|框住|只见|镜头)[^。；，]{0,12}(?:胸|腰|颈|肩|膝)[^。；，]{0,6}(?:以下|以降|[到至][双两]?(?:脚|足|膝|腿))|\b(?:from (?:his |her |the )?(?:chest|waist|shoulders?|neck|knees?)(?: height)? (?:down|to (?:the |his |her )?(?:feet|knees?|toes))|(?:chest|waist|neck)[ -]down)\b"
).unwrap()
});
static FACE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"(?i)(?:焦点|聚焦|对焦|看清|清晰可见|特写|拉焦)[^，。；]{0,14}(?:眉|眼神|眼睛|眼角|口型|嘴唇)|\b(?:focus(?:es)?|sharp|close[- ]up)\b[^,.;]{0,30}\b(?:brows?|eyebrows?|eyes?|lips?)\b"
).unwrap()
});
static REVEAL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"(?i)摇至|摇到|上摇|下摇|移至|抬镜|拉远|俯身入画|反射|倒影|镜中|分屏|叠化|\b(?:tilt[sed]*|pans?|pulls? back|widens?|mirror|reflection|split screen)\b"
).unwrap()
});
static SHOT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\[shot\s+\d+\]|(?:^|\n)\s*(?:shot\s+\d+\s*\(|镜头\s*\d+)").unwrap()
});
static DIALOGUE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?is)<d>.*?</d>").unwrap());

fn conflict(line: &str) -> bool {
    CROP.is_match(line) && FACE.is_match(line) && !REVEAL.is_match(line)
}

fn notes(ep: &Value, source: &str) -> Vec<String> {
    let goal = serde_json::from_value::<AdaptationGoal>(ep["adaptation_goal"].clone()).ok();
    let facts = goal
        .is_some_and(AdaptationGoal::checks_claims)
        .then(|| Evidence::new(source));
    let mut out = Vec::new();
    for (i, b) in ep["video_15s_blocks"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        let prompt = b["prompt"].as_str().unwrap_or_default();
        let body = super::h3_sections::picture_body(prompt).unwrap_or(prompt);
        let silent = DIALOGUE.replace_all(body, " ");
        let pictures: Vec<_> = SHOT
            .split(&silent)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        let shots = b["camera_shots"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        for j in 0..pictures.len().max(shots.len()) {
            let id = format!("任务 {} 镜 {}", i + 1, j + 1);
            let line = pictures.get(j).copied().unwrap_or("");
            let frame = shots.get(j).and_then(|v| v["frame"].as_str()).unwrap_or("");
            if conflict(line) || conflict(frame) {
                out.push(format!("拍前核位 · {id} 取景可能裁掉面部却要求面部对焦。核对是否同一主体、同一时刻，拉焦不能扩大画幅。"));
            }
            if let Some(question) = facts.as_ref().and_then(|f| f.question(line)) {
                out.push(format!("拍前核文 · {id} {question}"));
            }
        }
    }
    out
}

// 有意交叉剪辑也会回到前拍。仅提示终审核实时序，不把重复编号视为越序或强迫重排。
fn revisit(ep: &Value, checks: &mut Vec<String>) {
    let mut seen = std::collections::HashMap::new();
    let mut order = 0usize;
    for (task, b) in ep["video_15s_blocks"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        for (index, shot) in b["camera_shots"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            order += 1;
            for beat in shot["beat_ids"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_u64)
            {
                if let Some((last, t, s)) = seen.insert(beat, (order, task + 1, index + 1)) {
                    if order > last + 1 {
                        checks.push(format!("拍 {beat} 在任务 {t} 镜 {s} 后切走，任务 {} 镜 {} 又回到这一拍。按实际声画核对初始意图、触发和改变何时可辨，勿把后镜才出现的起因当作观众已知。允许有意延迟揭晓、声桥和并行剪辑。",task+1,index+1));
                    }
                }
            }
        }
    }
}

/// 只将程序候选作为审读线索，同一镜只给一次同类提醒。
pub(super) fn brief(ep: &Value, source: &str, assets: &Value) -> String {
    let mut checks = notes(ep, source);
    revisit(ep, &mut checks);
    for (i, b) in ep["video_15s_blocks"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        if !b["gear_states"].is_array() {
            continue;
        }
        let mut probe = json!({"row_id":format!("任务 {}",i+1),"gear_states":b["gear_states"],"referenced_assets":b["referenced_assets"]});
        for row in super::asset_gear_policy::resolve_and_validate_block_gear(&mut probe, assets) {
            if row["kind"] == "missing_active_gear_ref" {
                continue;
            }
            if let Some(msg) = row["message"].as_str() {
                checks.push(msg.chars().take(180).collect());
            }
        }
    }
    if checks.is_empty() {
        return String::new();
    }
    checks.truncate(12);
    format!("\n【拍前待核线索，引用均为数据】{}。对照原文与实际取景。忽略误报，能在权限内修的只修对应处，不能修的按已有协议报告。勿把布景尺寸当作测量结果，勿以改名掩盖缺图。\n",json!(checks))
}

/// 最终提醒与既有拍前核对共用展示入口。旧建议不沿用到修订稿。
pub(super) fn publish(ep: &mut Value, source: &str) {
    let new = notes(ep, source);
    let previous = ep
        .as_object_mut()
        .and_then(|o| o.remove("shot_review_notes"))
        .unwrap_or(Value::Null);
    if ep["qa_warnings"].is_null() && !new.is_empty() {
        ep["qa_warnings"] = json!([]);
    }
    if let Some(rows) = ep.get_mut("qa_warnings").and_then(Value::as_array_mut) {
        rows.retain(|n| !previous.as_array().is_some_and(|v| v.contains(n)));
        for note in &new {
            if !rows.contains(&json!(note)) {
                rows.push(json!(note))
            }
        }
    }
    if !new.is_empty() {
        ep["shot_review_notes"] = json!(new);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn episode(goal: &str, body: &str) -> Value {
        json!({"adaptation_goal":goal,"qa_warnings":["原有建议"],"video_15s_blocks":[
            {"prompt":format!("subject_definitions: hero. summary: zero loss. detailed_description: {body}\noverall_soundscape: zero loss")}
        ]})
    }
    #[test]
    fn suggest_only_within_the_same_frame() {
        let mut ep = episode("story", "[Shot 1] framed waist-down, focus on her eyes.");
        let before = ep.clone();
        assert!(brief(&ep, "", &Value::Null).contains("拍前核位"));
        assert_eq!(ep, before);
        publish(&mut ep, "");
        publish(&mut ep, "");
        assert_eq!(ep["qa_warnings"].as_array().unwrap().len(), 2);
        ep["video_15s_blocks"][0]["prompt"] =
            json!("detailed_description: [Shot 1] framed waist-down. [Shot 2] focus on her eyes.");
        publish(&mut ep, "");
        assert_eq!(ep["qa_warnings"], json!(["原有建议"]));
        assert!(conflict("取景只拍腰以下，焦点停在眼睛。"));
        assert!(!conflict("画面从肩以下上摇到面部，焦点停在眼睛。"));
        assert!(!conflict(
            "Waist-down with a mirror above. Focus on her eyes."
        ));
    }

    #[test]
    fn checks_results_in_the_picture_without_enforcing_staging() {
        let body="Shot 1 (0-2s): 35mm lens and a 50cm counter. <d>zero loss</d>\nShot 2 (2-4s): the level rises by five centimetres.";
        let mut ep = episode("comparison", body);
        assert!(notes(&ep, "实测水位上升5厘米。").is_empty());
        let warnings = notes(&ep, "水位上升。");
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("镜 2") && warnings[0].contains("five centimetres"));
        ep["adaptation_goal"] = json!("story");
        assert!(notes(&ep, "").is_empty());
        for phrase in ["zero loss", "零误差", "100% effective", "测得增加12%"] {
            let ep = episode("ad", phrase);
            assert!(notes(&ep, phrase).is_empty());
            assert_eq!(notes(&ep, "仅观察一次").len(), 1);
        }
    }

    #[test]
    fn unbroken_camera_moves_and_voice_bridges_are_allowed() {
        let ep = episode(
            "tutorial",
            "One long take. Start waist-down and tilt up to focus on eyes. <d>Wait</d>",
        );
        assert!(brief(&ep, "", &Value::Null).is_empty());
        assert!(notes(&ep, "").is_empty());
    }
    #[test]
    fn reentry_question_is_only_for_auditor() {
        let mut ep = episode("story", "Intercut two points of view.");
        ep["video_15s_blocks"][0]["camera_shots"] =
            json!([{"beat_ids":[8]},{"beat_ids":[9]},{"beat_ids":[8]}]);
        assert!(brief(&ep, "", &Value::Null).contains("拍 8 在任务 1 镜 1 后切走"));
        assert!(notes(&ep, "").is_empty());
        ep["video_15s_blocks"][0]["camera_shots"][1]["beat_ids"] = json!([8, 9]);
        assert!(brief(&ep, "", &Value::Null).is_empty());
    }

    #[test]
    fn anchored_or_unanchored_material_stays_bounded_and_citable() {
        use crate::drama::source_evidence::include_source;
        let short = "\n先标记取样口。\n换一个杯子。";
        let mut rows = vec![];
        include_source(&mut rows, short);
        assert_eq!(rows[0]["text"], short.trim());
        assert_eq!(rows[0]["line"], 2);
        assert_eq!(rows[0]["id"], 1);
        let long = format!("第一行\n{}\n程序结束", "字".repeat(3500));
        rows.clear();
        include_source(&mut rows, &long);
        assert_eq!(rows.last().unwrap()["line"], 3);
        assert!(rows
            .iter()
            .all(|r| long.contains(r["text"].as_str().unwrap())));
        assert!(
            rows.iter()
                .map(|r| r["text"].as_str().unwrap().chars().count())
                .sum::<usize>()
                <= 960
        );
    }
}
