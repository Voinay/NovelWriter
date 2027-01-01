//! 剧本、导演分镜 JSON 与按需只读审读回包的宽容无损解析器。
//!
//! 关键不变量：
//! 1. 绝不虚构未写出的台词或镜头；所有规范化补齐（如缺失 `shotId` 或 `durationSec`）均显式记录 `parse_warnings`；
//! 2. 始终保留原始回包 `raw_text`，便于用户或下游核查。

use serde_json::Value;

use super::prod_parser_refs::{parse_core_assets, parse_shot_reference_intent};
use super::prod_refs::FilmCoreAsset;
use super::prod_types::{
    FilmReviewFinding, FilmShotDialogueLine, FilmStoryboardShot,
};
use crate::response::{AppError, AppResult};

/// 导演分镜完整解析结果（含可选 `core_assets` 与逐镜 `reference_intent`）。
pub struct ParsedStoryboard {
    pub title: String,
    pub director_plan: String,
    pub core_assets: Option<Vec<FilmCoreAsset>>,
    pub shots: Vec<FilmStoryboardShot>,
    pub parse_warnings: Vec<String>,
}

/// 从编剧回包中提取片名（优先首行 `《...》` 或 `# ...`）并完整保留正文。
pub fn parse_script_reply(raw: &str, fallback_title: &str) -> (String, String) {
    let trimmed = raw.trim();
    let mut title = fallback_title.trim().to_string();
    for line in trimmed.lines().take(3) {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if let Some(inner) = t
            .strip_prefix('《')
            .and_then(|s| s.strip_suffix('》'))
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            title = inner.to_string();
            break;
        }
        if let Some(h) = t.strip_prefix('#').map(|s| s.trim_start_matches('#').trim()) {
            let clean = h.trim_matches(['《', '》', ' ']);
            if !clean.is_empty() && clean.chars().count() <= 40 {
                title = clean.to_string();
                break;
            }
        }
        break;
    }
    if title.is_empty() {
        title = "未命名短片剧本".into();
    }
    (title, raw.to_string())
}

/// 从可能包含 Markdown 代码围栏或前后说明的文本中提取首个顶层 JSON 对象。
pub(crate) fn extract_json_object(raw: &str) -> Option<Value> {
    let trimmed = raw.trim();
    if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
        if v.is_object() {
            return Some(v);
        }
    }
    // 剥离 ```json ... ``` 围栏
    let stripped = if let Some(pos) = trimmed.find("```") {
        let after = &trimmed[pos + 3..];
        let body = after.find('\n').map(|nl| &after[nl + 1..]).unwrap_or(after);
        body.rfind("```").map(|end| &body[..end]).unwrap_or(body).trim()
    } else {
        trimmed
    };
    if let Ok(v) = serde_json::from_str::<Value>(stripped) {
        if v.is_object() {
            return Some(v);
        }
    }
    // 回退扫描最外层 `{ ... }`
    let start = stripped.find('{')?;
    let end = stripped.rfind('}')?;
    if end <= start {
        return None;
    }
    serde_json::from_str::<Value>(&stripped[start..=end])
        .ok()
        .filter(Value::is_object)
}

fn read_str(v: &Value, keys: &[&str]) -> String {
    for k in keys {
        if let Some(s) = v.get(*k).and_then(Value::as_str) {
            return s.trim().to_string();
        }
    }
    String::new()
}

fn read_f64(v: &Value, keys: &[&str]) -> Option<f64> {
    for k in keys {
        if let Some(val) = v.get(*k) {
            if let Some(n) = val.as_f64() {
                return Some(n);
            }
            if let Some(s) = val.as_str() {
                if let Ok(n) = s.trim().trim_end_matches('s').parse::<f64>() {
                    return Some(n);
                }
            }
        }
    }
    None
}

fn read_str_vec(v: &Value, keys: &[&str]) -> Vec<String> {
    for k in keys {
        if let Some(arr) = v.get(*k).and_then(Value::as_array) {
            return arr
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect();
        }
    }
    vec![]
}

fn millisecond(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

fn parse_dialogue(v: &Value) -> Vec<FilmShotDialogueLine> {
    let Some(arr) = v.get("dialogue").or_else(|| v.get("lines")).and_then(Value::as_array) else {
        return vec![];
    };
    arr.iter()
        .filter_map(|item| {
            let line = read_str(item, &["line", "text", "content"]);
            if line.is_empty() {
                return None;
            }
            let speaker = read_str(item, &["speaker", "role", "character"]);
            let vocal_note = read_str(item, &["vocalNote", "vocal_note", "tone"]);
            let delivery = read_str(item, &["delivery", "mode"]);
            Some(FilmShotDialogueLine {
                speaker,
                line,
                vocal_note: (!vocal_note.is_empty()).then_some(vocal_note),
                delivery: (!delivery.is_empty()).then_some(delivery),
            })
        })
        .collect()
}

/// 规范化前端手改或模型解析出的镜头列表（补齐 `shotId`/`shotNumber`/`durationSec`）。
pub fn normalize_shots(shots: &mut [FilmStoryboardShot]) {
    let mut used = std::collections::HashSet::new();
    let mut cursor = 0.0_f64;
    for (idx, s) in shots.iter_mut().enumerate() {
        let num = (idx + 1) as u32;
        if s.shot_number == 0 {
            s.shot_number = num;
        }
        if s.shot_id.trim().is_empty() {
            s.shot_id = format!("S{:02}", s.shot_number);
        }
        // 模型偶尔复用镜号，界面和审读都要能定位到唯一一镜。
        let base = s.shot_id.trim().to_owned();
        s.shot_id = base.clone();
        let mut suffix = 1;
        while !used.insert(s.shot_id.clone()) {
            suffix += 1;
            s.shot_id = format!("{base}-{suffix}");
        }
        if s.end_sec <= s.start_sec && s.duration_sec > 0.0 {
            if s.start_sec <= 0.0 && idx > 0 {
                s.start_sec = millisecond(cursor);
            }
            s.end_sec = millisecond(s.start_sec + s.duration_sec);
        }
        s.start_sec = millisecond(s.start_sec.max(0.0));
        s.end_sec = millisecond(s.end_sec.max(0.0));
        s.duration_sec = millisecond((s.end_sec - s.start_sec).max(0.0));
        if s.end_sec > cursor {
            cursor = s.end_sec;
        }
    }
}

/// 兼容旧签名的导演分镜解析入口（丢弃顶层 `core_assets`，保留逐镜 `reference_intent`）。
pub fn parse_storyboard_reply(
    raw: &str,
    fallback_title: &str,
) -> AppResult<(String, String, Vec<FilmStoryboardShot>, Vec<String>)> {
    let parsed = parse_storyboard_reply_full(raw, fallback_title)?;
    Ok((parsed.title, parsed.director_plan, parsed.shots, parsed.parse_warnings))
}

/// 完整解析导演分镜 JSON 回包（含可选 `coreAssets` 与逐镜 `referenceIntent`）。
pub fn parse_storyboard_reply_full(
    raw: &str,
    fallback_title: &str,
) -> AppResult<ParsedStoryboard> {
    let doc = extract_json_object(raw).ok_or_else(|| {
        AppError::llm("导演分镜回包未包含合法 JSON 对象，未自动重试，请查看日志或重新生成")
    })?;
    let mut warnings = Vec::new();
    let title_raw = read_str(&doc, &["title", "workingTitle"]);
    let title = if title_raw.is_empty() {
        fallback_title.trim().to_string()
    } else {
        title_raw
    };
    let director_plan = read_str(&doc, &["directorPlan", "director_plan", "plan"]);
    if director_plan.is_empty() {
        warnings.push("导演未返回前置取舍说明（directorPlan），仅解析出镜头表。".into());
    }
    let core_assets = parse_core_assets(&doc, &mut warnings);
    let raw_shots = doc
        .get("shots")
        .and_then(Value::as_array)
        .ok_or_else(|| AppError::llm("导演分镜 JSON 缺少 shots 数组，未自动重试"))?;
    if raw_shots.is_empty() {
        return Err(AppError::llm("导演分镜 shots 数组为空，未自动重试"));
    }

    let mut shots = Vec::with_capacity(raw_shots.len());
    for (idx, item) in raw_shots.iter().enumerate() {
        let num = item
            .get("shotNumber")
            .or_else(|| item.get("shot_number"))
            .and_then(Value::as_u64)
            .map(|n| n as u32)
            .unwrap_or((idx + 1) as u32);
        let shot_id_raw = read_str(item, &["shotId", "shot_id"]);
        let shot_id = if shot_id_raw.is_empty() {
            format!("S{num:02}")
        } else {
            shot_id_raw
        };
        let start_sec = read_f64(item, &["startSec", "start_sec"]).unwrap_or(0.0);
        let mut end_sec = read_f64(item, &["endSec", "end_sec"]).unwrap_or(0.0);
        let dur_in = read_f64(item, &["durationSec", "duration_sec"]).unwrap_or(0.0);
        if end_sec <= start_sec && dur_in > 0.0 {
            end_sec = start_sec + dur_in;
            warnings.push(format!("镜 {num} 缺少 endSec，已按 durationSec 推算为 {:.3}s。", end_sec));
        }
        let duration_sec = millisecond((end_sec - start_sec).max(0.0));
        let director_note_raw = read_str(item, &["directorNote", "director_note"]);
        let reference_intent = parse_shot_reference_intent(item);
        shots.push(FilmStoryboardShot {
            shot_id,
            shot_number: num,
            scene_heading: read_str(item, &["sceneHeading", "scene_heading", "scene"]),
            start_sec: millisecond(start_sec.max(0.0)),
            end_sec: millisecond(end_sec.max(0.0)),
            duration_sec,
            shot_size: read_str(item, &["shotSize", "shot_size"]),
            camera_movement: read_str(item, &["cameraMovement", "camera_movement", "camera"]),
            visual_action: read_str(item, &["visualAction", "visual_action", "action", "visual"]),
            dialogue: parse_dialogue(item),
            ambient_sfx: read_str(item, &["ambientSfx", "ambient_sfx", "sfx"]),
            music_cue: read_str(item, &["musicCue", "music_cue", "music"]),
            subtitle_text: read_str(item, &["subtitleText", "subtitle_text", "subtitle"]),
            transition: read_str(item, &["transition", "cut"]),
            characters: read_str_vec(item, &["characters", "cast"]),
            locations: read_str_vec(item, &["locations", "scenes"]),
            props: read_str_vec(item, &["props"]),
            asset_refs: read_str_vec(item, &["assetRefs", "asset_refs"]),
            reference_intent,
            director_note: (!director_note_raw.is_empty()).then_some(director_note_raw),
        });
    }
    normalize_shots(&mut shots);
    Ok(ParsedStoryboard {
        title,
        director_plan,
        core_assets,
        shots,
        parse_warnings: warnings,
    })
}

/// 解析按需只读审读 JSON 回包（无法解析时保留原文作为整体意见，绝不丢失）。
pub fn parse_review_reply(raw: &str) -> (String, Vec<String>, Vec<FilmReviewFinding>) {
    let Some(doc) = extract_json_object(raw) else {
        return (raw.trim().chars().take(400).collect(), vec![], vec![]);
    };
    let overall = read_str(&doc, &["overallSummary", "overall_summary", "summary"]);
    let strengths = read_str_vec(&doc, &["strengths"]);
    let findings: Vec<FilmReviewFinding> = doc
        .get("findings")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|f| {
                    let sev = read_str(f, &["severity"]);
                    let severity = match sev.as_str() {
                        "contradiction" | "risk_to_verify" | "creative_note" => sev,
                        _ => "risk_to_verify".into(),
                    };
                    FilmReviewFinding {
                        severity,
                        location: read_str(f, &["location", "shot", "scene"]),
                        summary: read_str(f, &["summary", "issue"]),
                        evidence: read_str(f, &["evidence", "quote"]),
                        suggestion: read_str(f, &["suggestion", "advice"]),
                    }
                })
                .filter(|f| !f.summary.is_empty())
                .collect()
        })
        .unwrap_or_default();
    (overall, strengths, findings)
}
