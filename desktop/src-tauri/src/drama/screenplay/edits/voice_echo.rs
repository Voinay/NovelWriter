//! 声纹用途说明与局部修订的格式兼容。只能找回原镜已锁定的声音，不据人称或近义词猜台词。
use super::{speech, voices};
use crate::drama::{h3_subject_guard, screenplay::labels};
use regex::Regex;
use serde_json::Value;

/// 仅消去已在正文按镜逐一出现、且与声纹同人的槽位用途注解，保留声纹本身。
pub(super) fn clean_scope(block: &Value, meta: &str, body: &str) -> String {
    if !meta.contains("[[V") || !meta.contains("#voice/") {
        return meta.to_owned();
    }
    let ordered: Vec<_> = voices(block).collect();
    let rendered = labels::render(block, body);
    let action = rendered.as_deref().unwrap_or(body);
    let scope = Regex::new(
        r"(@drama\{[^{}:]+#voice/[^{}:]+:([^{}]+)\}[^.!?;@\[\n]*?(?i:timbre|voice reference)(?: only)?) for (\[\[V\d+\]\])(?: (?:through|to) (\[\[V\d+\]\]))?"
    ).unwrap();
    scope
        .replace_all(meta, |c: &regex::Captures<'_>| {
            let speaker = &c[2];
            let from = &c[3];
            let to = c.get(4).map_or(from, |m| m.as_str());
            let index = |slot: &str| ordered.iter().position(|v| v["slot"] == slot);
            let verified = index(from).zip(index(to)).is_some_and(|(i, j)| {
                i <= j
                    && ordered[i..=j]
                        .iter()
                        .all(|v| v["speaker"] == speaker && action.matches(&speech(v)).count() == 1)
            });
            if verified && meta.matches(from).count() == 1 && meta.matches(to).count() == 1 {
                c[1].to_owned()
            } else {
                c[0].to_owned()
            }
        })
        .into_owned()
}

/// 只接受同步整句的逐字回显。保留原有表演细节，拒绝同文歧义、换人、跨切续音或槽位错序。
pub(super) fn restore(block: &Value, shot: &Value, body: &str) -> Result<String, String> {
    let expected = shot["voices"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let mut restored = body.to_owned();
    if body.contains("<d>") {
        let tag = Regex::new(r"<d>[^<>]*</d>").unwrap();
        let speaker = Regex::new(r"<Subject \d+>").unwrap();
        let mut start = 0;
        restored.clear();
        for m in tag.find_iter(body) {
            let matches = |v: &&Value| {
                v["mode"] == "sync"
                    && v["from_previous"] != true
                    && v["continues"] != true
                    && speech(v)
                        .split_once(": ")
                        .is_some_and(|(_, text)| text == m.as_str())
            };
            let v = expected
                .iter()
                .find(matches)
                .ok_or("回显台词与本镜原声不符")?;
            if voices(block).filter(matches).count() != 1 {
                return Err("回显台词归属不唯一".into());
            }
            let before = &body[start..m.start()];
            if before.contains("(S") || before.contains("<scenetrans>") {
                return Err("回显台词夹带声源号或跨切指令".into());
            }
            let mut cue = before.to_owned();
            if let Some(who) = speaker.find_iter(before).last() {
                if !h3_subject_guard::matches_speaker(block, who.as_str(), v) {
                    return Err("回显台词的主体与原说话人不符".into());
                }
                let remark = before[who.end()..].trim_end();
                if let Some(tone) = remark.strip_prefix(" speaking with synced lips") {
                    let tone = tone.strip_suffix(':').ok_or("回显口型说明缺少句界")?;
                    if !tone.is_empty() && !tone.starts_with(',') {
                        return Err("回显口型说明含未知模式".into());
                    }
                    cue = format!("{}{} ", &before[..who.end()], tone);
                } else if !remark.is_empty() && remark != ":" {
                    return Err("回显台词前的发声主体不明确".into());
                }
            } else if !before.trim().is_empty() {
                return Err("回显台词前的发声主体不明确".into());
            }
            restored.push_str(&cue);
            restored.push_str(v["slot"].as_str().ok_or("缺声音槽")?);
            start = m.end();
        }
        restored.push_str(&body[start..]);
    }
    let slots = Regex::new(r"\[\[V\d+\]\]").unwrap();
    if !slots
        .find_iter(&restored)
        .map(|m| m.as_str())
        .eq(expected.iter().map(|v| v["slot"].as_str().unwrap_or("")))
    {
        return Err("局部修订中的声音槽归属、数量或顺序变化".into());
    }
    Ok(restored)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn block() -> Value {
        let voice = |n, text| {
            json!({"slot":format!("[[V{n}]]"),"speaker":"甲","speaker_no":2,
            "language":"Chinese","mode":"sync","text":text})
        };
        json!({"camera_shots":[{"voices":[voice(1,"停。"),voice(2,"走！")]},{"voices":[voice(3,"好。")]}],
            "prompt":"subject_definitions: <Subject 1> is @drama{char-004:甲}; <Subject 2> is @drama{char-007:乙}\nsummary: Turn.\ndetailed_description: [Shot 1] first. [Shot 2] next.\noverall_soundscape: steps."})
    }

    #[test]
    fn timbre_needs_same_speaker_and_complete_body() {
        let b = block();
        let meta="@drama{char-004#voice/ref:甲} supplies timbre only for [[V1]] through [[V3]] and nothing else.";
        let body = "[Shot 1] Wait [[V1]] then [[V2]]. [Shot 2] [[V3]].";
        assert_eq!(
            clean_scope(&b, meta, body),
            meta.replace(" for [[V1]] through [[V3]]", "")
        );
        for bad in [
            meta.replace("甲", "乙"),
            meta.replace("V3", "V4"),
            meta.replace("V1", "V3"),
            meta.replace("timbre", "motion"),
            meta.replace("V1", "V0"),
        ] {
            assert_eq!(clean_scope(&b, &bad, body), bad);
        }
        let mut mixed = b.clone();
        mixed["camera_shots"][0]["voices"][1]["speaker"] = json!("乙");
        assert_eq!(clean_scope(&mixed, meta, body), meta);
        assert_eq!(clean_scope(&b, meta, &body.replace("[[V2]]", "")), meta);
    }

    #[test]
    fn edits_recover_only_unique_verbatim_cues_and_keep_performance() {
        let b = block();
        let raw = "<Subject 1> speaking with synced lips, in a whisper: <d>[Chinese] 停。</d> then [[V2]]";
        let edit = |block: &Value, s: &str| {
            super::super::materialize(block, &json!({"shot_edits":[{"shot":1,"body":s}]}))
        };
        let fixed = edit(&b, raw).unwrap();
        let p = fixed["prompt"].as_str().unwrap();
        assert!(p.contains(
            "<Subject 1>, in a whisper (S2) speaking with synced lips: <d>[Chinese] 停。</d>"
        ));
        assert_eq!(p.matches("<d>").count(), 2);
        assert_eq!(p.matches("speaking with synced lips").count(), 2);
        for bad in [
            raw.replace("停。", "走。"),
            raw.replace("停。", "好。"),
            raw.replace("Chinese", "English"),
            raw.replace("Subject 1", "Subject 2"),
            raw.replace("speaking with synced lips", "off screen"),
            raw.replace("[[V2]]", "[[V1]]"),
            raw.replace("[[V2]]", "[[V2]][[V2]]"),
            "[[V2]] [[V1]]".into(),
            "[[V2]] <d>[Chinese] 停。</d>".into(),
        ] {
            assert!(edit(&b, &bad).is_err(), "{bad}");
        }
        let mut other = b.clone();
        other["camera_shots"][1]["voices"][0]["text"] = json!("停。");
        assert!(edit(&other, raw).is_err());
        let mut bridge = b.clone();
        bridge["camera_shots"][0]["voices"][0]["continues"] = json!(true);
        assert!(edit(&bridge, raw).is_err());
    }
}
