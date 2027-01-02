//! 短片独立交付。始终以制片人看过的版本为准，不读取小说章节或覆盖商业批准。
//! 模型转写期间不占项目锁。写入发生在同卷临时目录，校验完毕后一次重命名。
#[path = "film_packaging.rs"]
mod packaging;
use super::archive_assets::{build_whitelisted_assets_and_media, BuiltDramaAssets};
use crate::drama::campaign::locks::{read_json_object_strict, with_project_lock};
use crate::drama::normalizer::{normalize_music_pack, normalize_styled_assets, normalize_voice_cast};
use crate::drama::short_film::prod_delivery::{
    load_verified_delivery_snapshot_locked, FilmDeliveryVerifyInput, VerifiedFilmDeliverySnapshot as Snapshot,
};
use crate::drama::shotlist_postprocess::hydrate_voice_cast_from_disk;
use crate::drama::video_prompt_dialects::{adapt_snapshot, ALL_VIDEO_DIALECTS};

use crate::response::{AppError, AppResult};
use crate::security::path_policy::resolve_project_dir;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;

#[path = "film_delivery_tests.rs"]
#[cfg(test)]
mod tests;

/// 只接收版本引用和功能选择。客户端不得传入待发布的正文或磁盘路径。
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilmDeliveryInput {
    pub slug: String, pub commission_rev: u32, pub script_rev: u32, pub script_sha: String,
    pub storyboard_rev: Option<u32>, pub storyboard_sha: Option<String>,
    pub format: String, pub aspect: String, pub dialect: String,
    pub assets: bool, pub voices: bool, pub music: bool, pub adapt: bool,
    #[serde(default)]
    pub options: FilmOptions,
}

/// 短片交付偏好与创作输入分离。旧调用未指定时优先使用模型默认规格。
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FilmOptions {
    pub visual_style: String,
    pub resolution: String,
    pub local_sound: bool,
    #[serde(default)]
    pub expected_plan_hash: Option<String>,
}

impl FilmDeliveryInput {
    /// 用户在画布仍可切换提供方和模型，导出不绑定账号。
    pub(super) fn resolution(&self) -> AppResult<&str> {
        let chosen = self.options.resolution.as_str();
        match (self.dialect.as_str(), chosen) {
            ("minimax_h3", "") => Ok("768P"),
            (_, "") => Ok("1080p"),
            ("minimax_h3", "480p" | "512p" | "768P" | "1080p" | "2K")
            | ("happywan" | "seedance_2_0" | "seedance_2_5", "480p" | "720p" | "1080p") => Ok(chosen),
            _ => Err(AppError::invalid("分辨率与目标模型不匹配")),
        }
    }
}

/// 发布成功的交付回执。输出目标时长与生成总时长分开显示。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilmReceipt {
    pub slug: String,
    pub output_dir: PathBuf,
    pub path: PathBuf,
    pub tasks: usize,
    pub references: Vec<ReferenceSummary>,
    pub warnings: Vec<String>,
    pub target_sec: f64,
    pub archive_sha256: String,
    pub post: Option<super::post::Summary>,
    pub requested_sec: u64,
    pub prompt_stage: String,
}

/// 每段交付清单，视觉引用含待定妆卡。声音仅统计真正随段附带的样本。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReferenceSummary {
    pub shots: Vec<String>,
    pub images: Vec<String>,
    pub pending_images: Vec<String>,
    pub audio: Vec<String>,
    pub audio_ms: u64,
    pub text_only: Vec<String>,
}

/// 与交付清单同源的本地计划，不含素材字节和路径。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilmPreview {
    pub references: Vec<ReferenceSummary>,
    pub warnings: Vec<String>,
    pub requested_sec: u64,
    pub max_sec: u64,
    pub max_images: usize,
    pub max_audios: usize,
    pub resolution: String,
    pub visual_style: String,
    pub card_count: usize,
    pub caption_count: usize,
    pub plan_hash: String,
}

/// 只核验与分组。即使请求了转写也不会联系模型、写出文件或修改版本。
pub(crate) fn preflight(root: &Path, input: &FilmDeliveryInput) -> AppResult<FilmPreview> {
    if input.format == "script" {
        return Err(AppError::invalid("仅交剧本无需分镜预检"));
    }
    // 重新预检总是计算当前版本，不能因调用方携带过期指纹而无法刷新。
    let mut local = input.clone();
    local.adapt = false;
    local.options.expected_plan_hash = None;
    let m = prepare(root, &local)?;
    let mut preview = m.preview(&local)?;
    preview.warnings.extend(m.warnings);
    Ok(preview)
}

fn io(e: std::io::Error) -> AppError {
    AppError::io(e.to_string())
}

fn check(dir: &Path, input: &FilmDeliveryInput) -> AppResult<Snapshot> {
    let full = input.format != "script";
    if !matches!(input.format.as_str(), "script" | "canvas" | "standard")
        || !matches!(input.aspect.as_str(), "9:16" | "16:9" | "3:4" | "4:3" | "1:1")
        || !ALL_VIDEO_DIALECTS.contains(&input.dialect.as_str())
        || (input.voices && !input.assets)
        || (!full && input.adapt)
    {
        return Err(AppError::invalid("短片交付选项无效"));
    }
    if full {
        input.resolution()?;
        if input.options.visual_style.contains(['\0', '\n', '\r']) {
            return Err(AppError::invalid("请使用单行画风描述"));
        }
    }
    let verify = FilmDeliveryVerifyInput {
        expected_commission_rev: Some(input.commission_rev),
        expected_script_rev: Some(input.script_rev),
        expected_storyboard_rev: if full { input.storyboard_rev } else { None },
        require_storyboard: full,
        allow_stale: false,
        ..Default::default()
    };
    let snapshot = load_verified_delivery_snapshot_locked(dir, &input.slug, &verify)?;
    if snapshot.script.content_sha256 != input.script_sha
        || (full
            && !snapshot.storyboard.as_ref().is_some_and(|b| {
                Some(b.storyboard_rev) == input.storyboard_rev
                    && Some(&b.content_sha256) == input.storyboard_sha.as_ref()
            }))
    {
        return Err(AppError::invalid("剧本或分镜已更新，请重新核对后交付"));
    }
    Ok(snapshot)
}

/// 导出中间稿仅存在当前请求内。
pub(crate) struct Material {
    pub(super) snapshot: Snapshot, pub(super) pack: Value, pub(super) styled: Value,
    pub(super) assets: Option<BuiltDramaAssets>, pub(super) voices: Value, pub(super) music: Option<Value>,
    pub(super) warnings: Vec<String>, pub(super) post: Option<super::post::Prepared>,
    pub(super) adapted_verified: bool, pub(super) input_assets_sha256: String,
}

fn asset_doc(dir: &Path, file: &str) -> AppResult<Option<Value>> {
    let path = dir.join("drama").join(file);
    if path.exists() && super::archive_media::inside(dir, &path)?.is_none() {
        return Err(AppError::invalid("素材文件不得指向当前项目之外"));
    }
    read_json_object_strict(&path, file)
}

/// 提交正式转写前将当前输入绑定到预检结果。免费草稿兼容未提供指纹的调用方。
pub(crate) fn prepare(root: &Path, input: &FilmDeliveryInput) -> AppResult<Material> {
    let dir = resolve_project_dir(root, &input.slug, true)?;
    let snapshot = with_project_lock(&dir, || check(&dir, input))?;
    let mut m = Material {
        snapshot, pack: Value::Null, styled: json!({}), assets: None, voices: json!({}), music: None,
        warnings: vec![], post: None, adapted_verified: false, input_assets_sha256: "script_only".into(),
    };
    if input.format == "script" {
        return Ok(m);
    }
    m.warnings
        .extend(m.snapshot.lint_warnings.iter().map(|w| w.message.clone()));
    let project_styled = asset_doc(&dir, "styled_assets.json")?;
    if input.assets {
        m.styled = normalize_styled_assets(project_styled.clone(), &json!({}), None);
    }
    super::film_visual::apply_with_project_style(
        &mut m.styled,
        input.options.visual_style.trim(),
        &m.snapshot.commission.raw_request,
        project_styled.as_ref(),
    );
    m.styled["short_film_resolution"] = json!(input.resolution()?);
    let plan = super::film_projection::plan(&m.snapshot, input, &mut m.styled, &mut m.warnings)?;
    if input.voices {
        m.voices = normalize_voice_cast(
            asset_doc(&dir, "voice_casting.json")?,
            &json!({}),
            Some(&m.styled),
        );
        hydrate_voice_cast_from_disk(&dir, &mut m.voices);
    }
    if input.music {
        m.music = normalize_music_pack(crate::drama::story_score::for_use(&dir));
    }
    let assets = build_whitelisted_assets_and_media(&dir, &m.title(), &m.styled, &m.voices, input.voices)?;
    m.pack = super::film_projection::project(
        &m.snapshot,
        input,
        &m.styled,
        &m.voices,
        m.music.as_ref(),
        &assets,
        plan,
        &mut m.warnings,
    )?;
    m.assets = Some(assets);
    m.input_assets_sha256 = packaging::compute_plan_hash(&dir, input, &m.snapshot, m.assets.as_ref())?;
    m.verify_plan(input)?;
    if input.format == "canvas" {
        m.post = Some(super::post::film::prepare(
            root, &dir, input, &m.snapshot, &m.pack["episodes"][0], &mut m.warnings,
        )?);
    }
    Ok(m)
}

impl Material {
    fn verify_plan(&self, input: &FilmDeliveryInput) -> AppResult<()> {
        match input.options.expected_plan_hash.as_deref().map(str::trim) {
            None | Some("") if input.adapt => Err(AppError::invalid("正式转写缺少预检指纹，请重新预检后再提交")),
            None | Some("") => Ok(()),
            Some(hash) if hash == self.input_assets_sha256 => Ok(()),
            _ => Err(AppError::invalid("预检后画风、资产或版本已变化，请重新预检后再提交")),
        }
    }

    fn title(&self) -> String {
        if self.snapshot.workspace.project_mode == "commercial_campaign" {
            format!("【内部工作稿】{}", self.snapshot.project_title)
        } else {
            self.snapshot.project_title.clone()
        }
    }

    /// 仅显式委托时复用剧集原生方言转写逻辑。保留原稿并拒绝缺词或错绑。
    pub(crate) async fn translate(
        &mut self,
        app: Option<&tauri::AppHandle>,
        root: &Path,
        input: &FilmDeliveryInput,
    ) -> AppResult<()> {
        if !input.adapt {
            return Ok(());
        }
        self.verify_plan(input)?;
        let updated = adapt_snapshot(
            app,
            root,
            &input.slug,
            1,
            Some(vec![input.dialect.clone()]),
            true,
            self.pack.clone(),
            &self.styled,
            &self.voices,
            self.music.as_ref(),
        )
        .await?
        .ok_or_else(|| AppError::llm("未取得转写版本"))?;
        super::film_projection::check_adaptation(&self.pack, &updated, &input.dialect)?;
        self.pack = updated;
        self.adapted_verified = true;
        Ok(())
    }
}

fn child(parent: &Path, leaf: &str) -> AppResult<PathBuf> {
    let path = parent.join(leaf);
    match fs::create_dir(&path) {
        Ok(()) => (),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
        Err(e) => return Err(io(e)),
    }
    if !fs::symlink_metadata(&path).map_err(io)?.is_dir() || fs::canonicalize(&path).map_err(io)? != path {
        return Err(AppError::invalid("导出文件夹不在项目内或存在链接"));
    }
    Ok(path)
}

/// 组装后再次锁内校验，旧请求、撤选、改稿都不会发布过期工程。
pub(crate) fn publish(root: &Path, input: &FilmDeliveryInput, m: Material) -> AppResult<FilmReceipt> {
    let dir = resolve_project_dir(root, &input.slug, true)?.canonicalize().map_err(io)?;
    let base = child(&child(&dir, "exports")?, "short_film")?;
    let tmp = tempfile::Builder::new().prefix(".part-").tempdir_in(&base).map_err(io)?;
    let folder = base.join(format!("v{}-{}-{}", input.script_rev, input.format, Uuid::new_v4().simple()));
    let prompt_stage = if input.format == "script" { "script_only" } else if m.adapted_verified { "adapted_formal" } else { "draft_local" }.into();
    let mut receipt = FilmReceipt {
        slug: input.slug.clone(), output_dir: folder.clone(), path: folder.clone(),
        warnings: m.warnings.clone(), tasks: 0, references: vec![], requested_sec: 0, target_sec: 0.,
        archive_sha256: String::new(), post: None, prompt_stage,
    };
    if input.adapt && input.format != "script" && !m.adapted_verified {
        return Err(AppError::llm("正式提示词尚未通过合同验证，已阻止发布"));
    }
    let name = m.write(tmp.path(), &dir, input, &mut receipt)?;
    if !name.is_empty() {
        receipt.path = folder.join(name);
    }
    with_project_lock(&dir, || {
        let final_state = check(&dir, input)?;
        if final_state.commission.commission_hash != m.snapshot.commission.commission_hash {
            return Err(AppError::invalid("交付期间委托已变化，未发布"));
        }
        if packaging::compute_plan_hash(&dir, input, &final_state, m.assets.as_ref())? != m.input_assets_sha256 {
            return Err(AppError::invalid("交付期间所选资产、配乐或画风已变化，请重新预检后再发布"));
        }
        if let Some(assets) = m.assets.as_ref() {
            for blob in &assets.media_blobs { blob.source.verify_unchanged()?; }
        }
        fs::rename(tmp.path(), &folder).map_err(io)?;
        if receipt.post.is_some() {
            super::post::publish(root, &input.slug, &receipt.archive_sha256, m.post.as_ref());
        }
        Ok(())
    })?;
    Ok(receipt)
}

/// 本机回填前复核交付的剧本和分镜，不能将旧计划自动写回已改稿项目。
pub(super) fn current(root: &Path, input: &FilmDeliveryInput) -> bool {
    resolve_project_dir(root, &input.slug, true)
        .and_then(|dir| with_project_lock(&dir, || check(&dir, input))).is_ok()
}
