//! 活动提案核查、实时授权校验与四层发布前检查（区分内部审阅导出、对外交付导出与正式发布）。
//!
//! 关键不变量：
//! 1. 必露卖点按交付形态严格限定作用域：`copy_only` 只查 `promo_copy`，`short_story_and_copy` 只查 `story_draft`；
//! 2. 授权校验实时检查 `revoked`、`channel_authorized`、`valid_until`（按当前 UTC 日期）及资产对应的肖像/声纹授权；
//! 3. 批准记录必须具备 `batch_id` 与冻结快照摘要，且冻结文件内容须与批准摘要字节一致。

use chrono::{NaiveDate, Utc};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;

use super::brief::validate_brief;
use super::{BriefRevisionRecord, CampaignBrief, CampaignCheckReport, PitchApproval, PitchCandidate};

/// 获取当前 UTC 日期字符串（`YYYY-MM-DD`）。
pub fn today_utc_ymd() -> String {
    Utc::now().format("%Y-%m-%d").to_string()
}

/// 校验交付形态对应的核心正文是否非空（草稿可留空，但批准与交付前强制阻断）。
pub fn check_pitch_non_empty(pitch: &PitchCandidate, delivery_kind: &str) -> Option<String> {
    if delivery_kind == "copy_only" {
        if pitch.promo_copy.trim().is_empty() {
            return Some("纯文案交付（copy_only）要求宣发文案 promoCopy 不能为空".into());
        }
    } else if pitch.story_draft.trim().is_empty() {
        return Some("短故事交付要求故事正文 storyDraft 不能为空".into());
    }
    None
}

/// 对正文与宣发文案执行确定性硬约束与风险提示核查（不替代人工法务判断）。
pub fn check_content_against_brief(
    working_title: &str,
    story_draft: &str,
    promo_copy: &str,
    estimated_sec: u32,
    brief: &CampaignBrief,
) -> (Vec<String>, Vec<String>) {
    let mut hard = Vec::new();
    let mut warn = Vec::new();
    let is_copy_only = brief.duration_budget.delivery_kind == "copy_only";
    let primary_body = if is_copy_only { promo_copy } else { story_draft };
    let all_text = format!("{working_title}\n{story_draft}\n{promo_copy}");

    if brief.sound.no_dialogue && !is_copy_only {
        let has_quotes = story_draft.contains('“') || story_draft.contains('「') || story_draft.contains('"');
        if has_quotes {
            warn.push("Brief 要求无对白，但正文中出现引号语句，请确认非角色出声台词（允许自然环境声）".into());
        }
    }
    if brief.sound.no_character_voice && !is_copy_only {
        let vocal_cues = ["笑道", "笑声", "鸣叫", "喊道", "欢呼", "哼唱", "开口说"];
        if let Some(hit) = vocal_cues.iter().find(|k| story_draft.contains(*k)) {
            warn.push(format!("Brief 要求无角色发声，正文含发声描写「{hit}」，若需全静音请核改"));
        }
    }
    if brief.duration_budget.story_budget_sec > 0
        && estimated_sec > brief.duration_budget.story_budget_sec + 5
    {
        warn.push(format!(
            "提案预计 {estimated_sec} 秒，超出故事预算 {} 秒",
            brief.duration_budget.story_budget_sec
        ));
    }
    if let Some(comm) = &brief.commercial {
        for bad in &comm.forbidden_claims {
            let b = bad.trim();
            if !b.is_empty() && all_text.contains(b) {
                hard.push(format!("命中客户禁止宣称/违禁词：「{b}」"));
            }
        }
        for comp in &comm.excluded_competitors {
            let c = comp.trim();
            if !c.is_empty() && all_text.contains(c) {
                hard.push(format!("命中竞品排他禁用词：「{c}」"));
            }
        }
        for claim in &comm.mandatory_claims {
            let txt = claim.text.trim();
            if claim.verbatim && !txt.is_empty() && !primary_body.contains(txt) {
                let target_label = if is_copy_only { "宣发文案 promoCopy" } else { "主故事正文 storyDraft" };
                hard.push(format!(
                    "缺少逐字必露卖点 {}（须出现在{target_label}中）：「{txt}」",
                    claim.requirement_id
                ));
            }
        }
    }
    (hard, warn)
}

/// 对单份候选提案执行确定性规则核查（便捷封装）。
pub fn check_pitch_against_brief(pitch: &PitchCandidate, brief: &CampaignBrief) -> (Vec<String>, Vec<String>) {
    check_content_against_brief(
        &pitch.working_title,
        &pitch.story_draft,
        &pitch.promo_copy,
        pitch.estimated_sec,
        brief,
    )
}

/// 实时校验班底授权状态（区分纯文案 vs 含视觉/声音资产的对外交付）。
pub fn check_rights_live(
    brief: &CampaignBrief,
    needs_visual: bool,
    needs_voice: bool,
    today_ymd: &str,
) -> (Vec<String>, Vec<String>) {
    let mut hard = Vec::new();
    let mut warn = Vec::new();
    let today = NaiveDate::parse_from_str(today_ymd, "%Y-%m-%d").ok();

    for cast in &brief.cast_and_rights {
        let name = if cast.role_name.trim().is_empty() { "未命名出演者" } else { cast.role_name.trim() };
        if cast.revoked {
            hard.push(format!("出演者「{name}」授权已撤回，禁止对外交付或发布"));
        }
        if !cast.channel_authorized {
            hard.push(format!("出演者「{name}」未获当前投放渠道授权（channelAuthorized=false），禁止对外交付或发布"));
        }
        if let Some(raw_until) = cast.valid_until.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            match (NaiveDate::parse_from_str(raw_until, "%Y-%m-%d"), today) {
                (Ok(until), Some(now)) if until < now => {
                    hard.push(format!("出演者「{name}」授权已于 {raw_until} 过期（当前日期 {today_ymd}），禁止对外交付或发布"));
                }
                (Err(_), _) => {
                    hard.push(format!("出演者「{name}」授权截止日期「{raw_until}」格式无效（须为 YYYY-MM-DD）"));
                }
                _ => {}
            }
        }
        if !cast.portrait_authorized && cast.cast_mode != "new_character" {
            if needs_visual {
                hard.push(format!("出演者「{name}」未获肖像/形象使用授权，禁止包含视觉资产的对外交付"));
            } else {
                warn.push(format!("「{name}」尚未确认肖像使用授权（纯文字暂不阻断，配图前需补齐）"));
            }
        }
        if !cast.voice_authorized && !brief.sound.no_dialogue && !brief.sound.no_character_voice {
            if needs_voice {
                hard.push(format!("出演者「{name}」未获声纹使用授权，禁止有声对外交付"));
            } else {
                warn.push(format!("「{name}」尚未确认声纹授权（纯文字暂不阻断，配音前需补齐）"));
            }
        }
    }
    (hard, warn)
}

fn verify_snapshot_file(proj_dir: &Path, rel: &str, expected_sha: &str, label: &str) -> Result<String, String> {
    let bytes = fs::read(proj_dir.join(rel)).map_err(|_| format!("找不到已批准{label}快照：{rel}"))?;
    let actual = format!("{:x}", Sha256::digest(&bytes));
    if actual != expected_sha {
        return Err(format!("已批准{label}文件在批准后被改动（摘要不匹配），需重新复核批准"));
    }
    String::from_utf8(bytes).map_err(|_| format!("已批准{label}文件不是有效 UTF-8 文本"))
}

/// 执行完整四层核查（支持注入测试日期 `today_ymd` 验证授权过期阻断）。
pub fn evaluate_campaign_checks_at(
    proj_dir: &Path,
    latest_brief: Option<&BriefRevisionRecord>,
    selected_pitch: Option<&PitchCandidate>,
    approval: Option<&PitchApproval>,
    today_ymd: &str,
) -> CampaignCheckReport {
    let mut hard_blockers = Vec::new();
    let mut review_warnings = Vec::new();
    let mut ad_disclosure = false;
    let mut ai_label = true;

    let Some(brief_rec) = latest_brief else {
        hard_blockers.push("尚未保存版本化 Brief".into());
        return CampaignCheckReport {
            can_generate: false,
            can_approve: false,
            can_internal_export: false,
            can_release_export: false,
            can_publish: false,
            hard_blockers,
            review_warnings,
            ad_disclosure_required: false,
            ai_label_required: true,
            compliance_note: "产品复核辅助：请先建立结构化 Brief。".into(),
        };
    };

    match validate_brief(&brief_rec.brief) {
        Ok(w) => review_warnings.extend(w),
        Err(e) => hard_blockers.push(e.message),
    }

    if let Some(comm) = &brief_rec.brief.commercial {
        ad_disclosure = comm.require_ad_disclosure || !comm.client_name.trim().is_empty();
        ai_label = comm.require_ai_label;
    }

    let can_generate = hard_blockers.is_empty();

    let mut pitch_blockers = Vec::new();
    if let Some(pitch) = selected_pitch {
        if let Some(empty_err) = check_pitch_non_empty(pitch, &brief_rec.brief.duration_budget.delivery_kind) {
            pitch_blockers.push(empty_err);
        }
        let (h, w) = check_pitch_against_brief(pitch, &brief_rec.brief);
        pitch_blockers.extend(h);
        review_warnings.extend(w);
    }
    let can_approve = can_generate && selected_pitch.is_some() && pitch_blockers.is_empty();

    let mut approval_blockers = Vec::new();
    match approval {
        None => approval_blockers.push("尚无独立批准记录，需先显式批准一份提案".into()),
        Some(ap) => {
            if ap.revoked {
                approval_blockers.push(format!(
                    "当前批准已撤销（{}），禁止导出或对外发布",
                    ap.revoked_reason.as_deref().unwrap_or("已撤销")
                ));
            }
            if ap.brief_rev != brief_rec.revision || ap.brief_hash != brief_rec.brief_hash {
                approval_blockers.push(format!(
                    "Brief 已变更至 rev {}，旧批准（rev {}）已失效，禁止放行",
                    brief_rec.revision, ap.brief_rev
                ));
            }
            let is_copy_only = ap.delivery_kind == "copy_only";
            let has_modern_binding = !ap.batch_id.trim().is_empty()
                && if is_copy_only {
                    ap.promo_copy_sha256.is_some() && ap.promo_copy_snapshot_rel.is_some()
                } else {
                    ap.story_sha256.is_some() && ap.story_snapshot_rel.is_some()
                };
            if !has_modern_binding {
                approval_blockers.push("旧版批准记录缺少批次号或冻结交付摘要，请针对最新 Brief 重新复核批准".into());
            } else {
                if let Err(e) = verify_snapshot_file(proj_dir, &ap.source_rel_path, &ap.source_sha256, "正式来源") {
                    approval_blockers.push(e);
                }
                let frozen_story = match (&ap.story_snapshot_rel, &ap.story_sha256) {
                    (Some(rel), Some(sha)) => match verify_snapshot_file(proj_dir, rel, sha, "故事正文") {
                        Ok(txt) => txt,
                        Err(e) => {
                            approval_blockers.push(e);
                            String::new()
                        }
                    },
                    _ => String::new(),
                };
                let frozen_copy = match (&ap.promo_copy_snapshot_rel, &ap.promo_copy_sha256) {
                    (Some(rel), Some(sha)) => match verify_snapshot_file(proj_dir, rel, sha, "宣发文案") {
                        Ok(txt) => txt,
                        Err(e) => {
                            approval_blockers.push(e);
                            String::new()
                        }
                    },
                    _ => String::new(),
                };
                if (is_copy_only && frozen_copy.trim().is_empty())
                    || (!is_copy_only && frozen_story.trim().is_empty())
                {
                    approval_blockers.push("已批准交付正文为空，禁止导出或发布".into());
                } else {
                    let (fh, fw) = check_content_against_brief(
                        &ap.working_title,
                        &frozen_story,
                        &frozen_copy,
                        0,
                        &brief_rec.brief,
                    );
                    approval_blockers.extend(fh);
                    review_warnings.extend(fw);
                }
            }
            if let Some(pitch) = selected_pitch {
                if pitch.pitch_id == ap.pitch_id
                    && !ap.pitch_content_sha256.is_empty()
                    && !pitch.content_sha256.is_empty()
                    && pitch.content_sha256 != ap.pitch_content_sha256
                {
                    review_warnings.push("候选草稿在批准后有未批准修改；当前导出仍严格使用批准时冻结版本，如需采用新修改请重新批准".into());
                }
            }
        }
    }

    let can_internal_export = can_generate && approval_blockers.is_empty();
    let (rights_blockers, rights_warnings) = check_rights_live(&brief_rec.brief, false, false, today_ymd);
    review_warnings.extend(rights_warnings);
    let can_release_export = can_internal_export && rights_blockers.is_empty();
    let can_publish = can_release_export;

    hard_blockers.extend(pitch_blockers);
    hard_blockers.extend(approval_blockers);
    hard_blockers.extend(rights_blockers);

    CampaignCheckReport {
        can_generate,
        can_approve,
        can_internal_export,
        can_release_export,
        can_publish,
        hard_blockers,
        review_warnings,
        ad_disclosure_required: ad_disclosure,
        ai_label_required: ai_label,
        compliance_note: "说明：广告可识别性与 AI 生成合成内容标识为两项独立产品复核提示，具体商单仍须由发布责任人按适用法规与平台规则最终确认。".into(),
    }
}

/// 按当前系统 UTC 日期执行四层核查。
pub fn evaluate_campaign_checks(
    proj_dir: &Path,
    latest_brief: Option<&BriefRevisionRecord>,
    selected_pitch: Option<&PitchCandidate>,
    approval: Option<&PitchApproval>,
) -> CampaignCheckReport {
    evaluate_campaign_checks_at(proj_dir, latest_brief, selected_pitch, approval, &today_utc_ymd())
}
