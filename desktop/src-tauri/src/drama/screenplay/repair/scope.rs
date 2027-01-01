//! 复用生产校验定位可修订范围。只暴露失败记录的局部路径，不向模型授予全稿写权。
use super::*;
use crate::drama::{critic_output, video_prompt_adapter::VideoModelSpec};

pub(super) fn ordinal(s: &str, prefix: &str) -> Option<usize> {
    let raw = s.strip_prefix(prefix)?.trim_start();
    let n = raw
        .split(|c: char| !c.is_ascii_digit())
        .next()?
        .parse::<usize>()
        .ok()?;
    n.checked_sub(1)
}

impl Fault {
    pub(super) fn new(reason: String) -> Self {
        Self {
            reason,
            ..Self::default()
        }
    }
    pub(super) fn fields(&mut self, doc: &Value, path: &str, keys: &[&str]) {
        for key in keys {
            let p = format!("{path}/{key}");
            if doc.pointer(&p).is_some_and(|v| !v.is_null()) {
                self.allowed.insert(p);
            }
        }
    }
}

/// 对任务内的表演与时间分配开放局部修改。可由用户直接确认的既有排演候选仍保留。
pub(in crate::drama::screenplay) fn director(
    stage: &direct::Stage<'_>,
    doc: &Value,
    plan: &Value,
) -> Option<Fault> {
    let err = stage.project(doc, plan).err()?;
    let mut fault = Fault::new(schedule_review::explain(plan, stage.max, err.clone()));
    if stage.proposal(doc, plan).is_some() {
        return Some(fault);
    }
    intake::direction(&mut fault, plan, &err);
    Some(fault)
}

// 逐镜检查可识别的完整表，形态错误不交付。只将能定位的字段留到修订后重新校验。
fn translation_fault(doc: &Value, msg: String) -> Fault {
    let mut fault = Fault::new(msg);
    for (i, row) in doc["blocks"].as_array().into_iter().flatten().enumerate() {
        let base = format!("/blocks/{i}");
        for key in ["summary", "overall_soundscape"] {
            if row[key]
                .as_str()
                .is_some_and(|s| v2_guard::reject_embedded_machine_tags(key, s).is_err())
            {
                fault.fields(doc, &base, &[key]);
            }
        }
        for (name, note) in row["retention_notes"].as_object().into_iter().flatten() {
            if note.as_str().is_some_and(|v| {
                v2_guard::reject_embedded_machine_tags("retention_notes", v).is_err()
            }) {
                let escaped = name.replace('~', "~0").replace('/', "~1");
                fault
                    .allowed
                    .insert(format!("{base}/retention_notes/{escaped}"));
            }
        }
        for (j, shot) in row["shots"].as_array().into_iter().flatten().enumerate() {
            let Some(n) = shot["shot"].as_u64().filter(|n| *n > 0) else {
                continue;
            };
            let Some(segs) = shot["segments"].as_array() else {
                fault.array_field(doc, &format!("{base}/shots/{j}"), "segments");
                continue;
            };
            let status = segs
                .iter()
                .map(|s| v2_guard::validate_v2_segment(s, n))
                .collect::<Result<Vec<_>, _>>();
            if !status.is_ok_and(|flags| flags.contains(&true)) {
                fault.fields(doc, &format!("{base}/shots/{j}"), &["segments"]);
            }
        }
    }
    fault
}

/// 仅将可精确定位的转写问题留给当前端点处理。调用者交付前须重跑完整守卫。
pub(in crate::drama) fn translation_input(doc: &mut Value) -> Result<(), String> {
    if let Err(e) = v2_guard::validate_v2_batch_response(doc) {
        if translation_fault(doc, e.clone()).allowed.is_empty() && batch::rows(doc).is_none() {
            return Err(e);
        }
    }
    Ok(())
}

/// 转写按 block_index 定位原行，拒绝未定位、缺行或重复行的猜测性重排。
pub(in crate::drama) fn translator(
    doc: &Value,
    blocks: &[Value],
    chunk: &[usize],
    assets: &[String],
    voices: &[String],
) -> Option<Fault> {
    if let Some(fault) = batch::incomplete(doc, blocks, chunk, assets, voices) { return Some(fault); }
    if let Err(e) = v2_guard::validate_v2_batch_response(&mut doc.clone()) {
        return Some(translation_fault(doc, e));
    }
    let errors = v2_guard::assemble_v2_batch(blocks, chunk, doc, assets, voices).err()?;
    let mut issue = Fault::new(errors.join("；"));
    let Some(rows) = doc["blocks"].as_array() else {
        return Some(issue);
    };
    for (i, row) in rows.iter().enumerate() {
        let id = row["block_index"].as_u64().unwrap_or_default();
        if rows.iter().filter(|b| b["block_index"] == id).count() != 1
            || !errors
                .iter()
                .any(|msg| msg.starts_with(&format!("S{id:02} ")))
        {
            continue;
        }
        issue.fields(
            doc,
            &format!("/blocks/{i}"),
            &[
                "summary",
                "overall_soundscape",
                "retention_notes",
                "referenced_assets",
            ],
        );
        for j in 0..row["shots"].as_array().map_or(0, Vec::len) {
            issue.fields(doc, &format!("/blocks/{i}/shots/{j}"), &["segments"]);
        }
    }
    Some(issue)
}

/// 在独立副本试用终审。校验未过、待回看、接力被挂起三者不互相替代。
pub(in crate::drama) fn critic(
    doc: &Value,
    ep: &Value,
    chapter: &str,
    styled: &Value,
    cast: &Value,
    objects: &[String],
    spec: VideoModelSpec,
) -> Option<Fault> {
    let mut res = doc.clone();
    revisions::normalize(&mut res);
    let mut trial = ep.clone();
    let result = (|| -> AppResult<()> {
        let rows =
            critic_output::reviewed(&res, ep["video_15s_blocks"].as_array().map_or(0, Vec::len))?;
        review::record(&mut trial, &res, chapter)?;
        revisions::apply(&mut trial, &res, rows, styled, cast, objects, spec)?;
        Ok(())
    })();
    if let Err(e) = result {
        return Some(Fault::new(e.message));
    }
    let report = &trial["screenplay_review"]["revisions"];
    let Some(rejected) = report["rejected"].as_array().filter(|a| !a.is_empty()) else {
        return verdict::inspect(doc, &mut trial, spec);
    };
    let mut fault = Fault::new(report["issues"].to_string());
    let roster = crate::drama::voice_requirements::VoiceRoster::new(styled, cast);
    for (i, row) in doc["blocks"].as_array().into_iter().flatten().enumerate() {
        if !rejected
            .iter()
            .any(|r| r["block_index"] == row["block_index"])
        {
            continue;
        }
        let Some(n) = row["block_index"].as_u64().and_then(|v| v.checked_sub(1)) else {
            continue;
        };
        let b = &ep["video_15s_blocks"][n as usize];
        let prefix = format!("/blocks/{i}");
        if let Some(rows) = row["shot_edits"].as_array() {
            let mut bad = vec![];
            for (j, e) in rows.iter().enumerate() {
                let single = json!({"shot_edits":[e]});
                let check = edits::materialize(b, &single).and_then(|patch| {
                    let mut next = b.clone();
                    crate::drama::storyboard_critic::apply_pass3_block_revision(
                        &mut next, &patch, cast, objects, spec,
                    );
                    revisions::validate(b, &mut next, styled, cast, spec, &roster)
                });
                if let Err(reason) = check {
                    fault
                        .reason
                        .push_str(&format!("\n任务 {} 镜 {}：{reason}", n + 1, e["shot"]));
                    bad.push(j);
                }
            }
            for j in 0..rows.len() {
                if bad.is_empty() || bad.contains(&j) {
                    let base = format!("{prefix}/shot_edits/{j}");
                    fault.missing(doc, &base, "body");
                    if let Some(lock) = focused::lock(b, &rows[j]) {
                        fault.locks.insert(format!("{base}/body"), lock);
                    }
                }
            }
        } else {
            fault.fields(doc, &prefix, &["prompt"]);
        }
    }
    Some(fault)
}
