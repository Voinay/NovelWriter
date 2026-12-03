//! 原生 AI-Canvas 新结构归档打包器 —— 纯 Rust 生成 `<slug>.aicanvas` (`formatVersion: 4`) 与 `<slug>.aicassets`。
//!
//! 1:1 对齐 `AI-Canvas-tauri` 新模型 `Project / Episode / Canvas` (`formatVersion: 4`) 规范：
//! 输出 `manifest.json`、`project.json`、`episodes.json`、`canvases.json`、`contents.json`、`exchange.json`。

use flate2::write::GzEncoder;
use flate2::Compression;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::path::Path;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};
use tar::Builder;

use crate::drama::normalizer::{
    normalize_drama_pack, normalize_music_pack, normalize_styled_assets, normalize_voice_cast,
};
use crate::files::archive_assets::{
    append_tar_bytes, build_whitelisted_assets_and_media, write_aicassets_archive,
};
use crate::files::archive_nodes::AiCanvasExportOptions;
use crate::files::archive_v4::build_v4_project_package;
use crate::novel::storage::{
    atomic_write_json, atomic_write_text, read_json_opt, rebuild_manuscripts,
};
use crate::response::{AppError, AppResult};
use crate::security::path_policy::{authorize_reveal_path, resolve_project_dir, validate_project_slug};

/// AI-Canvas 专区导出回执。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportBundleReceipt {
    pub slug: String,
    pub export_dir: String,
    pub aicanvas_path: String,
    pub aicassets_path: String,
    pub aicanvas_bytes: u64,
    pub aicassets_bytes: u64,
    pub archive_sha256: String,
    pub asset_count: usize,
    pub episode_count: usize,
    pub packed_voice_clips: usize,
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// 打包导出 100% 适配 AI-Canvas 新结构（`formatVersion: 4`）的 `<slug>.aicanvas` 与 `<slug>.aicassets`。
pub fn export_ai_canvas_bundle(
    workspace_root: &Path,
    slug: &str,
    options: Option<AiCanvasExportOptions>,
) -> AppResult<ExportBundleReceipt> {
    let opts = options.unwrap_or_default();
    let clean_slug = validate_project_slug(slug)?;
    let proj_dir = resolve_project_dir(workspace_root, &clean_slug, true)?;
    rebuild_manuscripts(&proj_dir)?;

    let bible = read_json_opt(&proj_dir.join("story_bible.json")).unwrap_or_else(|| json!({}));
    let greenlight_card = read_json_opt(&proj_dir.join("greenlight_card.json"));
    let series_title = bible
        .get("series_title")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&clean_slug)
        .to_string();

    let drama_dir = proj_dir.join("drama");
    let styled = normalize_styled_assets(read_json_opt(&drama_dir.join("styled_assets.json")), &bible, greenlight_card.as_ref());
    let voice_cast = normalize_voice_cast(read_json_opt(&drama_dir.join("voice_casting.json")), &bible, Some(&styled));
    let drama_pack = normalize_drama_pack(read_json_opt(&drama_dir.join("drama_pack.json"))).unwrap_or_else(|| json!({"episodes": []}));
    let music_pack = normalize_music_pack(read_json_opt(&drama_dir.join("music_pack.json")));

    let export_dir = proj_dir.join("exports").join("ai_canvas");
    fs::create_dir_all(export_dir.join("manuscripts")).map_err(|e| AppError::io(e.to_string()))?;
    fs::create_dir_all(export_dir.join("episodes")).map_err(|e| AppError::io(e.to_string()))?;

    let raw_novel = fs::read_to_string(proj_dir.join("manuscripts").join("原文.txt"))
        .unwrap_or_else(|_| format!("《{series_title}》\n"));
    let original_work = format!("{}\n", raw_novel.trim());
    atomic_write_text(&export_dir.join("manuscripts").join("原文.txt"), &original_work)?;

    let built = build_whitelisted_assets_and_media(&proj_dir, &series_title, &styled, &voice_cast, opts.include_local_voice_clips);
    atomic_write_json(&export_dir.join("assets_manifest.json"), &built.drama_library)?;
    atomic_write_json(&export_dir.join("voice_casting.json"), &voice_cast)?;
    if let Some(ref mp) = music_pack {
        atomic_write_json(&export_dir.join("bgm_suno_minimax_pack.json"), mp)?;
    }

    let aicassets_path = export_dir.join(format!("{clean_slug}.aicassets"));
    write_aicassets_archive(&aicassets_path, &series_title, &built)?;

    let ts = now_ms();
    let v4_pkg = build_v4_project_package(
        &clean_slug,
        &series_title,
        &original_work,
        &styled,
        &drama_pack,
        music_pack.as_ref(),
        &built,
        &opts,
        ts,
    );

    let aicanvas_path = export_dir.join(format!("{clean_slug}.aicanvas"));
    let aicanvas_tmp = export_dir.join(format!(".{clean_slug}.aicanvas.tmp"));
    {
        let f = File::create(&aicanvas_tmp).map_err(|e| AppError::archive(e.to_string()))?;
        let mut tar_b = Builder::new(GzEncoder::new(f, Compression::default()));
        for je in &v4_pkg.json_entries {
            append_tar_bytes(&mut tar_b, &je.path, &je.bytes)?;
        }
        for (arc_p, bytes) in &v4_pkg.asset_files {
            append_tar_bytes(&mut tar_b, arc_p, bytes)?;
        }
        tar_b.into_inner().map_err(|e| AppError::archive(e.to_string()))?.finish().map_err(|e| AppError::archive(e.to_string()))?;
    }
    fs::rename(&aicanvas_tmp, &aicanvas_path).map_err(|e| AppError::io(e.to_string()))?;

    let aicanvas_bytes = fs::metadata(&aicanvas_path).map(|m| m.len()).unwrap_or(0);
    let aicassets_bytes = fs::metadata(&aicassets_path).map(|m| m.len()).unwrap_or(0);
    let raw_archive = fs::read(&aicanvas_path).unwrap_or_default();

    Ok(ExportBundleReceipt {
        slug: clean_slug,
        export_dir: export_dir.to_string_lossy().into_owned(),
        aicanvas_path: aicanvas_path.to_string_lossy().into_owned(),
        aicassets_path: aicassets_path.to_string_lossy().into_owned(),
        aicanvas_bytes,
        aicassets_bytes,
        archive_sha256: format!("{:x}", Sha256::digest(&raw_archive)),
        asset_count: built.flat_transfer_assets.len(),
        episode_count: v4_pkg.episode_count,
        packed_voice_clips: built.media_blobs.len(),
    })
}

/// 在 Finder / 资源管理器中定位或用默认关联应用打开导出路径。
pub fn reveal_or_open_export(workspace_root: &Path, target_path: &str, open_directly: bool) -> AppResult<String> {
    let safe_path = authorize_reveal_path(workspace_root, target_path)?;
    #[cfg(target_os = "macos")]
    {
        let mut cmd = Command::new("open");
        if !open_directly && safe_path.is_file() {
            cmd.arg("-R");
        }
        cmd.arg(&safe_path).spawn().map_err(|e| AppError::io(format!("唤起 Finder 失败: {e}")))?;
    }
    #[cfg(target_os = "windows")]
    {
        Command::new("explorer").arg(format!("/select,{}", safe_path.display())).spawn().map_err(|e| AppError::io(e.to_string()))?;
    }
    Ok(safe_path.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::security::config::discover_workspace_root;
    use flate2::read::GzDecoder;
    use std::io::Read;
    use tar::Archive;

    #[test]
    fn test_aicanvas_v4_new_structure_archive_contract() {
        let root = discover_workspace_root();
        for slug in ["haunted_sleeper", "wanqi_guiyi"] {
            if !root.join("projects").join(slug).is_dir() {
                continue;
            }
            let receipt = export_ai_canvas_bundle(&root, slug, None).expect("export v4 bundle");
            let f = File::open(&receipt.aicanvas_path).expect("open aicanvas");
            let mut archive = Archive::new(GzDecoder::new(f));
            let mut files = std::collections::HashMap::new();
            for entry in archive.entries().expect("entries") {
                let mut e = entry.expect("entry");
                let path = e.path().unwrap().to_string_lossy().into_owned();
                let mut buf = Vec::new();
                e.read_to_end(&mut buf).unwrap();
                files.insert(path, buf);
            }
            for req in ["manifest.json", "project.json", "episodes.json", "canvases.json", "contents.json", "exchange.json"] {
                assert!(files.contains_key(req), "missing {req}");
            }
            let manifest: Value = serde_json::from_slice(&files["manifest.json"]).unwrap();
            let proj: Value = serde_json::from_slice(&files["project.json"]).unwrap();
            let contents: Value = serde_json::from_slice(&files["contents.json"]).unwrap();
            let exchange: Value = serde_json::from_slice(&files["exchange.json"]).unwrap();

            assert_eq!(manifest["formatVersion"], 4);
            assert_eq!(manifest["projectKind"], "series");
            assert_eq!(manifest["projectId"], proj["id"]);
            assert_eq!(exchange["version"], 2);
            assert!(contents["project"]["data"]["storyGraph"].get("revision").is_none());
        }
    }
}
