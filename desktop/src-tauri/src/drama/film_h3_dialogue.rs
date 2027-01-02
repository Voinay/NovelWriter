//! 短片 H3 转写与验收共用的发声人合同。只处理对白标记，不从画面、听者或音色卡猜测发声人。
//! 每段按分镜发声顺序分配 S 编号，同一人跨镜复用。视觉编号独立按源引用顺序解析。

use regex::Regex;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::LazyLock;

static SPOKEN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)<d>(?:\[[^\]]+\]\s*)?(.*?)</d>").unwrap());
static CLOCK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\d+(?:\.\d+)?\s*[–—-]\s*\d+(?:\.\d+)?\s*s\s*[:：]?\s*$").unwrap()
});
static CHANNEL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\(S(\d+)\)").unwrap());
// 兼容已有的简短英文发声标记。其余表演、动作和听者反应写在标记前，全部保持原文。
static SPEECH: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:says?|calls?|speaks?|asks?|replies|answers?|whispers?|shouts?|yells?|cries|murmurs?|narrates?|voice[- ]over|off[- ]screen)(?:\s+(?:out|softly|quietly|aloud))?(?:\s+to\s+(?:<Subject\s+\d+>|[\p{L}\p{M}0-9_·'-]+))?$").unwrap()
});

/// 转写输入和回包核验分别从原始分镜独立创建，绝不使用模型返回的映射。
#[derive(Default)]
pub(crate) struct Speakers {
    slots: HashMap<String, usize>,
}

/// 本地草稿的发声提示。验收时只接受源分镜中已有的传声方式和表演提示。
pub(crate) fn local_label(name: &str, delivery: Option<&str>, note: Option<&str>) -> String {
    let mode = match delivery {
        Some("voice_over") => "旁白",
        Some("off_screen") => "画外",
        Some("phone_or_speaker") => "设备传声",
        _ => "",
    };
    [name, mode, note.unwrap_or("")]
        .into_iter()
        .filter(|v| !v.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

impl Speakers {
    fn slot(&mut self, name: &str) -> usize {
        let next = self.slots.len() + 1;
        *self.slots.entry(name.to_owned()).or_insert(next)
    }

    /// 仅在临时转写载荷写入可原样复制的前缀；画外音无需图像槽位。
    pub(crate) fn attach(block: &mut Value) {
        let mut speakers = Self::default();
        for shot in block
            .get_mut("camera_shots")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            for voice in shot
                .get_mut("voices")
                .and_then(Value::as_array_mut)
                .into_iter()
                .flatten()
            {
                if line(voice).is_none() {
                    continue;
                }
                let name = speaker(voice);
                if !name.is_empty() {
                    let slot = speakers.slot(name);
                    voice["speaker_cue"] = Value::String(format!("{name} (S{slot}):"));
                }
            }
        }
    }

    /// 声音只在所属镜内按原顺序消费。旧稿无逐镜声音时由调用方传整段的 dialogue_lines。
    pub(crate) fn verify(
        &mut self,
        scope: &str,
        body: &str,
        tags: &[&str],
        voices: &Value,
    ) -> Result<(), String> {
        let mut spoken = SPOKEN.captures_iter(body);
        let mut previous_end = 0;
        let mut count = 0;
        for voice in voices.as_array().into_iter().flatten() {
            let Some(expected) = line(voice) else {
                continue;
            };
            let name = speaker(voice);
            let item = spoken
                .next()
                .ok_or_else(|| format!("{scope} 缺少对白「{expected}」"))?;
            let tag = item.get(0).unwrap();
            if normalized(&item[1]) != normalized(expected) {
                return Err(format!(
                    "{scope} 对白「{}」与源台词「{expected}」不一致",
                    &item[1]
                ));
            }
            let prefix = &body[previous_end..tag.start()];
            let source_label = local_label(
                name,
                voice["delivery"].as_str(),
                voice["vocal_note"]
                    .as_str()
                    .or_else(|| voice["vocal_bracket"].as_str()),
            );
            if !name.is_empty()
                && !owns_cue(prefix, name, self.slot(name), tags)
                && !prefix
                    .trim_end()
                    .strip_suffix(source_label.trim())
                    .is_some_and(valid_boundary)
            {
                return Err(format!(
                    "{scope} 台词「{expected}」发声人标记与「{name}」不符"
                ));
            }
            previous_end = tag.end();
            count += 1;
        }
        if body.matches("<d>").count() != count || body.matches("</d>").count() != count {
            return Err(format!("{scope} 包含多余或不完整的对白标记"));
        }
        Ok(())
    }
}

fn line(voice: &Value) -> Option<&str> {
    voice["text"]
        .as_str()
        .or_else(|| voice["line"].as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn speaker(voice: &Value) -> &str {
    voice["speaker"].as_str().unwrap_or("").trim()
}

fn normalized(s: &str) -> String {
    s.trim()
        .trim_matches(['"', '\'', '“', '”', '「', '」', '『', '』'])
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn owns_cue(prefix: &str, name: &str, slot: usize, tags: &[&str]) -> bool {
    let prefix = prefix
        .trim_end()
        .trim_end_matches([':', '：', ',', '，'])
        .trim_end();
    if matches_cue(prefix, name, slot) {
        return true;
    }
    tags.iter().enumerate().any(|(i, tag)| {
        let Some((id, label)) = tag
            .strip_prefix("@drama{")
            .and_then(|s| s.strip_suffix('}'))
            .and_then(|s| s.split_once(':'))
        else {
            return false;
        };
        let same = id == name
            || label == name
            || label.rsplit_once('·').is_some_and(|(base, _)| base == name);
        same && matches_cue(prefix, &format!("<Subject {}>", i + 1), slot)
    })
}

// 只认独立发声子句的主语。姓名作为宾语、同名字串或上一句台词出现均不能证明归属。
fn matches_cue(prefix: &str, label: &str, slot: usize) -> bool {
    prefix.match_indices(label).any(|(start, _)| {
        let end = start + label.len();
        valid_boundary(&prefix[..start]) && valid_suffix(&prefix[end..], slot)
    })
}

fn valid_boundary(before: &str) -> bool {
    let before = before.trim_end_matches([' ', '\t']);
    before.is_empty()
        || before.ends_with([
            '.', '。', '!', '！', '?', '？', ';', '；', ',', '，', ']', '\n',
        ])
        || CLOCK.is_match(before)
}

fn valid_suffix(after: &str, slot: usize) -> bool {
    if !after.is_empty() && !after.starts_with(char::is_whitespace) && !after.starts_with('(') {
        return false;
    }
    let mut rest = after.trim();
    if let Some(c) = CHANNEL.captures(rest) {
        if c[1].parse::<usize>().ok() != Some(slot) {
            return false;
        }
        rest = rest[c.get(0).unwrap().end()..].trim();
    }
    rest.is_empty() || SPEECH.is_match(rest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn binding_follows_speaker_and_shot_even_with_repeated_lines() {
        let mut block = json!({"camera_shots":[
            {"voices":[{"speaker":"Ann","text":"Hi","delivery":"off_screen"},
                       {"speaker":"Bo","text":"Hi"}]},
            {"voices":[{"speaker":"Ann","text":"Bye","delivery":"phone_or_speaker"}]}
        ]});
        Speakers::attach(&mut block);
        let a = &block["camera_shots"][0]["voices"];
        let b = &block["camera_shots"][1]["voices"];
        assert_eq!(a[0]["speaker_cue"], "Ann (S1):");
        assert_eq!(a[1]["speaker_cue"], "Bo (S2):");
        assert_eq!(b[0]["speaker_cue"], "Ann (S1):");
        assert_eq!(b[0]["delivery"], "phone_or_speaker");
        let mut check = Speakers::default();
        check
            .verify(
                "A",
                "0–3s Anna waits. Ann (S1): <d>[English] Hi</d> Bo (S2): <d>Hi</d>",
                &[],
                a,
            )
            .unwrap();
        check
            .verify("B", "3-6s On the phone. Ann (S1): <d>Bye</d>", &[], b)
            .unwrap();
        for bad in [
            "Bo (S2): <d>Hi</d> Ann (S1): <d>Hi</d>",
            "Ann (S2): <d>Hi</d> Bo (S1): <d>Hi</d>",
            "Ann (S1): <d>Hi</d> <d>Hi</d>",
            "Ann (S1): <d>Hi</d> Bo (S2): <d>Hi</d><d>",
        ] {
            assert!(
                Speakers::default().verify("A", bad, &[], a).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn speaker_is_not_an_addressee_or_a_substring_of_another_identity() {
        let tags = ["@drama{char-x:安娜}", "@drama{char-y:安·旧衣}"];
        for ok in [
            "安 (S1):",
            "<Subject 2> (S1) calls",
            "Facing Jane, 安 says to Jane",
        ] {
            assert!(owns_cue(ok, "安", 1, &tags), "{ok}");
        }
        for bad in [
            "Jane says to 安",
            "Jane says to <Subject 2>",
            "Facing 安, Jane says",
            "安 turns. Jane calls",
            "安 says to Jane. Jane speaks",
            "安娜 (S1) says",
            "<Subject 1> (S1) calls",
            "安 (S2):",
            "(S1) says",
        ] {
            assert!(!owns_cue(bad, "安", 1, &tags), "{bad}");
        }
    }

    #[test]
    fn only_source_approved_performance_notes_can_follow_a_local_speaker() {
        let v = json!([{"speaker":"老周","text":"等一下","delivery":"off_screen","vocal_note":"慢、平静"}]);
        let ok = |cue: &str| {
            Speakers::default()
                .verify("A", &format!("{cue} <d>等一下</d>"), &[], &v)
                .is_ok()
        };
        assert!(ok("来电\n老周 画外 慢、平静"));
        assert!(!ok("Jane says to 老周 画外 慢、平静"));
        assert!(!ok("老周 watches Jane speak"));
    }
}
