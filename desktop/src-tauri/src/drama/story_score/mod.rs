//! 已有短稿的可选声音设计。音乐提示接入现有配乐台，绝不在写稿、试读、导出时付费生成。
//! 草稿时间只用于试听。正式后期在同一版文字、同一集上重新定位动作。
mod correction;
mod design;
mod handoff;
pub(crate) use handoff::{audio_filter, brief, for_use};
mod library;
#[cfg(test)]
mod tests;

use super::campaign::locks::{read_json_object_strict, with_project_lock};
use crate::novel::{
    detail::{get_project_detail, ProjectDetail},
    llm::LLMClient,
    storage::{atomic_write_json, list_chapter_numbers},
    workspace_descriptor::ensure_workspace_action,
};
use crate::response::{AppError, AppResult};
use crate::security::path_policy::resolve_project_dir;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{fs, path::Path};

pub(crate) use library::{current_library, evidenced, unique_entry};

const FILE: &str = "drama/music_pack.json";

/// 预演与导出用相同的正文、活动版本和时长。导出无需把配乐二次发给模型。
struct Source {
    body: String,
    timing: Value,
    fingerprint: String,
    no_fx: bool,
    intent: String,
    no_music: bool,
}

fn source(dir: &Path) -> AppResult<Source> {
    let ws = ensure_workspace_action(dir, "compile_drama")?;
    if !matches!(ws.project_mode.as_str(), "ip_story" | "commercial_campaign")
        || ws.approval_stale
        || ws.delivery_kind == "copy_only"
        || list_chapter_numbers(dir) != [1]
    {
        return Err(AppError::invalid(
            "仅支持已有可制作正文的单篇或已批准的活动短稿",
        ));
    }
    let path = dir.join("chapters/ch_001.md");
    if !fs::symlink_metadata(&path).is_ok_and(|m| m.is_file())
        || !path.canonicalize().is_ok_and(|p| p.starts_with(dir))
    {
        return Err(AppError::invalid("短稿路径无效"));
    }
    let body = fs::read_to_string(path).map_err(|e| AppError::io(e.to_string()))?;
    if body.trim().is_empty() {
        return Err(AppError::invalid("请先保存正文"));
    }
    let bible =
        read_json_object_strict(&dir.join("story_bible.json"), "创作设定")?.unwrap_or_default();
    let meta = read_json_object_strict(&dir.join("project.json"), "项目信息")?.unwrap_or_default();
    let intent = bible["creative_intent"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let timing = json!({"episode":meta["creation_profile"]["episodeLength"],
        "seconds":meta["target_duration_sec"].as_u64().or(bible["target_duration_sec"].as_u64()).unwrap_or(0)});
    let no_fx = no_effects(&bible);
    let no_music = bible["sound_constraints"]["noMusic"] == true || explicit_silence(&intent);
    let raw = json!([
        body,
        timing,
        intent,
        bible["sound_constraints"],
        meta["approved_approval_id"],
        ws.approved_brief_rev,
        ws.approved_pitch_id
    ]);
    let fingerprint = format!("{:x}", Sha256::digest(raw.to_string().as_bytes()));
    Ok(Source {
        body,
        timing,
        fingerprint,
        no_fx,
        intent,
        no_music,
    })
}

fn explicit_silence(s: &str) -> bool {
    s.to_lowercase()
        .split(['，', ',', '。', '；', '、', '\n', '：', ':', ';'])
        .any(|x| {
            matches!(
                x.trim(),
                "无音乐"
                    | "不要配乐"
                    | "无配乐"
                    | "无背景音乐"
                    | "无需配乐"
                    | "无bgm"
                    | "no music"
                    | "no bgm"
                    | "纯环境声"
                    | "全程静默"
            )
        })
}

/// 已批准的旧活动可能只有按行记录的声音限制。
pub(crate) fn no_effects(bible: &Value) -> bool {
    bible["sound_constraints"]["noSfx"] == true
        || bible["creative_intent"].as_str().is_some_and(|s| {
            s.split(['，', ',', '。', '；', '、', '\n', '：', ':', ';'])
                .any(|p| {
                    matches!(
                        p.trim(),
                        "无音效" | "禁止音效" | "不要音效" | "全程静默" | "no sfx"
                    )
                })
        })
}

pub(crate) fn current(dir: &Path, plan: &Value) -> bool {
    source(dir).is_ok_and(|src| plan["source_sha256"] == src.fingerprint)
}

fn load_pack(dir: &Path) -> AppResult<Option<Value>> {
    let doc = read_json_object_strict(&dir.join(FILE), "配乐方案")?;
    if doc.as_ref().is_some_and(|p| !p["directions"].is_array()) {
        return Err(AppError::invalid("已有配乐方案结构异常，未改写"));
    }
    Ok(doc)
}

fn commit(dir: &Path, before: Option<Value>, src: &Source, plan: Value) -> AppResult<()> {
    with_project_lock(dir, || {
        if source(dir)?.fingerprint != src.fingerprint || load_pack(dir)? != before {
            return Err(AppError::invalid(
                "创作内容、审批或配乐方案已改变，保留原文件，请重新设计",
            ));
        }
        let combined = design::attach(before, plan)?;
        atomic_write_json(&dir.join(FILE), &combined)
    })
}

/// 显式点选后调用文字模型。任何一家音乐引擎均可接手，未选择引擎也可用外部回传。
pub async fn arrange_story(root: &Path, slug: &str) -> AppResult<ProjectDetail> {
    let dir = resolve_project_dir(root, slug, true)?;
    let src = source(&dir)?;
    let before = load_pack(&dir)?;
    let items = if src.no_fx {
        vec![]
    } else {
        current_library(root)
    };
    let packet = json!({"短稿":src.body,"时长约定":src.timing,
        "创作意图":src.intent,"禁止配乐":src.no_music,"禁止拟音":src.no_fx,
        "本机可选音效":library::catalog(root,&items,&src.body)});
    let llm = LLMClient::new(root, Some(dir.join("logs")));
    let plan = correction::arrange(&llm, &src, &items, packet).await?;
    commit(&dir, before, &src, plan)?;
    get_project_detail(root, slug)
}

/// 无网络检查与正式动作共用项目、审批、正文和配乐数据校验。
pub fn validate_story(root: &Path, slug: &str) -> AppResult<()> {
    let dir = resolve_project_dir(root, slug, true)?;
    source(&dir)?;
    load_pack(&dir)?;
    Ok(())
}

/// 仅为当前短稿回传已完成的本地音频，失效方案须先更新。
pub fn validate_selection(root: &Path, slug: &str, doc: &Value) -> AppResult<()> {
    let dir = resolve_project_dir(root, slug, true)?;
    if !current(&dir, &doc["story_score"])
        || doc["story_score"]["direction_id"] != doc["selected_direction_id"]
    {
        return Err(AppError::invalid("声音方案与当前稿件或配乐方向不一致"));
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn seed_for_test(dir: &Path, draft: &Value) {
    let s = source(dir).unwrap();
    commit(dir, None, &s, design::assemble(&s, draft, &[]).unwrap()).unwrap();
}
