//! 将核验过的短片快照写入独立交付目录。仅使用现有归档格式。
use super::*;
use crate::files::archive_assets::write_assets_to;
use crate::files::archive_media::Payload;
use crate::files::archive_nodes::AiCanvasExportOptions;
use crate::files::archive_v4::{build_v4_project_package, V4ExportContext};
use crate::files::project_archive::{load_generated_music_files, write_v4_bundle};
use crate::novel::storage::{atomic_write_json, atomic_write_text};
use std::fs::File;

impl Material {
    /// 预检和正式交付共用逐段统计，包括待定妆卡和实际音色时长。
    pub(crate) fn preview(&self, input: &FilmDeliveryInput) -> AppResult<FilmPreview> {
        let spec = crate::drama::video_prompt_adapter::resolve_video_model_spec(&input.dialect);
        let blocks = self.pack["episodes"][0]["video_15s_blocks"]
            .as_array()
            .ok_or_else(|| AppError::invalid("未生成分镜块"))?;
        let (card_count, caption_count) = self.post.as_ref().map_or((0, 0), |p| p.film_counts());
        let mut preview = FilmPreview {
            resolution: input.resolution()?.into(),
            visual_style: self.styled["visual_style_anchor"]
                .as_str()
                .unwrap_or_default()
                .into(),
            card_count,
            caption_count,
            plan_hash: self.input_assets_sha256.clone(),
            max_sec: u64::from(spec.max_sec),
            max_images: spec.max_images,
            max_audios: spec.max_audios,
            references: Vec::with_capacity(blocks.len()),
            warnings: vec![],
            requested_sec: blocks
                .iter()
                .filter_map(|b| b["generation_duration_sec"].as_u64())
                .sum(),
        };
        let assets = self
            .assets
            .as_ref()
            .ok_or_else(|| AppError::invalid("缺少资产快照"))?;
        let bound_images: std::collections::HashSet<_> = assets
            .flat_transfer_assets
            .iter()
            .filter(|c| {
                c.pointer("/referenceImages/0/imageUrl")
                    .and_then(Value::as_str)
                    .is_some()
            })
            .filter_map(|c| c["id"].as_str())
            .collect();
        for (idx, b) in blocks.iter().enumerate() {
            let names = |items: &Value| {
                items
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(|s| {
                        s.strip_prefix("@drama{")
                            .and_then(|v| v.split_once(':'))
                            .map_or(s, |(_, n)| n.trim_end_matches('}'))
                            .to_owned()
                    })
                    .collect::<Vec<_>>()
            };
            let (images, audio): (Vec<_>, Vec<_>) = b["referenced_assets"]
                .as_array()
                .into_iter()
                .flatten()
                .cloned()
                .partition(|v| !v.as_str().unwrap_or_default().contains("#voice/"));
            let pending: Vec<_> = images
                .iter()
                .filter(|v| {
                    v.as_str()
                        .and_then(|s| s.strip_prefix("@drama{")?.split_once(':'))
                        .is_none_or(|(id, _)| !bound_images.contains(id))
                })
                .cloned()
                .collect();
            if input.dialect == "minimax_h3" && !audio.is_empty() && pending.len() == images.len() {
                preview.warnings.push(format!("第 {} 段有声纹但未绑定图片。秘塔 H3 不支持单独的参考音频，请在生成前补图或取消该段声纹。",idx+1));
            }
            preview.references.push(ReferenceSummary {
                pending_images: names(&Value::Array(pending)),
                shots: b["camera_shots"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|s| s["id"].as_str().map(String::from))
                    .collect(),
                images: names(&Value::Array(images)),
                audio: names(&Value::Array(audio)),
                audio_ms: b["reference_audio_ms"].as_u64().unwrap_or(0),
                text_only: names(&b["text_only_assets"]),
            });
        }
        Ok(preview)
    }

    pub(super) fn write(
        &self,
        out: &Path,
        dir: &Path,
        input: &FilmDeliveryInput,
        receipt: &mut FilmReceipt,
    ) -> AppResult<String> {
        let s = &self.snapshot;
        let script = &s.script.script_text;
        let commercial = s.workspace.project_mode == "commercial_campaign";
        let script_name = if commercial {
            let msg = "商业项目的短片交付仅供内部制作，不代表客户批准。";
            receipt.warnings.push(msg.into());
            atomic_write_text(&out.join("内部工作稿说明.txt"), msg)?;
            "内部工作稿-剧本.txt"
        } else {
            "剧本.txt"
        };
        atomic_write_text(&out.join(script_name), script)?;
        if input.format == "script" {
            return Ok(script_name.into());
        }
        let title = self.title();
        let board = s
            .storyboard
            .as_ref()
            .ok_or_else(|| AppError::invalid("缺少分镜"))?;
        atomic_write_json(
            &out.join("导演分镜.json"),
            &json!({
                "coreAssets":board.core_assets,"title":board.title,"directorPlan":board.director_plan,"shots":board.shots,
                "scriptRev":s.script.script_rev,"storyboardRev":board.storyboard_rev,
                "totalDurationSec":board.total_duration_sec,"warnings":s.lint_warnings,
            }),
        )?;
        let blocks = self.pack["episodes"][0]["video_15s_blocks"]
            .as_array()
            .ok_or_else(|| AppError::invalid("未生成分镜块"))?;
        let preview = self.preview(input)?;
        receipt.tasks = preview.references.len();
        receipt.target_sec = board.shots.last().map_or(0., |s| s.end_sec);
        receipt.references = preview.references;
        receipt.requested_sec = preview.requested_sec;
        receipt.warnings.extend(preview.warnings);
        let assets = self
            .assets
            .as_ref()
            .ok_or_else(|| AppError::invalid("缺少资产快照"))?;
        atomic_write_json(
            &out.join("逐段参考.json"),
            &json!({
                "model":input.dialect, "resolution":input.resolution()?, "aspect":input.aspect,
                "promptStage": receipt.prompt_stage,
                "edit":blocks.iter().map(|b|json!({"range":b["time_range"],"requestedSec":b["generation_duration_sec"],
                    "targetSec":b["target_duration_sec"],"trim":b["trim_hint"]})).collect::<Vec<_>>(),
                "storyboardSha":board.content_sha256, "shots":receipt.references,
                "bindings":blocks.iter().map(|b|&b["referenced_assets"]).collect::<Vec<_>>(),
            }),
        )?;
        let stage_note = if receipt.prompt_stage == "adapted_formal" {
            "提示词阶段：正式适配稿（已通过模型方言合同校验）"
        } else {
            "提示词阶段：本地草稿（未调用文本模型转写，适合定妆准备与结构预检）"
        };
        atomic_write_text(&out.join("交付说明.txt"), &format!("目标模型：{}\n{stage_note}\n", input.dialect))?;
        let tracks = if input.music {
            load_generated_music_files(dir)?
        } else {
            vec![]
        };
        if input.music && tracks.is_empty() && self.music.is_none() {
            receipt.warnings.push("本项目没有可交付的配乐".into());
        }
        if input.voices
            && !assets
                .media_blobs
                .iter()
                .any(|m| m.media_id.starts_with("media-voice-"))
        {
            receipt.warnings.push("本项目没有已绑定的音色文件".into());
        }
        if input.assets {
            write_assets_to(
                File::create(out.join("短片素材.aicassets")).map_err(io)?,
                &title,
                assets,
            )?;
        }
        if input.format == "standard" {
            crate::files::general_export::write_script_files(out, Some(&self.pack))?;
            if input.assets {
                atomic_write_json(&out.join("定妆与道具.json"), &self.styled)?;
                for blob in &assets.media_blobs {
                    write_media(out, &blob.rel_media_path, &Payload::Media(blob.source.clone()))?;
                }
            }
            if input.voices {
                atomic_write_json(&out.join("配音表.json"), &self.voices)?;
            }
            if let Some(doc) = &self.music {
                atomic_write_json(&out.join("配乐.json"), doc)?;
            }
            for (_, rel, source) in tracks {
                write_media(out, &rel, &Payload::Media(source))?;
            }
            return Ok(String::new());
        }
        let ts = chrono::Utc::now().timestamp_millis() as u64;
        let id = Uuid::new_v4().simple().to_string();
        let opts = AiCanvasExportOptions {
            video_aspect_ratio: input.aspect.clone(),
            include_local_voice_clips: input.voices,
            include_illustrated_audiobook: false,
            ..Default::default()
        };
        let stage_tag = if receipt.prompt_stage == "adapted_formal" { "formal" } else { "draft" };
        let pkg_title = format!("{title} [{}]", if receipt.prompt_stage == "adapted_formal" { "正式" } else { "草稿" });
        let pkg = build_v4_project_package(
            &input.slug,
            &pkg_title,
            script,
            &self.styled,
            &self.pack,
            self.music.as_ref(),
            &tracks,
            &[],
            assets,
            self.post.as_ref(),
            &opts,
            ts,
            &V4ExportContext {
                project_id: &format!("series-{id}"),
                lineage_id: &format!("lineage-{id}"),
                content_time: ts,
                previous_exchange: None,
            },
        )?;
        crate::files::film_projection::verify_canvas(&pkg, blocks, input)?;
        if !pkg.json_entries.iter().any(|f| f.path == "video-editor.json") {
            return Err(AppError::archive("短片剪辑底稿未能写入，已停止发布"));
        }
        let name = format!(
            "{}{}-{stage_tag}.aicanvas",
            if commercial { "内部工作稿-" } else { "" },
            input.slug
        );
        let path = out.join(&name);
        write_v4_bundle(File::create(&path).map_err(io)?, &pkg)?;
        if let Some(post) = self.post.as_ref().filter(|p| p.automatic()) {
            use sha2::{Digest, Sha256};
            let mut hasher = Sha256::new();
            std::io::copy(&mut File::open(path).map_err(io)?, &mut hasher).map_err(io)?;
            receipt.archive_sha256 = format!("{:x}", hasher.finalize());
            receipt.post = Some(post.summary());
        }
        Ok(name)
    }
}

fn write_media(out: &Path, rel: &str, media: &Payload) -> AppResult<()> {
    if Path::new(rel)
        .components()
        .any(|p| !matches!(p, std::path::Component::Normal(_)))
    {
        return Err(AppError::invalid("非法交付相对路径"));
    }
    let path = out.join(rel);
    fs::create_dir_all(path.parent().unwrap()).map_err(io)?;
    media.write_native(File::create_new(path).map_err(io)?)
}

/// 按实际生效的规范化输入（画风结果、按开关启用的资产/音色/配乐及已绑媒体摘要）计算交付计划指纹。
pub(super) fn compute_plan_hash(
    dir: &Path, input: &FilmDeliveryInput, snap: &Snapshot, assets: Option<&BuiltDramaAssets>,
) -> AppResult<String> {
    if input.format == "script" { return Ok("script_only".into()); }
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    let res = input.resolution()?;
    for part in [input.format.as_str(), input.dialect.as_str(), input.aspect.as_str(), res,
        snap.commission.commission_hash.as_str(), snap.script.content_sha256.as_str(),
        snap.storyboard.as_ref().map_or("", |b| b.content_sha256.as_str())] {
        h.update(part.as_bytes());
        h.update(b"\0");
    }
    h.update([u8::from(input.options.local_sound), u8::from(input.assets), u8::from(input.voices), u8::from(input.music)]);
    let proj_styled = asset_doc(dir, "styled_assets.json")?;
    let mut eff = json!({});
    super::super::film_visual::apply_with_project_style(&mut eff, input.options.visual_style.trim(), &snap.commission.raw_request, proj_styled.as_ref());
    for key in ["visual_style_anchor", "visual_style_source", "visual_style_locked"] {
        h.update(eff[key].to_string().as_bytes());
        h.update(b"\0");
    }
    if input.assets {
        if let Some(ref s) = proj_styled { h.update(serde_json::to_string(s).unwrap_or_default().as_bytes()); }
    }
    if input.voices {
        if let Some(ref v) = asset_doc(dir, "voice_casting.json")? { h.update(serde_json::to_string(v).unwrap_or_default().as_bytes()); }
    }
    if input.music {
        if let Some(ref mp) = asset_doc(dir, "music_pack.json")? { h.update(serde_json::to_string(mp).unwrap_or_default().as_bytes()); }
        for (id, rel, src) in load_generated_music_files(dir)? {
            h.update(id.as_bytes()); h.update(rel.as_bytes()); h.update(src.sha256().as_bytes());
        }
    }
    if let Some(a) = assets {
        let mut sorted: Vec<(&str, &str)> = a.media_blobs.iter().map(|b| (b.media_id.as_str(), b.source.sha256())).collect();
        sorted.sort_unstable();
        for (id, dig) in sorted { h.update(id.as_bytes()); h.update(dig.as_bytes()); }
    }
    Ok(format!("{:x}", h.finalize()))
}
