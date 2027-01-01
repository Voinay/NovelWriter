//! 原生 AI-Canvas 新结构归档打包器 —— 纯 Rust 生成 `<slug>.aicanvas` (`formatVersion: 4`) 与 `<slug>.aicassets`。
//!
//! 1:1 对齐 `AI-Canvas-tauri` 新模型 `Project / Episode / Canvas` (`formatVersion: 4`) 规范：
//! 输出 `manifest.json`、`project.json`、`episodes.json`、`canvases.json`、`contents.json`、`exchange.json`。

use flate2::write::GzEncoder;
use flate2::Compression;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs::{self, File};
use std::path::Path;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};
use tar::Builder;

use crate::drama::normalizer::{
    normalize_drama_pack, normalize_music_pack, normalize_styled_assets, normalize_voice_cast,
};
use super::archive_media::MediaSource;
use crate::files::archive_assets::{
    append_tar_bytes, build_whitelisted_assets_and_media, BuiltDramaAssets,
};
use crate::files::archive_audiobook::{load_project_audiobook_chapters, AudiobookExportChapter};
use crate::files::archive_nodes::AiCanvasExportOptions;
use crate::files::archive_v4::{build_v4_project_package, BuiltV4Package, V4ExportContext};
use crate::novel::storage::{
    atomic_write_json, atomic_write_text, manuscript_for_export, read_json_opt,
};
use crate::response::{AppError, AppResult};
use crate::security::path_policy::{authorize_reveal_path, resolve_project_dir, validate_project_slug};

#[path = "archive_receipt.rs"]
mod receipt;
#[path = "archive_v4_publication.rs"]
mod publication;
#[path = "novelwriter_sync_delivery.rs"]
pub mod sync_delivery;

/// AI-Canvas 专区导出回执。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportBundleReceipt {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub post: Option<super::post::Summary>,
    pub slug: String,
    pub export_dir: String,
    /// 仅创建原生工程时返回，指向入口文件而非隐藏数据库。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native_project_path: Option<String>,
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
    let v4_pkg = project_v4_bundle(&clean_slug, &material, &opts, &publication)?;
    let native = opts.native_project.then(|| {
        super::native_project::prepare(export_dir, &v4_pkg, now_ms())
    }).transpose()?;
    let aicassets_path = export_dir.join(format!("{clean_slug}.aicassets"));
    let (assets_tmp, assets_file) = publication::PendingFile::open(&aicassets_path)?;
    crate::files::archive_assets::write_assets_to(assets_file, &material.series_title, &material.assets)?;

    let aicanvas_path = &publication.export_path;
    let mut written = None;
    publication.publish(&v4_pkg.exchange, |file| {
        let archive = write_v4_bundle(file, &v4_pkg)?;
        // 两份归档都完成暂存后才退出可取消阶段。提交中断由现有修订记录核对。
        crate::file_job::commit().map_err(AppError::io)?;
        fs::create_dir_all(export_dir.join("manuscripts")).map_err(|e| AppError::io(e.to_string()))?;
        fs::create_dir_all(export_dir.join("episodes")).map_err(|e| AppError::io(e.to_string()))?;
        atomic_write_text(&export_dir.join("manuscripts").join("原文.txt"), &material.original_work)?;
        atomic_write_json(&export_dir.join("assets_manifest.json"), &material.assets.drama_library)?;
        atomic_write_json(&export_dir.join("voice_casting.json"), &material.voice_cast)?;
        if let Some(ref music) = material.music_pack {
            atomic_write_json(&export_dir.join("bgm_suno_minimax_pack.json"), music)?;
        }

        assets_tmp.replace(&aicassets_path)?;
        written = Some(archive.metadata().map_err(|_| AppError::io("无法读取待发布项目包的文件信息"))?);
        Ok(())
    })?;
    let written = written.ok_or_else(|| AppError::io("项目包已发布，但缺少回执核验信息"))?;
    let (aicanvas_bytes, aicassets_bytes, archive_sha256) =
        receipt::measure(aicanvas_path, &written, &aicassets_path)?;

    let native_project_path = native.map(|pending| pending.publish()).transpose()?;
    super::post::publish(workspace_root, &clean_slug, &archive_sha256, material.post.as_ref());
    Ok(ExportBundleReceipt {
        post: material.post.as_ref().map(|p| p.summary()),
        slug: clean_slug,
        export_dir: export_dir.to_string_lossy().into_owned(),
        native_project_path,
        aicanvas_path: aicanvas_path.to_string_lossy().into_owned(),
        aicassets_path: aicassets_path.to_string_lossy().into_owned(),
        aicanvas_bytes,
        aicassets_bytes,
        archive_sha256,
        asset_count: material.assets.flat_transfer_assets.len(),
        episode_count: v4_pkg.episode_count,
        packed_voice_clips: material.assets.media_blobs.iter().filter(|m| m.media_id.starts_with("media-voice-")).count(),
    })
}

struct ProjectMaterial {
    post: Option<super::post::Prepared>,
    series_title: String,
    original_work: String,
    styled: Value,
    voice_cast: Value,
    drama_pack: Value,
    music_pack: Option<Value>,
    generated_music_files: Vec<(String, String, MediaSource)>,
    audiobook_chapters: Vec<AudiobookExportChapter>,
    assets: BuiltDramaAssets,
}

pub(super) fn load_generated_music_files(proj_dir: &Path) -> AppResult<Vec<(String, String, MediaSource)>> {
    let mut out = Vec::new();
    let allow = crate::drama::story_score::audio_filter(proj_dir);
    for v in crate::drama::music_versions::versions(proj_dir)?.into_iter().filter(|v| v.active && allow(&v.track.track_id)) {
        let fname = v.track.file_name;
        if v.missing { return Err(AppError::archive("选用的音乐已缺失，请到配乐台重新选择")); }
        let p = crate::drama::music_versions::audio_path(proj_dir, &fname)?;
        let source = MediaSource::plan(proj_dir, &p, 50 * 1024 * 1024)?;
        if let Some(source) = source {
            if v.expected.as_deref().is_some_and(|s| s != source.sha256()) {
                return Err(AppError::archive("选用的音乐已被更换，请重新导入并选用"));
            }
            out.push((fname.clone(), format!("music/{fname}"), source));
        } else if v.pinned { return Err(AppError::archive("选用的音乐为空或超过 50 MB")); }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0)); Ok(out)
}
fn norm_ver(v: Option<&Value>) -> Option<&str> {
    v.and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
}
fn validate_export_director_versions(drama_pack: &Value, styled: &Value, voice_cast: &Value) -> AppResult<()> {
    let ok = |s: &str| matches!(s, "screenplay/1" | "screenplay/2");
    for (ei, ep) in drama_pack["episodes"].as_array().into_iter().flatten().enumerate() {
        let ep_no = ep["episode_num"].as_u64().unwrap_or((ei + 1) as u64);
        let ep_v = norm_ver(ep.get("director_version"));
        if let Some(v) = ep_v.filter(|s| !ok(s)) { return Err(AppError::invalid(format!("EP{ep_no:03} 含未知导演协议版本 {v}，拒绝导出可执行生成包"))); }
        for (bi, blk) in ep["video_15s_blocks"].as_array().into_iter().flatten().enumerate() {
            let bv = norm_ver(blk.get("director_version"));
            if let Some(v) = bv.filter(|s| !ok(s)) { return Err(AppError::invalid(format!("EP{ep_no:03} S{:02} 含未知导演协议版本 {v}，拒绝导出可执行生成包", bi + 1))); }
            if ep_v != bv { return Err(AppError::invalid(format!("EP{ep_no:03} 整集版本({})与 S{:02} 任务版本({})不一致，拒绝导出可执行生成包", ep_v.unwrap_or("legacy"), bi + 1, bv.unwrap_or("legacy")))); }
            if let Err(err) = crate::drama::verify_export_v2_block(blk, styled, voice_cast) {
                return Err(AppError::invalid(format!("EP{ep_no:03} S{:02} {err}，拒绝导出可执行生成包", bi + 1)));
            }
        }
    }
    Ok(())
}
fn load_ai_canvas_material(proj_dir: &Path, slug: &str, opts: &AiCanvasExportOptions) -> AppResult<ProjectMaterial> {
    let manuscript = manuscript_for_export(proj_dir, |_, _| {})?;
    let bible = read_json_opt(&proj_dir.join("story_bible.json")).unwrap_or_else(|| json!({}));
    let greenlight_card = read_json_opt(&proj_dir.join("greenlight_card.json"));
    let series_title = bible.get("series_title").and_then(Value::as_str).filter(|s| !s.trim().is_empty()).unwrap_or(slug).to_string();

    let drama_dir = proj_dir.join("drama");
    let styled = normalize_styled_assets(read_json_opt(&drama_dir.join("styled_assets.json")), &bible, greenlight_card.as_ref());
    let voice_cast = normalize_voice_cast(read_json_opt(&drama_dir.join("voice_casting.json")), &bible, Some(&styled));
    let drama_pack = normalize_drama_pack(read_json_opt(&drama_dir.join("drama_pack.json"))).unwrap_or_else(|| json!({"episodes": []}));
    validate_export_director_versions(&drama_pack, &styled, &voice_cast)?;
    let music_pack = normalize_music_pack(crate::drama::story_score::for_use(proj_dir));

    let raw_novel = manuscript.unwrap_or_else(|| format!("《{series_title}》\n"));
    let original_work = format!("{}\n", raw_novel.trim());
    let assets = build_whitelisted_assets_and_media(proj_dir, &series_title, &styled, &voice_cast, opts.include_local_voice_clips)?;
    let generated_music_files = load_generated_music_files(proj_dir)?;
    let audiobook_chapters = if opts.include_illustrated_audiobook {
        load_project_audiobook_chapters(proj_dir)?
    } else {
        Vec::new()
    };
    let root = proj_dir.parent().and_then(Path::parent).ok_or_else(|| AppError::invalid("项目目录无效"))?;
    let post = super::post::prepare(root, proj_dir, &drama_pack, opts)?;
    Ok(ProjectMaterial { post, series_title, original_work, styled, voice_cast, drama_pack, music_pack, generated_music_files, audiobook_chapters, assets })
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
        material.post.as_ref(),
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

pub(super) fn write_v4_bundle(file: File, package: &BuiltV4Package) -> AppResult<File> {
    let mut archive = Builder::new(GzEncoder::new(file, Compression::default()));
    for entry in &package.json_entries {
        append_tar_bytes(&mut archive, &entry.path, &entry.bytes)?;
    }
    for (path, payload) in &package.asset_files {
        payload.append(&mut archive, path)?;
    }
    let file = archive.into_inner().and_then(GzEncoder::finish)
        .map_err(|e| AppError::archive(e.to_string()))?;
    file.sync_all().map_err(|e| AppError::archive(e.to_string()))?;
    Ok(file)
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

/// 单独导出素材包时同样使用独占暂存，避免复用旧的固定 .tmp。
pub(super) fn publish_assets(path: &Path, title: &str, assets: &BuiltDramaAssets) -> AppResult<()> {
    let (tmp, file) = publication::PendingFile::open(path)?;
    crate::files::archive_assets::write_assets_to(file, title, assets)?;
    tmp.replace(path)
}
