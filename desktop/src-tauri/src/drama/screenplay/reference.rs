//! H3 的主体号随分镜，图片号随导出端实际素材顺序。只在新生成或整稿修订时补用途。
use crate::drama::video_prompt_adapter::VideoModelSpec;
use regex::Regex;
use serde_json::Value;
use std::collections::HashSet;

/// 仅在原生导演稿中调用，拒绝抢占动态接力图与声纹的物理编号。
pub(super) fn check(p: &str) -> Result<(), String> {
    if Regex::new(r"(?i)<(?:picture|audio|video)\s*\d+>")
        .unwrap()
        .is_match(p)
    {
        return Err("物理素材序号由送模端按实际顺序分配，请使用主体号及资产引用".into());
    }
    if let Some((defs, rest)) = p.split_once("summary:") {
        if let Some((_, meta)) = rest.split_once("retention_analysis:") {
            let note = meta.split("detailed_description:").next().unwrap_or("");
            let count = crate::drama::h3_sections::picture_body(p)
                .map_or(0, |body| body.matches("[Shot ").count());
            for cap in Regex::new(r"\[Shot (\d+)\]").unwrap().captures_iter(note) {
                if !cap[1].parse::<usize>().is_ok_and(|n| n > 0 && n <= count) {
                    return Err(format!("参考用途指向不存在的摄影镜头 {}", &cap[1]));
                }
            }
            for tag in Regex::new(r"<Subject \d+>").unwrap().find_iter(note) {
                if !defs.contains(tag.as_str()) {
                    return Err(format!("参考用途引用未定义的 {}", tag.as_str()));
                }
            }
        }
    }
    Ok(())
}

/// 主体定义、声音绑定、表演正文和明确指定的特殊用途一律保留。超预算不截正文。
pub(in crate::drama) fn complete(b: &mut Value, spec: VideoModelSpec) {
    if spec.id != "minimax_h3" || !super::is_supported_version(&b["director_version"]) {
        return;
    }
    let Some(p) = b["prompt"].as_str() else {
        return;
    };
    let mut clean = compact_meta(p);
    if let Some(shots) = b["camera_shots"].as_array().filter(|s| !s.is_empty()) {
        clean = crate::drama::h3_sections::layout(&clean, shots.len());
        clean = crate::drama::h3_sections::reference_mode(&clean, spec.max_prompt_chars);
    }
    let candidate = scoped(&clean)
        .filter(|s| s.chars().count() <= spec.max_prompt_chars)
        .unwrap_or(clean);
    if candidate != p && candidate.chars().count() <= spec.max_prompt_chars {
        b["prompt"] = Value::String(candidate);
    }
}

// 仅清理用途段中明确的“没有单独图卡”插语。保留后半句的形态、部位及所有声纹标签。
fn compact_meta(p: &str) -> String {
    let Some((prefix, tail)) = p.split_once("retention_analysis:") else {
        return p.to_owned();
    };
    let Some((meta, rest)) = tail.split_once("detailed_description:") else {
        return p.to_owned();
    };
    let clean = Regex::new(
        r"(?i)\s+has no (?:standalone|dedicated|separate) image reference and (is|remains|keeps)\b",
    )
    .unwrap()
    .replace_all(meta, " $1");
    let clean = Regex::new(
        r"(?i)\s+without (?:a |its own )?(?:standalone|dedicated|separate) image reference([.;])",
    )
    .unwrap()
    .replace_all(&clean, "$1");
    format!("{prefix}retention_analysis:{clean}detailed_description:{rest}")
}

fn scoped(p: &str) -> Option<String> {
    let (defs, rest) = p.split_once("summary:")?;
    let (_, meta) = rest.split_once("retention_analysis:")?;
    let (retain, rest) = meta.split_once("detailed_description:")?;
    let (body, _) = rest.split_once("overall_soundscape:")?;
    let defs = defs.trim_start().strip_prefix("subject_definitions:")?;
    let binding = Regex::new(r"(<Subject [1-9]\d*>)\s*(?:\([^()<>{}]*\)\s*)?is\s+@drama\{((char|scene|prop)-[\w-]+):[^{}]+\}").unwrap();
    // 两名角色已由同一句明确限定轮廓或外貌，用途不再重复追加。
    let pair=binding.captures_iter(defs).filter(|c|&c[3]=="char").count()==2 &&
        Regex::new(r"(?i)\b(?:keep|preserve|retain|match) both (?:character )?(?:silhouettes|identities|faces)\b").unwrap().is_match(retain);
    let mut notes = vec![];
    let mut seen = HashSet::new();
    let mut ids = HashSet::new();
    for c in binding.captures_iter(defs) {
        let tag = c.get(1)?.as_str();
        if !seen.insert(tag) || !ids.insert(c.get(2)?.as_str()) {
            return None;
        }
        if retain.contains(tag) || !body.contains(tag) || (pair && &c[3] == "char") {
            continue;
        }
        let role = match &c[3] {
            "char" => "identity with freely changing pose",
            "scene" => "layout with camera-dependent framing",
            "prop" => "design with state set by the action",
            _ => continue,
        };
        notes.push(format!("{tag} {role}"));
    }
    if notes.is_empty()
        || seen.len() != defs.matches("<Subject ").count()
        || seen.len() != defs.matches("@drama{").count()
    {
        return None;
    }
    let pos = p.len() - meta.len() + retain.trim_end().len();
    Some(format!(
        "{} Where visible, match {}.{}",
        &p[..pos],
        notes.join(", "),
        &p[pos..]
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drama::video_prompt_adapter::resolve_video_model_spec;
    use serde_json::json;
    const SAMPLE: &str = "subject_definitions: <Subject 1> (vendor) is @drama{char-001:甲}; <Subject 2> is @drama{scene-002:小店}; <Subject 3> is @drama{prop-001:纸杯}.\nsummary: A spill.\nretention_analysis: <Subject 2> for color only. @drama{char-001#voice/abc:甲}\ndetailed_description: [Shot 1] <Subject 1> sets <Subject 3> on a shelf inside <Subject 2>.\noverall_soundscape: Wind.\nnon_diegetic_music: N/A";
    #[test]
    fn preserve_custom_scope_audio_body_and_dynamic_labels() {
        let spec = resolve_video_model_spec("minimax_h3");
        let mut b = json!({"prompt":SAMPLE,"director_version":super::super::VERSION});
        complete(&mut b, spec);
        let out = b["prompt"].as_str().unwrap().to_string();
        assert!(out.contains("<Subject 1> identity") && out.contains("<Subject 3> design"));
        assert!(out.contains("<Subject 2> for color only. @drama{char-001#voice/abc:甲}"));
        assert!(!out.contains("layout"));
        assert_eq!(
            out.split_once("detailed_description:").unwrap().1,
            SAMPLE.split_once("detailed_description:").unwrap().1
        );
        complete(&mut b, spec);
        assert_eq!(b["prompt"], out);
        assert!(check(&out).is_ok());
        assert!(check(&out.replace("color only", "color only like <Subject 9>")).is_err());
        assert!(check("<Picture 1>").is_err());
        assert!(check("<Audio 2>").is_err());
        assert!(scoped(&SAMPLE.replace("<Subject 3>", "<Subject 1>")).is_none());
    }

    #[test]
    fn never_rewrite_unscoped_legacy_other_model_or_oversize() {
        let mut b = json!({"prompt":SAMPLE});
        let mut spec = resolve_video_model_spec("minimax_h3");
        complete(&mut b, spec);
        assert_eq!(b["prompt"], SAMPLE);
        b["director_version"] = json!(super::super::VERSION);
        complete(&mut b, resolve_video_model_spec("happywan"));
        assert_eq!(b["prompt"], SAMPLE);
        spec.max_prompt_chars = SAMPLE.chars().count();
        complete(&mut b, spec);
        assert_eq!(b["prompt"], SAMPLE);
    }

    #[test]
    fn metadata_cannot_create_an_extra_camera_cut() {
        let p="retention_analysis: [Shot 2] palette.\ndetailed_description: [Shot 1] Hand. [Shot 2] Smile.\noverall_soundscape: Rain.";
        let b = json!({"director_version":super::super::VERSION,"camera_shots":[{"start_ms":0},{"start_ms":1100}]});
        let out = super::super::native::expand(&b, p.into());
        assert!(out.starts_with("retention_analysis: [Shot 2] palette."));
        assert_eq!(out.matches("the camera cuts").count(), 1);
    }
}
