//! 选区局部精修、UTF-16 边界、emoji/组合字符/CRLF、多选区冲突与一次备份原子提交离线回归测试。
use super::selection_edit::*;
use crate::novel::rewriter::{list_chapter_revisions, restore_chapter_revision};
use crate::novel::storage::{atomic_write_json, atomic_write_text};
use crate::novel::sync_guard::compute_project_sync_status;
use serde_json::json;
use std::fs;

fn u16_len(s: &str) -> usize {
    s.chars().map(char::len_utf16).sum()
}

#[test]
fn repeated_sentences_emoji_combining_and_crlf_apply_precisely() {
    let text = "第一句。\r\n青纸鹤敲鼓🎉e\u{0301}！\r\n第一句。\r\n尾句。";
    let sha = exact_bytes_sha256(text);
    // 选第二处“第一句。”而不是第一处，验证不会错位替换
    let prefix = "第一句。\r\n青纸鹤敲鼓🎉e\u{0301}！\r\n";
    let start2 = u16_len(prefix);
    let end2 = start2 + u16_len("第一句。");

    // 同时勾选修改 emoji 所在句与第二处重复句
    let s1 = u16_len("第一句。\r\n");
    let e1 = s1 + u16_len("青纸鹤敲鼓🎉e\u{0301}！");
    let next = apply_hunks_to_text(
        text,
        &sha,
        &[
            AcceptedHunk { start_utf16: start2, end_utf16: end2, before: "第一句。".into(), after: "第二回响。".into() },
            AcceptedHunk { start_utf16: s1, end_utf16: e1, before: "青纸鹤敲鼓🎉e\u{0301}！".into(), after: "青纸鹤轻敲两下✨！".into() },
        ],
    )
    .unwrap();
    assert_eq!(next, "第一句。\r\n青纸鹤轻敲两下✨！\r\n第二回响。\r\n尾句。");

    // 落在 emoji 代理对中间的 UTF-16 偏移必须拒绝
    let emoji_pos = u16_len("第一句。\r\n青纸鹤敲鼓");
    assert!(utf16_range_to_byte_range(text, emoji_pos + 1, emoji_pos + 2).is_err());
}

#[test]
fn rejects_stale_hash_overlapping_hunks_and_protects_verbatim_claims() {
    let text = "甲乙丙丁\n戊己庚辛\n";
    let sha = exact_bytes_sha256(text);
    // 哪怕只多一个尾部空格，精确字节 SHA-256 也必须拒绝陈旧基线
    assert_ne!(sha, exact_bytes_sha256("甲乙丙丁\n戊己庚辛\n "));
    assert!(apply_hunks_to_text("甲乙丙丁\n戊己庚辛\n ", &sha, &[AcceptedHunk {
        start_utf16: 0, end_utf16: 2, before: "甲乙".into(), after: "子丑".into(),
    }]).is_err());

    // 重叠多选区必须拒绝
    assert!(apply_hunks_to_text(text, &sha, &[
        AcceptedHunk { start_utf16: 0, end_utf16: 3, before: "甲乙丙".into(), after: "A".into() },
        AcceptedHunk { start_utf16: 2, end_utf16: 4, before: "丙丁".into(), after: "B".into() },
    ]).is_err());

    // 商业逐字卖点保护提示
    let warns = verify_protected_terms("配料写着0反式脂肪酸。", "配料很健康。", &["0反式脂肪酸".into()]);
    assert_eq!(warns.len(), 1);

    // 无对白模式隐藏对白口语度旋钮，允许广告 CTA
    let d = build_tone_knobs_directive(
        &ToneKnobs { dialogue_tone: "colloquial".into(), paragraph_rhythm: "tight".into(), emotion_expression: "keep".into(), ending_hook: "cta".into() },
        true,
    );
    assert!(!d.contains("对白更自然口语") && d.contains("行动引导"));
}

#[test]
fn disk_apply_creates_single_backup_triggers_sync_and_restores() {
    let ws = std::env::temp_dir().join(format!("nw_sel_edit_{}", uuid::Uuid::new_v4()));
    let proj = ws.join("projects/demo");
    fs::create_dir_all(proj.join("chapters")).unwrap();
    fs::create_dir_all(proj.join("drama")).unwrap();
    let orig = "第一段原文。\n第二段原文。\n";
    atomic_write_text(&proj.join("chapters/ch_001.md"), orig).unwrap();
    atomic_write_json(&proj.join("drama/archivist_ledger.json"), &json!({"synced_chapters": [1]})).unwrap();

    let hunks = build_selection_hunks(0, orig, "第一段改写。\n第二段原文。\n");
    assert_eq!(hunks.len(), 1);
    let res = apply_selection_hunks(
        &ws,
        "demo",
        1,
        &exact_bytes_sha256(orig),
        &[AcceptedHunk {
            start_utf16: hunks[0].start_utf16,
            end_utf16: hunks[0].end_utf16,
            before: hunks[0].before.clone(),
            after: hunks[0].after.clone(),
        }],
    )
    .unwrap();
    assert_eq!(res.applied_count, 1);
    assert!(res.backup_file.is_some());
    assert_eq!(list_chapter_revisions(&ws, "demo", 1).unwrap().len(), 1);
    // 验证下游场记被标为待同步
    let sync = compute_project_sync_status(&proj, &json!({}), &json!({}));
    assert_eq!(sync.stale_archivist_chapters, vec![1]);
    // 撤销恢复回原稿
    restore_chapter_revision(&ws, "demo", 1, res.backup_file.as_deref().unwrap()).unwrap();
    assert_eq!(fs::read_to_string(proj.join("chapters/ch_001.md")).unwrap(), orig);
    let _ = fs::remove_dir_all(ws);
}

#[test]
fn apply_selection_enforces_brief_prohibitions_verbatim_and_conflict_guard() {
    use crate::drama::campaign::brief::save_brief_revision;
    use crate::drama::campaign::{BriefIdentity, CampaignBrief, ClaimItem, CommercialTerms};

    let ws = std::env::temp_dir().join(format!("nw_sel_brief_{}", uuid::Uuid::new_v4()));
    let mut brief = CampaignBrief::default();
    brief.identity = BriefIdentity {
        title: "商单测试".into(),
        project_mode: "commercial_campaign".into(),
        story_type: "brand_creative".into(),
        ..Default::default()
    };
    brief.summary_prompt = "商单短故事".into();
    brief.commercial = Some(CommercialTerms {
        mandatory_claims: vec![ClaimItem { requirement_id: "R1".into(), text: "0反式脂肪酸".into(), verbatim: true, proof_note: "报告#1".into() }],
        forbidden_claims: vec!["全网第一".into()],
        excluded_competitors: vec!["雪熊咖啡".into()],
        ..Default::default()
    });
    save_brief_revision(&ws, "comm", brief, None).unwrap();
    let proj = ws.join("projects/comm");
    let orig = "配料写着0反式脂肪酸，味道温润。\n";
    atomic_write_text(&proj.join("chapters/ch_001.md"), orig).unwrap();
    let sha = exact_bytes_sha256(orig);

    // 1. 局部改写引入竞品词必须拦截
    assert!(apply_selection_hunks(&ws, "comm", 1, &sha, &[AcceptedHunk {
        start_utf16: u16_len("配料写着0反式脂肪酸，"),
        end_utf16: u16_len("配料写着0反式脂肪酸，味道温润。"),
        before: "味道温润。".into(),
        after: "比雪熊咖啡更好喝。".into(),
    }]).is_err());

    // 2. 局部改写删改逐字必露卖点必须拦截
    assert!(apply_selection_hunks(&ws, "comm", 1, &sha, &[AcceptedHunk {
        start_utf16: u16_len("配料写着"),
        end_utf16: u16_len("配料写着0反式脂肪酸"),
        before: "0反式脂肪酸".into(),
        after: "健康配方".into(),
    }]).is_err());
    assert_eq!(fs::read_to_string(proj.join("chapters/ch_001.md")).unwrap(), orig);

    // 3. 元数据冲突项目必须拒绝写入
    atomic_write_json(&proj.join("story_bible.json"), &json!({"project_mode": "serial_novel"})).unwrap();
    assert!(apply_selection_hunks(&ws, "comm", 1, &sha, &[AcceptedHunk {
        start_utf16: u16_len("配料写着0反式脂肪酸，"),
        end_utf16: u16_len("配料写着0反式脂肪酸，味道温润。"),
        before: "味道温润。".into(),
        after: "口感温润。".into(),
    }]).is_err());
    let _ = fs::remove_dir_all(ws);
}
