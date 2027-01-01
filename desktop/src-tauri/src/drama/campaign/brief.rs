//! 版本化活动 Brief 校验、不可变落盘与项目限定素材隔离。
//!
//! 关键不变量：
//! 1. 生成前先阻断硬冲突（如同时要求“无对白”和“角色必须口播”、已撤权演员继续参与）；
//! 2. 禁止将已有 `serial_novel` 长篇连载或元数据损坏项目原地改为活动/IP轨道；
//! 3. 每次保存均在项目写锁下生成递增不可变快照 `state/brief/rev_NNNN.json`，支持预期版本校验。

use base64::Engine;
use chrono::NaiveDate;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;

use super::checks::today_utc_ymd;
use super::locks::{read_json_object_strict, with_project_lock};
use super::{BriefRevisionRecord, CampaignAssetRef, CampaignBrief};
use crate::novel::storage::{atomic_write_json, list_chapter_numbers, read_json_opt, utc_now_iso};
use crate::novel::workspace_descriptor::describe_workspace;
use crate::response::{AppError, AppResult};
use crate::security::path_policy::resolve_project_dir;

const MAX_CAMPAIGN_ASSET_BYTES: usize = 16 * 1024 * 1024;

/// 计算 Brief 规范化内容指纹（稳定锚定所有创作与商业条款）。
pub fn brief_sha256(brief: &CampaignBrief) -> String {
    let raw = serde_json::to_vec(brief).unwrap_or_default();
    format!("{:x}", Sha256::digest(raw))
}

/// 在保存或调用模型前执行硬性规则冲突校验，返回非阻断提醒列表。
pub fn validate_brief(brief: &CampaignBrief) -> AppResult<Vec<String>> {
    if brief.summary_prompt.trim().is_empty() && brief.locked_story_facts.is_empty() {
        return Err(AppError::invalid("请至少填写本条作品的核心需求或不可改故事事实"));
    }
    if brief.sound.no_dialogue && brief.sound.require_spoken_pitch {
        return Err(AppError::invalid("要求冲突：同时勾选了「无对白」与「角色必须口播」，请先解决冲突"));
    }
    if brief.sound.no_character_voice && brief.sound.require_spoken_pitch {
        return Err(AppError::invalid("要求冲突：同时勾选了「无角色发声」与「角色必须口播」，请先解决冲突"));
    }
    let db = &brief.duration_budget;
    if db.delivery_target_sec > 0 && db.story_budget_sec > db.delivery_target_sec {
        return Err(AppError::invalid(format!(
            "时长预算冲突：故事预算 {} 秒超过了成片总目标 {} 秒",
            db.story_budget_sec, db.delivery_target_sec
        )));
    }
    if !matches!(db.delivery_kind.as_str(), "short_story_and_copy" | "copy_only") {
        return Err(AppError::invalid(format!("不支持的交付形态：{}", db.delivery_kind)));
    }
    let today_ymd = today_utc_ymd();
    let today = NaiveDate::parse_from_str(&today_ymd, "%Y-%m-%d").ok();
    let mut warnings = Vec::new();
    for cast in &brief.cast_and_rights {
        if cast.revoked {
            return Err(AppError::invalid(format!(
                "出演者「{}」授权已撤回，请先移出班底或重新确认授权",
                cast.role_name
            )));
        }
        if let Some(raw_until) = cast.valid_until.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            match (NaiveDate::parse_from_str(raw_until, "%Y-%m-%d"), today) {
                (Err(_), _) => {
                    return Err(AppError::invalid(format!(
                        "出演者「{}」授权有效期「{raw_until}」格式无效（请使用 YYYY-MM-DD）",
                        cast.role_name
                    )));
                }
                (Ok(until), Some(now)) if until < now => {
                    warnings.push(format!(
                        "出演者「{}」授权已于 {raw_until} 过期，对外导出与发布将被阻断",
                        cast.role_name
                    ));
                }
                _ => {}
            }
        }
        if !cast.channel_authorized {
            warnings.push(format!(
                "「{}」尚未确认投放渠道授权（channelAuthorized=false），对外导出与发布将被阻断",
                cast.role_name
            ));
        }
        if !cast.portrait_authorized && cast.cast_mode != "new_character" {
            warnings.push(format!("「{}」尚未确认肖像使用授权，进入图像定妆前需补齐", cast.role_name));
        }
        if !cast.voice_authorized && !brief.sound.no_dialogue && !brief.sound.no_character_voice {
            warnings.push(format!("「{}」尚未确认声纹授权，进入配音/有声书前需补齐", cast.role_name));
        }
    }
    if let Some(comm) = &brief.commercial {
        for claim in &comm.mandatory_claims {
            if claim.requirement_id.trim().is_empty() || claim.text.trim().is_empty() {
                return Err(AppError::invalid("每条商业必露卖点均须具备稳定 requirementId 与正文"));
            }
            if claim.proof_note.trim().is_empty() {
                warnings.push(format!("卖点 {} 尚未填写事实依据/证明说明，对外发布前需核验", claim.requirement_id));
            }
        }
        if brief.sound.no_dialogue && !comm.cta_text.trim().is_empty() {
            warnings.push("当前为无对白模式，CTA 建议通过画面字幕或平台配文呈现而非角色口播".into());
        }
    }
    Ok(warnings)
}

/// 列出该项目已保存的所有 Brief 版本号（升序）。
pub fn list_brief_revisions(proj_dir: &Path) -> Vec<u32> {
    let mut revs: Vec<u32> = fs::read_dir(proj_dir.join("state").join("brief"))
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_str()?.to_string();
            name.strip_prefix("rev_")?.strip_suffix(".json")?.parse::<u32>().ok()
        })
        .collect();
    revs.sort();
    revs
}

/// 读取指定版本的 Brief 快照。
pub fn read_brief_revision(proj_dir: &Path, rev: u32) -> Option<BriefRevisionRecord> {
    let path = proj_dir.join("state").join("brief").join(format!("rev_{rev:04}.json"));
    read_json_opt(&path).and_then(|v| serde_json::from_value(v).ok())
}

/// 读取最新版 Brief 快照。
pub fn read_latest_brief(proj_dir: &Path) -> Option<BriefRevisionRecord> {
    list_brief_revisions(proj_dir).last().copied().and_then(|r| read_brief_revision(proj_dir, r))
}

/// 不可变保存新一版 Brief，同步更新 `project.json` 轻量指针（严禁原地改写长篇连载或损坏项目）。
pub fn save_brief_revision(
    workspace_root: &Path,
    slug: &str,
    mut brief: CampaignBrief,
    expected_rev: Option<u32>,
) -> AppResult<BriefRevisionRecord> {
    let proj_dir = resolve_project_dir(workspace_root, slug, false)?;
    if proj_dir.is_symlink() {
        return Err(AppError::invalid("非法项目目录"));
    }
    with_project_lock(&proj_dir, || {
        let meta_opt = read_json_object_strict(&proj_dir.join("project.json"), "project.json")?;
        let bible_opt = read_json_object_strict(&proj_dir.join("story_bible.json"), "story_bible.json")?;
        let chapter_count = list_chapter_numbers(&proj_dir).len();

        let existing_meta = meta_opt.clone().unwrap_or_else(|| json!({}));
        let existing_bible = bible_opt.clone().unwrap_or_else(|| json!({}));
        let has_existing_project = meta_opt.is_some() || bible_opt.is_some() || chapter_count > 0;

        if has_existing_project {
            let ws = describe_workspace(&proj_dir, &existing_meta, &existing_bible, chapter_count);
            if ws.metadata_conflict || ws.project_mode == "unknown_readonly" {
                return Err(AppError::invalid("项目元数据冲突或为只读未知模式，禁止写入新 Brief"));
            }
            if ws.project_mode == "serial_novel" {
                return Err(AppError::invalid(
                    "该项目为长篇连载小说（serial_novel），禁止原地改为活动/IP短片轨道；请新建独立项目或从 IP 档案派生新项目",
                ));
            }
        }

        let locked_bible_mode = existing_bible
            .get("project_mode")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if brief.identity.project_mode.trim().is_empty() {
            brief.identity.project_mode = locked_bible_mode
                .map(String::from)
                .or_else(|| {
                    existing_meta
                        .get("project_mode")
                        .and_then(|v| v.as_str())
                        .filter(|s| matches!(*s, "ip_story" | "commercial_campaign"))
                        .map(String::from)
                })
                .unwrap_or_else(|| {
                    if brief.commercial.is_some() {
                        "commercial_campaign".into()
                    } else {
                        "ip_story".into()
                    }
                });
        } else if !matches!(brief.identity.project_mode.as_str(), "ip_story" | "commercial_campaign") {
            return Err(AppError::invalid(format!(
                "活动 Brief 仅支持 ip_story 或 commercial_campaign 模式，不支持：{}",
                brief.identity.project_mode
            )));
        } else if let Some(bm) = locked_bible_mode {
            if bm != brief.identity.project_mode {
                return Err(AppError::invalid(format!(
                    "现有故事圣经已锁定轨道为 {bm}，禁止直接切换为 {}（请新建独立项目）",
                    brief.identity.project_mode
                )));
            }
        }

        if brief.identity.content_language.trim().is_empty() {
            brief.identity.content_language = "zh-CN".into();
        }
        if brief.identity.story_type.trim().is_empty() {
            brief.identity.story_type = if brief.duration_budget.delivery_kind == "copy_only" {
                "copy_only".into()
            } else if brief.commercial.is_some() {
                "brand_creative".into()
            } else {
                "holiday_promo".into()
            };
        }
        let warnings = validate_brief(&brief)?;

        let latest = list_brief_revisions(&proj_dir).last().copied().unwrap_or(0);
        if let Some(exp) = expected_rev {
            if exp != latest {
                return Err(AppError::invalid(format!(
                    "Brief 已被更新至 rev {latest}（预期 rev {exp}），请刷新后再保存"
                )));
            }
        }
        let next_rev = latest + 1;
        let brief_dir = proj_dir.join("state").join("brief");
        fs::create_dir_all(&brief_dir).map_err(|e| AppError::io(e.to_string()))?;
        fs::create_dir_all(proj_dir.join("chapters")).map_err(|e| AppError::io(e.to_string()))?;
        fs::create_dir_all(proj_dir.join("drama")).map_err(|e| AppError::io(e.to_string()))?;

        let now = utc_now_iso();
        let rec = BriefRevisionRecord {
            revision: next_rev,
            brief_hash: brief_sha256(&brief),
            saved_at: now.clone(),
            warnings,
            brief: brief.clone(),
        };
        atomic_write_json(&brief_dir.join(format!("rev_{next_rev:04}.json")), &serde_json::to_value(&rec).unwrap())?;

        let mut meta = existing_meta;
        let project_id = meta["project_id"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(String::from)
            .unwrap_or_else(|| format!("proj-{}", uuid::Uuid::new_v4()));
        let title = if !brief.identity.title.trim().is_empty() {
            brief.identity.title.trim().to_string()
        } else {
            meta["series_title"].as_str().unwrap_or(slug).to_string()
        };
        if let Some(obj) = meta.as_object_mut() {
            obj.insert("schema_version".into(), json!("2.1"));
            obj.insert("project_id".into(), json!(project_id));
            obj.insert("slug".into(), json!(slug));
            obj.insert("series_title".into(), json!(title));
            obj.insert("project_mode".into(), json!(brief.identity.project_mode));
            obj.insert("story_type".into(), json!(brief.identity.story_type));
            obj.insert("delivery_kind".into(), json!(brief.duration_budget.delivery_kind));
            obj.insert("current_brief_rev".into(), json!(next_rev));
            obj.insert("episode_idea".into(), json!(brief.summary_prompt.trim()));
            obj.insert("target_duration_sec".into(), json!(brief.duration_budget.delivery_target_sec));
            if let Some(ip_id) = &brief.identity.primary_ip_id {
                obj.insert("ip_id".into(), json!(ip_id));
            }
            if let Some(ip_name) = &brief.identity.primary_ip_name {
                obj.insert("ip_name".into(), json!(ip_name));
            }
            obj.insert("co_ip_ids".into(), json!(brief.identity.co_ip_ids));
            obj.entry("workflow_state".to_string()).or_insert_with(|| json!("draft"));
            obj.entry("created_at".to_string()).or_insert_with(|| json!(now.clone()));
            obj.insert("updated_at".into(), json!(now));
        }
        atomic_write_json(&proj_dir.join("project.json"), &meta)?;
        Ok(rec)
    })
}

/// 将一次性品牌 Logo / SKU / 证明材料安全存入项目内 `state/campaign_assets/`（严禁写入全局 IP 库）。
pub fn save_campaign_asset(
    workspace_root: &Path,
    slug: &str,
    kind: &str,
    label: &str,
    file_name: &str,
    base64_data: &str,
) -> AppResult<CampaignAssetRef> {
    if !matches!(kind, "brand_logo" | "product_sku" | "legal_proof" | "reference") {
        return Err(AppError::invalid(format!("不支持的活动素材类别：{kind}")));
    }
    let clean_b64 = base64_data.split(',').next_back().unwrap_or(base64_data).trim();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(clean_b64)
        .map_err(|_| AppError::invalid("素材 Base64 编码无效"))?;
    if bytes.is_empty() || bytes.len() > MAX_CAMPAIGN_ASSET_BYTES {
        return Err(AppError::invalid("素材文件为空或超过 16 MB 上限"));
    }
    let ext = Path::new(file_name)
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .filter(|e| matches!(e.as_str(), "png" | "jpg" | "jpeg" | "webp" | "svg" | "pdf" | "txt"))
        .ok_or_else(|| AppError::invalid("仅支持 PNG / JPG / WEBP / SVG / PDF / TXT 素材"))?;
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    let dir = proj_dir.join("state").join("campaign_assets");
    fs::create_dir_all(&dir).map_err(|e| AppError::io(e.to_string()))?;
    if fs::symlink_metadata(&dir).map_err(|e| AppError::io(e.to_string()))?.file_type().is_symlink() {
        return Err(AppError::invalid("非法素材目录"));
    }
    let digest = format!("{:x}", Sha256::digest(&bytes));
    let asset_id = format!("ca-{}", &digest[..12]);
    let stored_name = format!("{kind}_{asset_id}.{ext}");
    let target = dir.join(&stored_name);
    fs::write(&target, &bytes).map_err(|e| AppError::io(e.to_string()))?;
    Ok(CampaignAssetRef {
        asset_id,
        kind: kind.into(),
        label: if label.trim().is_empty() { stored_name.clone() } else { label.trim().to_string() },
        rel_path: format!("state/campaign_assets/{stored_name}"),
        sha256: digest,
        project_only: true,
    })
}

impl super::DurationBudget {
    /// 仅把编剧负责的主体预算传给分镜，不要求故事单独填满含其它交付内容的成片。
    pub(super) fn script_length(&self) -> Option<crate::novel::cut_length::CutLength> {
        use crate::novel::cut_length::{CutLength, DurationMode};
        if self.delivery_kind == "copy_only" { return None; }
        let story = self.story_budget_sec;
        let seconds = if story > 0 {story} else {self.delivery_target_sec};
        let mode = if story > 0 && story != self.delivery_target_sec {
            DurationMode::Ceiling
        } else {
            self.duration_mode.unwrap_or_default()
        };
        (seconds > 0).then_some(CutLength {seconds, mode})
    }
}
