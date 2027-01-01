//! 音效仅选用户本地库的普通文件。模型只看名称、类型与清单时长，路径和声音数据不出本机。
use super::*;
use crate::{
    audiobook::sfx_matcher::{scan_foley_sfx_library, SfxEntry},
    security::audio_config::resolve_audio_creds,
};

pub(crate) fn current_library(root: &Path) -> Vec<SfxEntry> {
    let base = resolve_audio_creds(root).sfx_library_dir;
    let Ok(safe) = base.canonicalize() else {
        return vec![];
    };
    scan_foley_sfx_library(root, &base)
        .into_iter()
        .filter(|s| {
            !s.name.trim().is_empty()
                && s.path
                    .symlink_metadata()
                    .is_ok_and(|m| m.is_file() && m.len() > 0)
                && s.path.canonicalize().is_ok_and(|p| p.starts_with(&safe))
                && s.path
                    .extension()
                    .and_then(|x| x.to_str())
                    .is_some_and(|x| {
                        matches!(
                            x.to_lowercase().as_str(),
                            "wav" | "mp3" | "m4a" | "flac" | "ogg"
                        )
                    })
        })
        .collect()
}

pub(crate) fn unique_entry<'a>(lib: &'a [SfxEntry], name: &str) -> Option<&'a SfxEntry> {
    let mut matches = lib.iter().filter(|e| e.name == name);
    let item = matches.next()?;
    matches.next().is_none().then_some(item)
}

pub(super) fn catalog(root: &Path, lib: &[SfxEntry], body: &str) -> Value {
    if lib.is_empty() {
        return json!([]);
    }
    let dir = resolve_audio_creds(root).sfx_library_dir;
    let doc = crate::novel::storage::read_json_opt(&dir.join("manifest.json")).unwrap_or_default();
    let known = doc["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|i| Some((i["file"].as_str()?, i["durationSec"].as_f64()?)))
        .collect::<std::collections::HashMap<_, _>>();
    let mut seen = std::collections::HashMap::new();
    for e in lib {
        *seen.entry(&e.name).or_insert(0) += 1;
    }
    let mut offered: Vec<_> = lib.iter().filter(|e| seen[&e.name] == 1).collect();
    // 小库全发可用名称；大库按稿件与本机触发词召回，防止目录末尾的素材永远没有机会。
    if offered.len() > 180 {
        let lower = body.to_lowercase();
        offered.sort_by_cached_key(|e| {
            let hit = e
                .triggers
                .iter()
                .chain([&e.name])
                .map(|s| s.trim().to_lowercase())
                .filter(|term| !term.is_empty() && lower.contains(term))
                .map(|term| term.chars().count())
                .max()
                .unwrap_or(0);
            std::cmp::Reverse(hit)
        });
        offered.truncate(180);
    }
    Value::Array(
        offered
            .into_iter()
            .map(|e| json!([e.name, e.kind, known.get(e.rel.as_str())]))
            .collect(),
    )
}

/// 有对应名称还不够。优先尊重本机清单的触发词，其次只接受有物体和动作两重证据的等价写法。
pub(crate) fn evidenced(entry: &SfxEntry, anchor: &str) -> bool {
    let s = anchor.trim().to_lowercase();
    let has = |terms: &[&str]| terms.iter().any(|t| s.contains(t));
    if s.is_empty()
        || has(&[
            "没响",
            "没有响",
            "不响",
            "无声",
            "静默",
            "听不见",
            "无音效",
            "一声不响",
            "no sfx",
            "silent",
            "no sound",
            "without sound",
        ])
    {
        return false;
    }
    if entry.name.contains("写字")
        && has(&[
            "电子", "在线", "平板", "触屏", "键盘", "网页", "手机", "digital", "online", "tablet",
        ])
    {
        return false;
    }
    if entry
        .triggers
        .iter()
        .chain([&entry.name])
        .any(|w| !w.trim().is_empty() && s.contains(&w.trim().to_lowercase()))
    {
        return true;
    }
    // 仅当库里也写明了对应来源，才把动宾分隔和同义动作视为匹配。
    let source =
        |tag: &str| entry.name.contains(tag) || entry.triggers.iter().any(|w| w.contains(tag));
    let verbs: &[(&str, &[&str], &[&str])] = &[
        (
            "摩擦",
            &[
                "布料", "衣角", "衣料", "衣摆", "衣襟", "衣服", "外套", "衣兜", "袖口", "衣领",
                "衣袖", "披风", "衬衫", "裤兜", "sleeve", "cloth", "coat", "fabric",
            ],
            &[
                "蹭",
                "擦",
                "窸窣",
                "摩挲",
                "rustl",
                "掖",
                "塞",
                "扯",
                "抻",
                "披上",
                "脱下",
                "掸",
                "tuck",
                "shrug off",
                "adjust",
            ],
        ),
        (
            "卷帘",
            &["卷帘", "卷门", "shutter"],
            &[
                "卷起", "拉下", "放下", "落地", "拉开", "升起", "落下", "roll",
            ],
        ),
        (
            "开灯",
            &["灯", "light"],
            &["点亮", "亮起", "灭", "关掉", "熄", "switch"],
        ),
        (
            "拍桌",
            &["桌", "木板", "木头", "wood"],
            &["拍", "撞", "砸", "敲", "磕", "捶", "knock", "thump"],
        ),
        (
            "写字",
            &[
                "纸",
                "笔尖",
                "表格",
                "张表",
                "登记表",
                "申请表",
                "报名表",
                "本子",
                "卡片",
                "册子",
                "信封",
                "纸条",
                "单据",
                "form",
                "paper",
                "notebook",
            ],
            &[
                "落笔", "签名", "署名", "填", "写下", "手写", "fill in", "scribbl", "writ", "sign ",
            ],
        ),
        ("翻页", &["纸", "书", "页", "page"], &["翻", "turn"]),
        (
            "撕纸",
            &["纸", "胶带", "paper", "tape"],
            &["撕", "tear", "rip"],
        ),
        (
            "震动",
            &["手机", "电话", "phone"],
            &["震", "振", "嗡", "vibrat"],
        ),
        ("拍翅", &["鸟", "翅", "wing"], &["扇", "扑", "振", "flap"]),
    ];
    verbs
        .iter()
        .any(|(tag, object, verb)| source(tag) && has(object) && has(verb))
}
