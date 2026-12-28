//! 以锁定摄影镜头为单位修订。兼容旧整组回包，任何猜测性的时序或台词改动交回待审。
mod voice_echo;
use super::native::{header, speech};
use regex::Regex;
use serde_json::{json, Value};
use std::collections::BTreeSet;

fn voices(b: &Value) -> impl Iterator<Item = &Value> {
    b["camera_shots"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|s| s["voices"].as_array().into_iter().flatten())
}

fn short(v: &Value, colon: &str) -> Option<String> {
    if v["mode"] != "sync"
        || v["from_previous"] == true
        || v["continues"] == true
        || !super::voice::lead(v).is_empty()
    {
        return None;
    }
    Some(speech(v).replacen(" speaking with synced lips:", colon, 1))
}

/// 元数据中的重复标记必须紧邻声纹且在动作正文内有唯一同文副本，其他情况由原校验拒绝。
pub(super) fn dedupe_bindings(b: &Value, p: String) -> String {
    let Some((prefix, rest)) = p.split_once("retention_analysis:") else {
        return p;
    };
    let Some((meta, detail)) = rest.split_once("detailed_description:") else {
        return p;
    };
    let Some((body, _)) = detail.split_once("overall_soundscape:") else {
        return p;
    };
    let mut clean = voice_echo::clean_scope(b, meta, body);
    for v in voices(b) {
        let Some(slot) = v["slot"].as_str().filter(|s| !s.is_empty()) else {
            continue;
        };
        let full = speech(v);
        let redundant = if body.matches(slot).count() == 1 {
            slot.to_owned()
        } else if body.matches(&full).count() == 1 {
            if clean.contains(&full) {
                full
            } else {
                short(v, "").unwrap_or(full)
            }
        } else {
            continue;
        };
        let Some((_, tail)) = clean.split_once(&redundant) else {
            continue;
        };
        let Some(token) = tail
            .trim_start()
            .strip_prefix("@drama{")
            .and_then(|s| s.split_once('}'))
        else {
            continue;
        };
        if clean.matches(&redundant).count() == 1
            && token.0.contains("#voice/")
            && v["speaker"]
                .as_str()
                .is_some_and(|s| token.0.ends_with(&format!(":{s}")))
        {
            clean = clean.replacen(&redundant, "", 1);
        }
    }
    format!("{prefix}retention_analysis:{clean}detailed_description:{detail}")
}

// 局部修订无权改声轨。有些回包把原声音尾段也带回来，仅消去完整、相同的副本。
fn visual_patch<'a>(raw: &'a str, baseline: &str) -> Result<&'a str, String> {
    let raw = raw.trim();
    let Some((picture, suffix)) = raw.split_once("overall_soundscape:") else {
        return Ok(raw);
    };
    let same = suffix.trim().replace("\r\n", "\n") == baseline.trim().replace("\r\n", "\n");
    if !picture.trim_end_matches([' ', '\t']).ends_with('\n')
        || !same
        || suffix.trim().is_empty()
        || suffix.contains("overall_soundscape:")
        || suffix.matches("non_diegetic_music:").count() > 1
    {
        return Err("局部画面修订夹带不同或不完整的声音段，请改用完整任务修订".into());
    }
    Ok(picture.trim())
}

fn map_body(b: &Value, p: &str, patches: &[Value]) -> Result<String, String> {
    let shots = b["camera_shots"].as_array().ok_or("缺摄影镜头")?;
    let (pre, rest) = p.split_once("detailed_description:").ok_or("缺动作段")?;
    let (body, end) = rest.split_once("overall_soundscape:").ok_or("缺声音段")?;
    let marks: Vec<_> = Regex::new(r"(?i)\[shot\s+\d+\]")
        .unwrap()
        .find_iter(body)
        .map(|m| m.start())
        .collect();
    if marks.len() != shots.len() || marks.is_empty() || !body[..marks[0]].trim().is_empty() {
        return Err("摄影镜头数量或开头不符".into());
    }
    let mut out = format!("{pre}detailed_description:{}", &body[..marks[0]]);
    for (i, s) in shots.iter().enumerate() {
        let old = &body[marks[i]..marks.get(i + 1).copied().unwrap_or(body.len())];
        let locked = header(i, s);
        if let Some(edit) = patches.iter().find(|r| r["shot"] == i + 1) {
            let raw = visual_patch(edit["body"].as_str().ok_or("缺修订正文")?, end)?;
            let raw = super::patch_format::strip_echo(raw, i, &locked);
            let mut replacement = voice_echo::restore(b, s, raw)?;
            if replacement.is_empty()
                || [
                    "[Shot ",
                    "<d>",
                    "</d>",
                    "<scenetrans>",
                    "(S",
                    "@drama{",
                    "subject_definitions:",
                    "retention_analysis:",
                    "summary:",
                    "detailed_description:",
                    "overall_soundscape:",
                    "non_diegetic_music:",
                ]
                .iter()
                .any(|k| replacement.contains(k))
            {
                return Err("局部正文含额外控制字段或为空".into());
            }
            for v in s["voices"].as_array().into_iter().flatten() {
                let slot = v["slot"]
                    .as_str()
                    .filter(|x| !x.is_empty())
                    .ok_or("缺声音槽")?;
                if replacement.matches(slot).count() != 1 {
                    return Err(format!("第{}镜须原位保留 {slot}", i + 1));
                }
                replacement = replacement.replacen(slot, &speech(v), 1);
            }
            out.push_str(&locked);
            out.push_str(&replacement);
            out.push_str(&old[old.trim_end().len()..]);
        } else if patches.is_empty() {
            let alias = locked.replace(", the camera cuts to ", ", cut to ");
            let mut part = old.replacen(&alias, &locked, usize::from(old.starts_with(&alias)));
            for v in s["voices"].as_array().into_iter().flatten() {
                if v["continues"] == true {
                    let exact = speech(v);
                    let stem =
                        exact.trim_end_matches(" Voice continues seamlessly across the cut.");
                    for pronoun in ["Her", "His", "Their"] {
                        let alias =
                            format!("{stem} {pronoun} voice carries naturally across the cut.");
                        part = part.replacen(&alias, &exact, 1);
                    }
                }
                if let Some(tag) = short(v, ":") {
                    if part.matches(&tag).count() == 1 {
                        part = part.replacen(&tag, &speech(v), 1);
                    }
                }
            }
            out.push_str(&part)
        } else {
            out.push_str(old)
        }
    }
    out.push_str("overall_soundscape:");
    out.push_str(end);
    Ok(if patches.is_empty() {
        dedupe_bindings(b, out)
    } else {
        out
    })
}

/// 先在候选副本内生成完整提示词，随后走原绑定与终审门禁。
pub(super) fn materialize(b: &Value, r: &Value) -> Result<Value, String> {
    let mut row = r.clone();
    if let Some(edits) = r.get("shot_edits") {
        let rows = edits
            .as_array()
            .filter(|a| !a.is_empty())
            .ok_or("镜头修订为空")?;
        if !r["prompt"].is_string()
            && (r.get("prompt").is_some() || r.get("referenced_assets").is_some())
        {
            return Err("局部修订不能同时覆盖整组或引用".into());
        }
        let mut ids = BTreeSet::new();
        for e in rows {
            let id = e["shot"].as_u64().unwrap_or_default();
            if id == 0
                || id > b["camera_shots"].as_array().map_or(0, Vec::len) as u64
                || !ids.insert(id)
                || e.as_object().is_none_or(|o| o.len() != 2)
            {
                return Err("镜号重复、越界或包含额外字段".into());
            }
        }
        let local = map_body(b, b["prompt"].as_str().ok_or("缺基线")?, rows)?;
        if let Some(raw) = r["prompt"].as_str() {
            let full = map_body(b, raw, &[])?;
            if !super::patch_format::agrees(&full, &local, rows) {
                return Err("局部修订与整稿在同一镜的内容不一致，请保留一种改法".into());
            }
            row.as_object_mut().unwrap().remove("shot_edits");
            row["prompt"] = json!(full);
        } else {
            row["prompt"] = json!(local);
        }
    } else if let Some(p) = r["prompt"].as_str() {
        row["prompt"] = json!(map_body(b, p, &[])?);
    }
    Ok(row)
}

#[test]
fn repeated_audio_must_be_the_whole_original_suffix() {
    let sound = "overall_soundscape:\nA cup clinks.\n\nnon_diegetic_music: N/A";
    let prompt = format!("detailed_description: [Shot 1] A hand.\n{sound}");
    let b = json!({"camera_shots":[{}],"prompt":prompt});
    let apply = |body: &str| materialize(&b, &json!({"shot_edits":[{"shot":1,"body":body}]}));
    let plain = apply("The hand opens.").unwrap();
    assert_eq!(
        plain["prompt"],
        prompt.replace("A hand.", "The hand opens.")
    );
    let echoed = format!("The hand opens.\n\n{sound}");
    assert_eq!(apply(&echoed).unwrap()["prompt"], plain["prompt"]);
    assert_eq!(
        apply(&echoed.replace('\n', "\r\n")).unwrap()["prompt"],
        plain["prompt"]
    );
    for bad in [
        echoed.replace("clinks", "falls"),
        echoed.replace("N/A", "piano"),
        echoed.replace("The hand opens.", "summary: override"),
        echoed.replace("\n\nnon_diegetic_music: N/A", ""),
        format!("{echoed}\n{sound}"),
        format!("{echoed}\n[Shot 2] cut"),
        sound.to_owned(),
    ] {
        assert!(apply(&bad).is_err(), "{bad}");
    }
}
