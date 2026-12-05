//! Exporter round trip for real PCM voice references and portable character notes.

use flate2::read::GzDecoder;
use novelwriter_studio_lib::files::archive_nodes::AiCanvasExportOptions;
use novelwriter_studio_lib::files::project_archive::export_ai_canvas_bundle;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use tar::Archive;

struct Workspace(PathBuf);

impl Workspace {
    fn new() -> Self {
        let time = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let path = fs::canonicalize(std::env::temp_dir()).unwrap()
            .join(format!("novelwriter-voice-export-{}-{time}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let Ok(path) = fs::canonicalize(&self.0) else { return };
        if path == self.0 && path.parent() == fs::canonicalize(std::env::temp_dir()).ok().as_deref() {
            let _ = fs::remove_dir_all(path);
        }
    }
}

fn write_json(path: &Path, value: &Value) {
    fs::write(path, serde_json::to_vec(value).unwrap()).unwrap();
}

fn wav(nonce: &str) -> Vec<u8> {
    let samples: Vec<i16> = nonce.bytes().cycle().take(800).map(|byte| i16::from(byte) * 10).collect();
    let size = samples.len() as u32 * 2;
    let mut wav = b"RIFF".to_vec();
    wav.extend_from_slice(&(36 + size).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&8000u32.to_le_bytes());
    wav.extend_from_slice(&16000u32.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&size.to_le_bytes());
    for sample in samples { wav.extend_from_slice(&sample.to_le_bytes()); }
    wav
}

fn archive_members(path: &Path) -> HashMap<String, Vec<u8>> {
    Archive::new(GzDecoder::new(File::open(path).unwrap())).entries().unwrap().map(|entry| {
        let mut entry = entry.unwrap();
        let path = entry.path().unwrap().to_string_lossy().replace('\\', "/");
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        (path, bytes)
    }).collect()
}

fn package_member(members: &HashMap<String, Vec<u8>>, name: &str) -> Value {
    serde_json::from_slice(members.get(name).expect("archive member")).unwrap()
}

fn character<'a>(characters: &'a [Value], id: &str) -> &'a Value {
    characters.iter().find(|character| character["id"] == id).expect("exported character")
}

#[test]
fn aicanvas_voice_export_preserves_prompt_and_bound_audio() {
    let workspace = Workspace::new();
    let project = workspace.0.join("projects/voice-test");
    fs::create_dir_all(project.join("chapters")).unwrap();
    fs::create_dir_all(project.join("drama/voices")).unwrap();
    fs::write(project.join("chapters/ch_001.md"), "第一章原文。\n").unwrap();
    let nonce = std::env::var("NOVELWRITER_VOICE_INTEROP_NONCE").unwrap_or_else(|_| "NATIVE-VOICE".to_owned());
    let explicit = format!("{nonce}\n第一句低声干净。\n{}", "短句收尾。".repeat(80));
    let legacy = format!("{nonce} 兼容旧版音色特征");
    let nested = format!("{nonce} 兼容 MiniMax 音色提示");
    let alpha_name = "角色名用于验证展示长度限制".repeat(12);
    let reference = wav(&nonce);
    fs::write(project.join("drama/voices/alpha.wav"), &reference).unwrap();
    fs::write(project.join("drama/voices/beta.wav"), &reference).unwrap();
    fs::write(project.join("drama/voices/unrelated.txt"), "not audio").unwrap();
    write_json(&project.join("story_bible.json"), &json!({ "series_title": "绑定音频验收" }));
    write_json(&project.join("drama/styled_assets.json"), &json!({"character_sheets": [
        {"asset_id": "char-alpha", "name": alpha_name},
        {"asset_id": "char-beta", "name": "乙"},
        {"asset_id": "char-gamma", "name": "丙"},
        {"asset_id": "char-delta", "name": "丁"}
    ]}));
    write_json(&project.join("drama/voice_casting.json"), &json!({"characters": [
        {"character_id": "char-alpha", "name": format!(" {alpha_name} "), "voice_design_prompt": explicit,
            "minimax_speech_2_8": {"voice_design_prompt": "不应覆盖手写提示"},
            "local_reference_audio": {"rel_path": "drama/voices/alpha.wav", "duration_sec": 0.1}},
        {"character_id": "char-beta", "name": "乙", "voice_design_prompt": "  ", "voice_notes": legacy,
            "local_reference_audio": {"rel_path": "drama/voices/beta.wav"}},
        {"character_id": "char-gamma", "name": "丙", "minimax_speech_2_8": {"voice_design_prompt": nested},
            "local_reference_audio": {"rel_path": "drama/voices/missing.wav"}},
        {"character_id": "char-delta", "name": "丁", "local_reference_audio": {"rel_path": "drama/voices/unrelated.txt"}}
    ]}));

    let receipt = export_ai_canvas_bundle(&workspace.0, "voice-test", None).unwrap();
    let members = archive_members(Path::new(&receipt.aicanvas_path));
    let contents = package_member(&members, "contents.json");
    let drama = contents.pointer("/project/data/dramaAssets/characters").and_then(Value::as_array).unwrap();
    assert_eq!(character(drama, "char-alpha")["voiceNotes"], explicit);
    assert_eq!(character(drama, "char-beta")["voiceNotes"], legacy);
    assert_eq!(character(drama, "char-gamma")["voiceNotes"], nested);
    assert_eq!(receipt.packed_voice_clips, 2);

    let exchange = package_member(&members, "exchange.json");
    let revision = exchange["revisions"].as_array().unwrap().iter()
        .find(|revision| revision["revisionId"] == exchange["head"]["revisionId"]).unwrap();
    let entities = revision["snapshot"]["entities"].as_array().unwrap();
    let media = exchange["files"].as_array().unwrap();
    let mut ids = Vec::new();
    for id in ["char-alpha", "char-beta"] {
        let actor = character(drama, id);
        let clip = &actor["voiceClips"][0];
        assert_eq!(clip["id"], format!("clip-{id}-ref"));
        assert_eq!(actor["primaryVoiceClipId"], clip["id"]);
        let relative_path = format!("media/media-voice-{id}.wav");
        assert_eq!(clip["relativePath"], relative_path);
        assert!(clip.get("audioUrl").is_none());
        let file = entities.iter().find(|entry| entry["kind"] == "file" && entry["data"]["relativePath"] == relative_path).unwrap();
        let canonical_clip = entities.iter().find(|entry| entry["kind"] == "voiceClip" && entry["id"] == clip["id"]).unwrap();
        assert_eq!(canonical_clip["data"]["relativePath"], format!("exchange-file:{}", file["id"].as_str().unwrap()));
        let attachments: Vec<_> = media.iter().filter(|entry| entry["mediaId"] == file["data"]["mediaId"]).collect();
        assert_eq!(attachments.len(), 1);
        let payload = attachments[0]["archivePath"].as_str().unwrap();
        assert_eq!(members[payload], reference);
        ids.push(file["data"]["mediaId"].clone());
    }
    assert_eq!(ids[0], ids[1]);
    assert_eq!(character(drama, "char-alpha")["voiceClips"][0]["durationSec"], 0.1);
    assert!(character(drama, "char-beta")["voiceClips"][0].get("durationSec").is_none());
    for id in ["char-gamma", "char-delta"] {
        assert_eq!(character(drama, id)["voiceClips"], json!([]));
        assert!(character(drama, id).get("primaryVoiceClipId").is_none());
    }
    let transfer = archive_members(Path::new(&receipt.aicassets_path));
    let manifest = package_member(&transfer, "manifest.json");
    let cards = manifest["assets"].as_array().unwrap();
    assert_eq!(character(cards, "char-alpha")["voiceNotes"], explicit);
    let media = manifest["media"].as_array().unwrap();
    assert_eq!(media.len(), 2);
    for id in ["char-alpha", "char-beta"] {
        let clip = &character(cards, id)["voiceClips"][0];
        let media_id = clip["audioUrl"].as_str().unwrap().strip_prefix("aicasset-media:").unwrap();
        let entry = media.iter().find(|entry| entry["id"] == media_id).unwrap();
        assert_eq!(transfer[&format!("assets/{}", entry["path"].as_str().unwrap())], reference);
    }
    let fixture_dir = std::env::var_os("NOVELWRITER_VOICE_INTEROP_OUT").map(PathBuf::from);
    if let Some(directory) = &fixture_dir {
        fs::copy(&receipt.aicanvas_path, directory.join("rust-voice.aicanvas")).unwrap();
    }

    let options = AiCanvasExportOptions { include_local_voice_clips: false, ..AiCanvasExportOptions::default() };
    let receipt = export_ai_canvas_bundle(&workspace.0, "voice-test", Some(options)).unwrap();
    assert_eq!(receipt.packed_voice_clips, 0);
    let members = archive_members(Path::new(&receipt.aicanvas_path));
    let contents = package_member(&members, "contents.json");
    let drama = contents.pointer("/project/data/dramaAssets/characters").and_then(Value::as_array).unwrap();
    assert_eq!(character(drama, "char-alpha")["voiceNotes"], explicit);
    assert!(drama.iter().all(|actor| actor["voiceClips"] == json!([]) && actor.get("primaryVoiceClipId").is_none()));
    assert!(!members.keys().any(|name| name.starts_with("assets/media/")));
    if let Some(directory) = fixture_dir {
        fs::copy(&receipt.aicanvas_path, directory.join("rust-voice-disabled.aicanvas")).unwrap();
    }
    println!("VOICE_INTEROP_NONCE={nonce} CLIPS=2 DEDUP=1 OPT_OUT=0");
}
