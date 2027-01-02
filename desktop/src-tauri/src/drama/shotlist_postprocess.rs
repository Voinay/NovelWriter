//! 剧本分镜后处理与资产落盘补齐器（零 LLM 费用、100% 确定性）。
//!
//! 解决下游渲染端（AI-Canvas / RenderLab）对 `drama_pack.json` 与 `voice_casting.json` 的结构契约要求：
//! 1. 扫描 `drama/voices/` 自动回填缺失的 `local_reference_audio.rel_path`；
//! 2. 收集视觉资产胶囊（含场景 `state_variants` 如 `scene-001__state-01`）；
//! 3. 按 `dialogue_lines[].speaker` 顺序确定性补全 `@drama{<cid>#voice/clip-<cid>-ref:<name>}`；
//! 4. 同步回填 `present_asset_ids`、`episode_asset_roster`、`shotlist_rows`、`episode_creative` 与 `bgm_cue_sheet.cues[].track_id`。

use regex::Regex;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::drama::video_prompt_adapter::VideoModelSpec;

/// 收集供分镜编译器使用的全部 `@drama` 视觉资产胶囊（含场景 `state_variants`）。
pub fn collect_visual_asset_tokens(styled_assets: &Value) -> Vec<String> {
    let mut out: Vec<String> = ["character_sheets", "scene_sheets", "prop_sheets"]
        .iter()
        .flat_map(|k| styled_assets.get(*k).and_then(Value::as_array).cloned().unwrap_or_default())
        .filter_map(|it| Some(format!("@drama{{{}:{}}}", it.get("asset_id")?.as_str()?, it.get("name")?.as_str()?)))
        .collect();
    if let Some(chars) = styled_assets.get("character_sheets").and_then(Value::as_array) {
        for ch in chars {
            let (cid, cnm) = (ch.get("asset_id").and_then(Value::as_str).unwrap_or(""), ch.get("name").and_then(Value::as_str).unwrap_or(""));
            if cid.is_empty() || cnm.is_empty() { continue; }
            for (vi, v) in ch.get("outfit_variants").and_then(Value::as_array).into_iter().flatten().enumerate() {
                let vid = v.get("asset_id").and_then(Value::as_str).filter(|s| !s.is_empty()).map(String::from).unwrap_or_else(|| format!("{cid}__outfit-{:02}", vi + 1));
                let vnm = v.get("variant_name").or_else(|| v.get("label")).and_then(Value::as_str).unwrap_or("换装形态");
                out.push(format!("@drama{{{vid}:{cnm}·{vnm}}}"));
            }
        }
    }
    if let Some(scenes) = styled_assets.get("scene_sheets").and_then(Value::as_array) {
        for sc in scenes {
            let (sid, snm) = (sc.get("asset_id").and_then(Value::as_str).unwrap_or(""), sc.get("name").and_then(Value::as_str).unwrap_or(""));
            if sid.is_empty() || snm.is_empty() { continue; }
            if let Some(vars) = sc.get("state_variants").and_then(Value::as_array) {
                for (vi, v) in vars.iter().enumerate() {
                    let vid = v.get("asset_id").and_then(Value::as_str).filter(|s| !s.is_empty()).map(String::from).unwrap_or_else(|| format!("{sid}__state-{:02}", vi + 1));
                    let vnm = v.get("variant_name").or_else(|| v.get("label")).and_then(Value::as_str).unwrap_or("状态变体");
                    out.push(format!("@drama{{{vid}:{snm}·{vnm}}}"));
                }
            }
        }
    }
    out
}

fn find_voice_file_for_cid(voices_dir: &Path, cid: &str) -> Option<(String, String, u64)> {
    for (fname, mime) in [
        (format!("{cid}_breeze_ref.wav"), "audio/wav"),
        (format!("{cid}_ref.wav"), "audio/wav"),
        (format!("{cid}_ref.mp3"), "audio/mpeg"),
        (format!("{cid}_breeze_ref.mp3"), "audio/mpeg"),
        (format!("{cid}_ref.m4a"), "audio/mp4"),
    ] {
        if let Ok(meta) = fs::metadata(voices_dir.join(&fname)) {
            if meta.is_file() && meta.len() > 0 { return Some((fname, mime.to_string(), meta.len())); }
        }
    }
    None
}

/// 扫描 `drama/voices/` 回填 `voice_casting.json` 中未登记的 `local_reference_audio`（返回是否有改动）。
pub fn hydrate_voice_cast_from_disk(proj_dir: &Path, voice_cast: &mut Value) -> bool {
    let voices_dir = proj_dir.join("drama").join("voices");
    if !voices_dir.is_dir() { return false; }
    let mut changed = false;
    if let Some(chars) = voice_cast.get_mut("characters").and_then(Value::as_array_mut) {
        for ch in chars.iter_mut() {
            let cid = ch.get("character_id").and_then(Value::as_str).unwrap_or("").trim().to_string();
            if cid.is_empty() { continue; }
            let valid = ch.pointer("/local_reference_audio/rel_path").and_then(Value::as_str)
                .map(|r| !r.trim().is_empty() && proj_dir.join(r).is_file()).unwrap_or(false);
            if valid { continue; }
            if let Some((fname, mime, size)) = find_voice_file_for_cid(&voices_dir, &cid) {
                ch["local_reference_audio"] = json!({"file_name": fname, "rel_path": format!("drama/voices/{fname}"), "mime_type": mime, "size_bytes": size});
                changed = true;
            }
        }
    }
    changed
}

/// 按 `dialogue_lines` 说话人顺序确定性补全视频块的 `@drama{<cid>#voice/clip-<cid>-ref:<name>}`。
pub fn bind_block_voice_tokens(block: &mut Value, voice_cast: &Value, spec: VideoModelSpec) {
    if block["reference_policy"].as_str() == Some("film_planned_v1") {
        return;
    }
    let mut locked: HashMap<String, (String, String)> = HashMap::new();
    if let Some(arr) = voice_cast.get("characters").and_then(Value::as_array) {
        for c in arr {
            let cid = c.get("character_id").and_then(Value::as_str).unwrap_or("").trim();
            let nm = c.get("name").and_then(Value::as_str).unwrap_or("").trim();
            if !cid.is_empty() && !nm.is_empty() && c.pointer("/local_reference_audio/rel_path").and_then(Value::as_str).is_some_and(|s| !s.trim().is_empty()) {
                locked.insert(nm.to_string(), (cid.to_string(), nm.to_string()));
            }
        }
    }
    if locked.is_empty() { return; }

    let (mut ordered, mut seen) = (Vec::new(), HashSet::new());
    if let Some(lines) = block.get("dialogue_lines").and_then(Value::as_array) {
        for l in lines {
            let spk = l.get("speaker").and_then(Value::as_str).unwrap_or("").trim();
            if spk.is_empty() { continue; }
            let hit = locked.get(spk);
            if let Some((cid, nm)) = hit {
                if seen.insert(cid.clone()) { ordered.push(format!("@drama{{{cid}#voice/clip-{cid}-ref:{nm}}}")); }
            }
        }
    }
    if ordered.is_empty() { return; }

    let mut refs: Vec<Value> = block.get("referenced_assets").and_then(Value::as_array).cloned().unwrap_or_default();
    let existing: HashSet<String> = refs.iter().filter_map(Value::as_str).map(String::from).collect();
    let mut audio_cnt = refs.iter().filter(|v| v.as_str().is_some_and(|s| s.contains("#voice/"))).count();
    let mut add_prompt: Vec<String> = Vec::new();
    let prompt_now = block.get("prompt").and_then(Value::as_str).unwrap_or("").to_string();

    for tok in ordered {
        if audio_cnt >= spec.max_audios || refs.len() >= spec.max_total_refs { break; }
        if !existing.contains(&tok) { refs.push(json!(tok)); audio_cnt += 1; }
        if !prompt_now.contains(&tok) { add_prompt.push(tok); }
    }
    block["referenced_assets"] = json!(refs);

    if !add_prompt.is_empty() && !prompt_now.trim().is_empty() {
        let updated = if spec.id == "minimax_h3" {
            let clean_now = Regex::new(r"(?i)\s*No voice references?\.?").unwrap().replace_all(&prompt_now, "").to_string();
            let clause = add_prompt.iter().map(|t| format!("{t}: reference - voice timbre only, spoken words follow Chinese script.")).collect::<Vec<_>>().join(" ");
            if let Some(idx) = clean_now.find("detailed_description:") {
                format!("{}\n{clause}\n{}", clean_now[..idx].trim_end(), &clean_now[idx..])
            } else {
                format!("{clean_now}\n{clause}")
            }
        } else {
            let clause = format!("声纹参考{}（仅提供音色，按本段台词发声）。", add_prompt.join("、"));
            let no_bgm_idx = prompt_now.find("无背景音乐").or_else(|| prompt_now.find("无配乐"));
            if let Some(idx) = no_bgm_idx {
                format!("{}{clause}{}", &prompt_now[..idx], &prompt_now[idx..])
            } else if let Some(idx) = prompt_now.find("【声音】") {
                let cut = idx + "【声音】".len();
                format!("{}{clause}{}", &prompt_now[..cut], &prompt_now[cut..])
            } else if matches!(spec.id, "seedance_2_0" | "seedance_2_5") {
                format!("{prompt_now}\n声音：{clause}")
            } else {
                format!("{prompt_now}\n声音与约束：{clause}")
            }
        };
        block["prompt"] = json!(updated);
    }
}

fn build_music_title_to_id(music_pack: Option<&Value>) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let Some(pack) = music_pack else { return map };
    let sel = pack.get("selected_direction_id").and_then(Value::as_str).unwrap_or("A");
    let Some(dirs) = pack.get("directions").and_then(Value::as_array) else { return map };
    let Some(dir) = dirs.iter().find(|d| d.get("direction_id").and_then(Value::as_str) == Some(sel)).or_else(|| dirs.first()) else { return map };
    for (arr_k, id_k) in [("pure_instrumental_beds", "track_id"), ("episode_scene_cues", "cue_id"), ("character_vocal_songs", "song_id")] {
        for it in dir.get(arr_k).and_then(Value::as_array).into_iter().flatten() {
            let (t, id) = (it.get("title").and_then(Value::as_str).unwrap_or("").trim(), it.get(id_k).and_then(Value::as_str).unwrap_or("").trim());
            if !t.is_empty() && !id.is_empty() { map.entry(t.to_string()).or_insert_with(|| id.to_string()); }
        }
    }
    map
}

fn base_visual_id(tok: &str) -> Option<String> {
    let id_part = tok.strip_prefix("@drama{")?.strip_suffix('}')?.split(':').next()?.trim();
    if id_part.contains("#voice/") { return None; }
    let base = id_part.split('#').next().unwrap_or(id_part).split("__").next().unwrap_or(id_part).trim();
    (!base.is_empty()).then(|| base.to_string())
}

/// 同步回填单集的 `present_asset_ids`、`episode_asset_roster`、`shotlist_rows`、`episode_creative` 与 `bgm_cue_sheet.cues[].track_id`。
pub fn sync_episode_derived_fields(ep: &mut Value, styled_assets: &Value, voice_cast: &Value, music_pack: Option<&Value>) {
    let ep_num = ep.get("episode_num").and_then(Value::as_u64).unwrap_or(1) as u32;
    let fp = ep.get("script_fingerprint").and_then(Value::as_str).unwrap_or("").to_string();
    let ts_ms = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
    let drama_re = Regex::new(r"@drama\{[^}]+\}").unwrap();
    let mut present: HashSet<String> = ep.get("present_asset_ids").and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(|s| s.split("__").next().unwrap_or(s).to_string()).collect()).unwrap_or_default();

    let (mut rows, mut beats, mut total_dur) = (Vec::new(), Vec::new(), 0u64);
    if let Some(blks) = ep.get_mut("video_15s_blocks").and_then(Value::as_array_mut) {
        for (i, blk) in blks.iter_mut().enumerate() {
            let idx = i + 1;
            let row_id = blk.get("row_id").and_then(Value::as_str).filter(|s| !s.is_empty()).map(String::from).unwrap_or_else(|| format!("shot-ep{ep_num:02}-{idx:02}"));
            let shot_no = idx.to_string();
            blk["row_id"] = json!(row_id); blk["block_no"] = json!(shot_no);
            for r in blk.get("referenced_assets").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
                if let Some(bid) = base_visual_id(r) { present.insert(bid); }
            }
            let prompt = blk.get("prompt").and_then(Value::as_str).unwrap_or("");
            for m in drama_re.find_iter(prompt) { if let Some(bid) = base_visual_id(m.as_str()) { present.insert(bid); } }
            let dur = blk.get("duration_sec").and_then(Value::as_u64).unwrap_or(15);
            total_dur += dur;
            let summary = blk.get("beat_summary").and_then(Value::as_str).unwrap_or("").trim().to_string();
            if !summary.is_empty() { beats.push(summary.clone()); }
            let dialogue = blk.get("dialogue_lines").and_then(Value::as_array).map(|ls| ls.iter().filter_map(|l| {
                let line = l.get("line").and_then(Value::as_str)?.trim();
                if line.is_empty() { return None; }
                let (spk, br) = (l.get("speaker").and_then(Value::as_str).unwrap_or("").trim(), l.get("vocal_bracket").and_then(Value::as_str).unwrap_or("").trim());
                Some(if br.is_empty() { format!("{spk}：“{line}”") } else { format!("（{br}）{spk}：“{line}”") })
            }).collect::<Vec<_>>().join("\n")).unwrap_or_default();
            rows.push(json!({
                "id": row_id, "shotNo": shot_no, "frame": Value::Null,
                "shotSize": blk.get("shot_size").and_then(Value::as_str).unwrap_or("中景"),
                "camera": blk.get("camera").and_then(Value::as_str).unwrap_or(""),
                "lensMm": blk.get("lens_mm").and_then(Value::as_str).unwrap_or(""),
                "lighting": blk.get("lighting").and_then(Value::as_str).unwrap_or(""),
                "keyframePrompt": blk.get("keyframe_prompt").and_then(Value::as_str).unwrap_or(""),
                "i2vMotionPrompt": blk.get("i2v_motion_prompt").and_then(Value::as_str).unwrap_or(""),
                "content": if summary.is_empty() { prompt.to_string() } else { summary },
                "dialogue": dialogue, "audio": prompt.split("【声音】").nth(1).map(str::trim).unwrap_or(""),
                "transition": blk.get("transition").and_then(Value::as_str).unwrap_or("切"),
                "duration": dur, "note": blk.get("time_range").and_then(Value::as_str).unwrap_or("")
            }));
        }
    }

    let voice_by_id: HashMap<String, &Value> = voice_cast.get("characters").and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|c| Some((c.get("character_id")?.as_str()?.to_string(), c))).collect()).unwrap_or_default();
    let (mut ordered_ids, mut r_chars, mut r_scenes, mut r_props) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());

    for c in styled_assets.get("character_sheets").and_then(Value::as_array).into_iter().flatten() {
        let aid = c.get("asset_id").and_then(Value::as_str).unwrap_or("");
        if !present.contains(aid) { continue; }
        ordered_ids.push(aid.to_string());
        let (nm, role) = (c.get("name").and_then(Value::as_str).unwrap_or(""), c.get("role").and_then(Value::as_str).unwrap_or(""));
        let vnote = voice_by_id.get(aid).and_then(|v| v.get("voice_design_prompt")).and_then(Value::as_str).unwrap_or("");
        r_chars.push(json!({"id": format!("ep{ep_num:02}-character-{:02}", r_chars.len() + 1), "kind": "character", "name": nm, "boundDramaAssetId": aid, "identity": role, "summary": role, "visualNotes": c.get("wardrobe_default").and_then(Value::as_str).unwrap_or(""), "notes": vnote, "createdAt": ts_ms, "updatedAt": ts_ms}));
    }
    for s in styled_assets.get("scene_sheets").and_then(Value::as_array).into_iter().flatten() {
        let aid = s.get("asset_id").and_then(Value::as_str).unwrap_or("");
        if !present.contains(aid) { continue; }
        ordered_ids.push(aid.to_string());
        let (nm, sp) = (s.get("name").and_then(Value::as_str).unwrap_or(""), s.get("spatial_notes").and_then(Value::as_str).unwrap_or(""));
        r_scenes.push(json!({"id": format!("ep{ep_num:02}-scene-{:02}", r_scenes.len() + 1), "kind": "scene", "name": nm, "boundDramaAssetId": aid, "summary": format!("{nm}（{}）", s.get("time_of_day").and_then(Value::as_str).unwrap_or("")), "visualNotes": sp, "notes": sp, "createdAt": ts_ms, "updatedAt": ts_ms}));
    }
    for p in styled_assets.get("prop_sheets").and_then(Value::as_array).into_iter().flatten() {
        let aid = p.get("asset_id").and_then(Value::as_str).unwrap_or("");
        if !present.contains(aid) { continue; }
        ordered_ids.push(aid.to_string());
        let (nm, desc) = (p.get("name").and_then(Value::as_str).unwrap_or(""), p.get("description").or_else(|| p.get("scale_cm_note")).and_then(Value::as_str).unwrap_or(""));
        r_props.push(json!({"id": format!("ep{ep_num:02}-prop-{:02}", r_props.len() + 1), "kind": "prop", "name": nm, "boundDramaAssetId": aid, "ownerName": p.get("owner_name").and_then(Value::as_str).unwrap_or(""), "summary": desc, "visualNotes": p.get("scale_cm_note").and_then(Value::as_str).unwrap_or(""), "notes": desc, "createdAt": ts_ms, "updatedAt": ts_ms}));
    }

    ep["present_asset_ids"] = json!(ordered_ids);
    ep["shotlist_rows"] = json!(rows);
    ep["episode_asset_roster"] = json!({"version": 1, "revision": 1, "sourceFingerprints": {"character": &fp, "scene": &fp, "prop": &fp}, "characters": r_chars, "scenes": r_scenes, "props": r_props});
    if ep.get("episode_creative").is_none() {
        ep["episode_creative"] = json!({"task": ep.get("title").and_then(Value::as_str).unwrap_or(""), "coreConflict": ep.get("episode_outline").and_then(Value::as_str).unwrap_or(""), "beats": beats, "targetDurationSec": total_dur});
    }
    let title_to_id = build_music_title_to_id(music_pack);
    if !title_to_id.is_empty() {
        for cue in ep.pointer_mut("/bgm_cue_sheet/cues").and_then(Value::as_array_mut).into_iter().flatten() {
            if cue.get("track_id").and_then(Value::as_str).is_some_and(|s| !s.trim().is_empty()) { continue; }
            if let Some(tid) = title_to_id.get(cue.get("track_title").and_then(Value::as_str).unwrap_or("").trim()) { cue["track_id"] = json!(tid); }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drama::video_prompt_adapter::resolve_video_model_spec;

    #[test]
    fn test_bind_voice_tokens_and_sync_episode_roster_and_bgm_track_id() {
        let voice_cast = json!({"characters": [
            {"character_id": "char-001", "name": "陆拾", "voice_design_prompt": "薄哑青年", "local_reference_audio": {"rel_path": "drama/voices/char-001_breeze_ref.wav"}},
            {"character_id": "char-003", "name": "座钟", "voice_design_prompt": "苍老沙哑", "local_reference_audio": {"rel_path": "drama/voices/char-003_breeze_ref.wav"}}
        ]});
        let styled = json!({
            "character_sheets": [{"asset_id": "char-001", "name": "陆拾"}, {"asset_id": "char-003", "name": "座钟"}],
            "scene_sheets": [{"asset_id": "scene-001", "name": "凶宅客厅", "time_of_day": "深夜", "state_variants": [{"variant_name": "入夜胶带布防态"}]}],
            "prop_sheets": []
        });
        assert!(collect_visual_asset_tokens(&styled).iter().any(|t| t == "@drama{scene-001__state-01:凶宅客厅·入夜胶带布防态}"));
        let music = json!({"selected_direction_id": "A", "directions": [{"direction_id": "A", "pure_instrumental_beds": [{"track_id": "bgm-dira-bed-01", "title": "四十七块八的夜"}]}]});
        let mut blk = json!({
            "duration_sec": 15, "beat_summary": "陆拾碰座钟",
            "dialogue_lines": [{"speaker": "陆拾", "line": "没事"}, {"speaker": "座钟", "line": "送死的"}],
            "referenced_assets": ["@drama{char-001:陆拾}", "@drama{scene-001__state-01:凶宅客厅·入夜胶带布防态}"],
            "prompt": "@drama{char-001:陆拾}在@drama{scene-001__state-01:凶宅客厅·入夜胶带布防态}。\n【声音】陆拾开口。无配乐、无旁白、无字幕、无水印。"
        });
        bind_block_voice_tokens(&mut blk, &voice_cast, resolve_video_model_spec("happywan"));
        let refs = blk["referenced_assets"].as_array().unwrap();
        assert!(refs.iter().any(|v| v == "@drama{char-001#voice/clip-char-001-ref:陆拾}"));
        assert!(refs.iter().any(|v| v == "@drama{char-003#voice/clip-char-003-ref:座钟}"));
        assert!(blk["prompt"].as_str().unwrap().contains("@drama{char-001#voice/clip-char-001-ref:陆拾}"));

        let mut ep = json!({"episode_num": 1, "title": "四十七块八", "script_fingerprint": "v1-1-a", "bgm_cue_sheet": {"cues": [{"track_title": "四十七块八的夜"}, {"track_title": "静音留白"}]}, "video_15s_blocks": [blk]});
        sync_episode_derived_fields(&mut ep, &styled, &voice_cast, Some(&music));
        assert_eq!(ep["episode_asset_roster"]["scenes"][0]["boundDramaAssetId"], "scene-001");
        assert_eq!(ep["shotlist_rows"][0]["id"], "shot-ep01-01");
        assert_eq!(ep["bgm_cue_sheet"]["cues"][0]["track_id"], "bgm-dira-bed-01");
        assert!(ep["bgm_cue_sheet"]["cues"][1].get("track_id").is_none());
    }
}
