//! 按实际对白和显式音色引用共同核验。匿名通道须明确标注，不能用画外、无口型替代人物音色。
use super::production_guards::classify_dialogue_voice_source;
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    path::Path,
};

/// 每集一次，依据美术角色、别名、配音表解析身份。
pub(super) struct VoiceRoster {
    ids: HashMap<String, String>,
    names: HashSet<String>,
}

impl VoiceRoster {
    /// 与 RenderLab 的实名与别名映射优先级一致，禁止子串猜测。
    pub(super) fn new(styled: &Value, cast: &Value) -> Self {
        let mut ids = HashMap::new();
        for (rows, key) in [
            (&styled["character_sheets"], "asset_id"),
            (&cast["characters"], "character_id"),
        ] {
            for row in rows.as_array().into_iter().flatten() {
                let Some(id) = row[key].as_str().map(str::trim).filter(|id| !id.is_empty()) else {
                    continue;
                };
                ids.insert(id.to_owned(), id.to_owned());
                let aliases = if key == "asset_id" {
                    row["aliases"].as_array()
                } else {
                    None
                };
                for name in std::iter::once(&row["name"])
                    .chain(aliases.into_iter().flatten())
                    .filter_map(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    ids.entry(name.to_owned()).or_insert_with(|| id.to_owned());
                }
            }
        }
        let names = ids.keys().cloned().collect();
        Self { ids, names }
    }
    /// 返回本任务所有必需说话人。未建档项保留独立错误标记，不假定磁盘同名文件可替代。
    pub(super) fn required(&self, block: &Value) -> HashSet<String> {
        let prompt = block["prompt"].as_str().unwrap_or_default();
        block["dialogue_lines"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|line| {
                let sp = line["speaker"]
                    .as_str()
                    .or_else(|| line["character"].as_str())?
                    .trim();
                if sp.is_empty() || !classify_dialogue_voice_source(line, &self.names, prompt).1 {
                    return None;
                }
                Some(
                    self.ids
                        .get(sp)
                        .cloned()
                        .unwrap_or_else(|| format!("uncast-{sp}")),
                )
            })
            .collect()
    }
}

/// 只检查本项目音色文件是否存在，不读取媒体内容。
pub(super) fn available(dir: &Path, id: &str, cast: &Value) -> bool {
    if id.starts_with("uncast-") || id.is_empty() || id.contains(['/', '\\']) {
        return false;
    }
    let voices = dir.join("voices");
    for c in cast["characters"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|c| c["character_id"] == id)
    {
        let local = &c["local_reference_audio"];
        let rel = [
            &local["rel_path"],
            &local["path"],
            local,
            &c["voice_samples"]["primary_timbre"]["rel_path"],
            &c["voice_samples"]["primary_timbre"]["local_path"],
        ]
        .into_iter()
        .filter_map(Value::as_str)
        .map(str::trim)
        .find(|s| !s.is_empty());
        if let Some(raw) = rel {
            let clean = raw.trim_start_matches('/');
            let Some(base) = dir.canonicalize().ok() else {
                return false;
            };
            let Some(file) = Path::new(clean).file_name() else {
                continue;
            };
            if [
                dir.join(clean),
                dir.join(clean.strip_prefix("drama/").unwrap_or(clean)),
                voices.join(file),
            ]
            .iter()
            .any(|p| {
                p.canonicalize()
                    .is_ok_and(|q| q.starts_with(&base) && q.is_file())
            }) {
                return true;
            }
        }
    }
    let prefixes = [format!("{id}_"), format!("{id}.")];
    std::fs::read_dir(voices)
        .into_iter()
        .flatten()
        .flatten()
        .any(|entry| {
            let name = entry.file_name();
            let s = name.to_string_lossy();
            prefixes.iter().any(|prefix| s.starts_with(prefix))
                && !s.contains("singing")
                && matches!(
                    s.rsplit('.')
                        .next()
                        .unwrap_or("")
                        .to_ascii_lowercase()
                        .as_str(),
                    "wav" | "mp3" | "m4a" | "flac" | "ogg"
                )
                && entry.path().is_file()
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn missing_named_offscreen_blocks_even_without_explicit_audio_token() {
        let mut ep = json!({"video_15s_blocks":[{"row_id":"test","prompt":"Voice from the radio.",
            "production_mode":"dynamic_clip","duration_sec":6,
            "dialogue_lines":[{"speaker":"通讯声","voice_source_type":"named_offscreen","line":"收到。"}]}]});
        let verify = |ep: &mut Value| {
            crate::drama::episode_verifier::sync_and_verify_episode_refs(
                ep,
                &std::env::temp_dir(),
                &json!({}),
                &json!({}),
                crate::drama::video_prompt_adapter::resolve_video_model_spec("minimax_h3"),
            )
        };
        let report = verify(&mut ep);
        assert_eq!(report["technical_render_ready"], false);
        assert_eq!(report["missing_voice_files"], json!(["uncast-通讯声"]));
        ep["video_15s_blocks"][0]["dialogue_lines"][0]["voice_source_type"] =
            json!("anonymous_radio");
        let report = verify(&mut ep);
        assert_eq!(report["technical_render_ready"], true);
        assert_eq!(
            report["optional_ambient_voices"][0]["voice_source_type"],
            "anonymous_radio"
        );
    }
    #[test]
    fn cast_alias_overrides_radio_exemption_and_dedups() {
        let roster = VoiceRoster::new(
            &json!({"character_sheets":[{"asset_id":"char-007","name":"阿南","aliases":["南星"]}]}),
            &json!({}),
        );
        let b = json!({"dialogue_lines":[{"speaker":"南星","voice_source_type":"anonymous_radio"},{"speaker":"阿南"},{"speaker":"值班员","voice_source_type":"anonymous_radio"}]});
        assert_eq!(
            roster.required(&b),
            HashSet::from(["char-007".into(), "uncast-值班员".into()])
        );
    }
}
