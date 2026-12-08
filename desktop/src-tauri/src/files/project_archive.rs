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
    append_tar_bytes, build_whitelisted_assets_and_media, write_aicassets_archive, BuiltDramaAssets,
};
use crate::files::archive_audiobook::{load_project_audiobook_chapters, AudiobookExportChapter};
use crate::files::archive_nodes::AiCanvasExportOptions;
use crate::files::archive_v4::{build_v4_project_package, BuiltV4Package, V4ExportContext};
use crate::novel::storage::{
    atomic_write_json, atomic_write_text, read_json_opt, rebuild_manuscripts,
};
use crate::response::{AppError, AppResult};
use crate::security::path_policy::{authorize_reveal_path, resolve_project_dir, validate_project_slug};

#[path = "archive_v4_publication.rs"]
mod publication;
#[path = "novelwriter_sync_delivery.rs"]
pub mod sync_delivery;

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
    export_ai_canvas_bundle_for_desktop(workspace_root, slug, options, None)
}

/// 桌面导出可续接之前已递交但尚待写入版本记录的本机同步。
pub fn export_ai_canvas_bundle_for_desktop(
    workspace_root: &Path,
    slug: &str,
    options: Option<AiCanvasExportOptions>,
    sync_data_dir: Option<&Path>,
) -> AppResult<ExportBundleReceipt> {
    let opts = options.unwrap_or_default();
    let clean_slug = validate_project_slug(slug)?;
    let proj_dir = resolve_project_dir(workspace_root, &clean_slug, true)?;
    let publication = publication::Publication::open(&proj_dir, &clean_slug, sync_data_dir)?;
    let material = load_ai_canvas_material(&proj_dir, &clean_slug, &opts)?;

    let export_dir = publication.export_path.parent().ok_or_else(|| AppError::archive("AI Canvas 导出目录无效"))?;
    fs::create_dir_all(export_dir.join("manuscripts")).map_err(|e| AppError::io(e.to_string()))?;
    fs::create_dir_all(export_dir.join("episodes")).map_err(|e| AppError::io(e.to_string()))?;
    atomic_write_text(&export_dir.join("manuscripts").join("原文.txt"), &material.original_work)?;
    atomic_write_json(&export_dir.join("assets_manifest.json"), &material.assets.drama_library)?;
    atomic_write_json(&export_dir.join("voice_casting.json"), &material.voice_cast)?;
    if let Some(ref music) = material.music_pack {
        atomic_write_json(&export_dir.join("bgm_suno_minimax_pack.json"), music)?;
    }

    let v4_pkg = project_v4_bundle(&clean_slug, &material, &opts, &publication)?;
    let aicassets_path = export_dir.join(format!("{clean_slug}.aicassets"));
    write_aicassets_archive(&aicassets_path, &material.series_title, &material.assets)?;

    let aicanvas_path = &publication.export_path;
    publication.publish(&v4_pkg.exchange, |file| write_v4_bundle(file, &v4_pkg))?;

    let aicanvas_bytes = fs::metadata(aicanvas_path).map(|m| m.len()).unwrap_or(0);
    let aicassets_bytes = fs::metadata(&aicassets_path).map(|m| m.len()).unwrap_or(0);
    let raw_archive = fs::read(aicanvas_path).unwrap_or_default();

    Ok(ExportBundleReceipt {
        slug: clean_slug,
        export_dir: export_dir.to_string_lossy().into_owned(),
        aicanvas_path: aicanvas_path.to_string_lossy().into_owned(),
        aicassets_path: aicassets_path.to_string_lossy().into_owned(),
        aicanvas_bytes,
        aicassets_bytes,
        archive_sha256: format!("{:x}", Sha256::digest(&raw_archive)),
        asset_count: material.assets.flat_transfer_assets.len(),
        episode_count: v4_pkg.episode_count,
        packed_voice_clips: material.assets.media_blobs.iter().filter(|m| m.media_id.starts_with("media-voice-")).count(),
    })
}

struct ProjectMaterial {
    series_title: String,
    original_work: String,
    styled: Value,
    voice_cast: Value,
    drama_pack: Value,
    music_pack: Option<Value>,
    generated_music_files: Vec<(String, String, Vec<u8>)>,
    audiobook_chapters: Vec<AudiobookExportChapter>,
    assets: BuiltDramaAssets,
}

fn load_generated_music_files(proj_dir: &Path) -> Vec<(String, String, Vec<u8>)> {
    let dir = proj_dir.join("drama").join("music");
    let Ok(entries) = fs::read_dir(&dir) else { return Vec::new() };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_file() { continue; }
        let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
        if !matches!(ext.as_str(), "mp3" | "wav" | "flac" | "ogg") { continue; }
        if let Ok(bytes) = fs::read(&p) {
            if !bytes.is_empty() && bytes.len() <= 24 * 1024 * 1024 {
                let fname = entry.file_name().to_string_lossy().to_string();
                out.push((fname.clone(), format!("music/{fname}"), bytes));
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

fn load_ai_canvas_material(proj_dir: &Path, slug: &str, opts: &AiCanvasExportOptions) -> AppResult<ProjectMaterial> {
    rebuild_manuscripts(proj_dir)?;

    let bible = read_json_opt(&proj_dir.join("story_bible.json")).unwrap_or_else(|| json!({}));
    let greenlight_card = read_json_opt(&proj_dir.join("greenlight_card.json"));
    let series_title = bible
        .get("series_title")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(slug)
        .to_string();

    let drama_dir = proj_dir.join("drama");
    let styled = normalize_styled_assets(read_json_opt(&drama_dir.join("styled_assets.json")), &bible, greenlight_card.as_ref());
    let voice_cast = normalize_voice_cast(read_json_opt(&drama_dir.join("voice_casting.json")), &bible, Some(&styled));
    let drama_pack = normalize_drama_pack(read_json_opt(&drama_dir.join("drama_pack.json"))).unwrap_or_else(|| json!({"episodes": []}));
    let music_pack = normalize_music_pack(read_json_opt(&drama_dir.join("music_pack.json")));

    let raw_novel = fs::read_to_string(proj_dir.join("manuscripts").join("原文.txt"))
        .unwrap_or_else(|_| format!("《{series_title}》\n"));
    let original_work = format!("{}\n", raw_novel.trim());
    let assets = build_whitelisted_assets_and_media(proj_dir, &series_title, &styled, &voice_cast, opts.include_local_voice_clips);
    let generated_music_files = load_generated_music_files(proj_dir);
    let audiobook_chapters = if opts.include_illustrated_audiobook {
        load_project_audiobook_chapters(proj_dir)
    } else {
        Vec::new()
    };
    Ok(ProjectMaterial { series_title, original_work, styled, voice_cast, drama_pack, music_pack, generated_music_files, audiobook_chapters, assets })
}

fn project_v4_bundle(
    slug: &str,
    material: &ProjectMaterial,
    opts: &AiCanvasExportOptions,
    publication: &publication::Publication,
) -> AppResult<BuiltV4Package> {
    let ts = now_ms();
    build_v4_project_package(
        slug,
        &material.series_title,
        &material.original_work,
        &material.styled,
        &material.drama_pack,
        material.music_pack.as_ref(),
        &material.generated_music_files,
        &material.audiobook_chapters,
        &material.assets,
        opts,
        ts,
        &V4ExportContext {
            project_id: &publication.project_id,
            lineage_id: &publication.lineage_id,
            content_time: publication.content_time.unwrap_or(ts),
            previous_exchange: publication.previous.as_ref(),
        },
    )
}

fn write_v4_bundle(file: File, package: &BuiltV4Package) -> AppResult<()> {
    let mut archive = Builder::new(GzEncoder::new(file, Compression::default()));
    for entry in &package.json_entries {
        append_tar_bytes(&mut archive, &entry.path, &entry.bytes)?;
    }
    for (path, bytes) in &package.asset_files {
        append_tar_bytes(&mut archive, path, bytes)?;
    }
    archive.into_inner().and_then(GzEncoder::finish).and_then(|file| file.sync_all())
        .map_err(|e| AppError::archive(e.to_string()))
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

/// 直接拉起本机已安装的 AI Canvas 桌面应用（优先使用用户在设置中指定的自定义路径，否则自动检测常见安装路径）。
pub fn launch_ai_canvas_app(workspace_root: &Path) -> AppResult<String> {
    if let Some(custom) = crate::security::path_policy::resolve_ai_canvas_app_path(workspace_root) {
        if !custom.exists() {
            return Err(AppError::not_found(format!(
                "找不到自定义的 AI Canvas 路径：{}（请在「设置 → 全局代理与主网关」中修改或清空恢复自动检测）",
                custom.display()
            )));
        }
        #[cfg(target_os = "macos")]
        {
            let ok = Command::new("open").arg(&custom).status().map(|s| s.success()).unwrap_or(false);
            if ok {
                return Ok(custom.to_string_lossy().into_owned());
            }
            return Err(AppError::io(format!("拉起自定义 AI Canvas 失败：{}", custom.display())));
        }
        #[cfg(not(target_os = "macos"))]
        {
            Command::new(&custom).spawn().map_err(|e| AppError::io(format!("拉起自定义 AI Canvas 失败: {e}")))?;
            return Ok(custom.to_string_lossy().into_owned());
        }
    }
    #[cfg(target_os = "macos")]
    {
        let mut candidates = vec![std::path::PathBuf::from("/Applications/AI Canvas.app")];
        if let Ok(home) = std::env::var("HOME") {
            candidates.push(std::path::PathBuf::from(home).join("Applications/AI Canvas.app"));
        }
        for app_path in &candidates {
            if app_path.exists() {
                let ok = Command::new("open").arg("-a").arg(app_path).status().map(|s| s.success()).unwrap_or(false);
                if ok {
                    return Ok(app_path.to_string_lossy().into_owned());
                }
            }
        }
        let by_id = Command::new("open").args(["-b", "com.aicanvas.app"]).status().map(|s| s.success()).unwrap_or(false);
        if by_id {
            return Ok("com.aicanvas.app".to_string());
        }
        return Err(AppError::not_found("未在本机检测到已安装的 AI Canvas，请安装至 /Applications 或在设置中指定自定义路径"));
    }
    #[cfg(target_os = "windows")]
    {
        let mut candidates = Vec::new();
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            candidates.push(std::path::PathBuf::from(local).join("AI Canvas\\AI Canvas.exe"));
        }
        if let Ok(pf) = std::env::var("ProgramFiles") {
            candidates.push(std::path::PathBuf::from(pf).join("AI Canvas\\AI Canvas.exe"));
        }
        for exe in &candidates {
            if exe.is_file() {
                Command::new(exe).spawn().map_err(|e| AppError::io(format!("拉起 AI Canvas 失败: {e}")))?;
                return Ok(exe.to_string_lossy().into_owned());
            }
        }
        return Err(AppError::not_found("未在本机检测到已安装的 AI Canvas.exe，请先安装 AI Canvas"));
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        for bin in ["ai-canvas", "ai-canvas-tauri"] {
            if Command::new(bin).spawn().is_ok() {
                return Ok(bin.to_string());
            }
        }
        return Err(AppError::not_found("未在本机 PATH 中检测到 ai-canvas 可执行程序"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::security::config::discover_workspace_root;
    use flate2::read::GzDecoder;
    use std::fs::File;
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
