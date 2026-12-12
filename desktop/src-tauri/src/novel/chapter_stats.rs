//! 只给书架和目录使用的可丢弃统计。导出、编辑、正文预载始终读取真实内容。
use super::auditor::scan_readability_for_lang;
use super::chapter_index::fallback_synopsis_from_text;
use crate::display_cache::DisplayCache;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{path::Path, sync::LazyLock};

#[derive(Clone)]
pub(super) struct Stats {
    pub count: usize,
    pub fallback: (String, String),
    pub clean: Option<bool>,
}

pub(super) struct Analysis<'a> {
    bible: &'a Value,
    language: &'a str,
    key: [u8; 32],
}

impl<'a> Analysis<'a> {
    pub fn new(bible: &'a Value, language: &'a str) -> Self {
        let mut hash = Sha256::new();
        serde_json::to_writer(&mut hash, &(language, bible)).expect("JSON value");
        Self {
            bible,
            language,
            key: hash.finalize().into(),
        }
    }
}

pub(super) fn summarize(text: &str, words: bool, check: Option<(&Analysis, bool)>) -> Stats {
    Stats {
        count: if words {
            text.split_whitespace().count()
        } else {
            text.chars().filter(|c| !c.is_whitespace()).count()
        },
        fallback: fallback_synopsis_from_text(text),
        clean: check.map(|(a, first)| {
            scan_readability_for_lang(text, a.bible, first, a.language).all_clean
        }),
    }
}

#[derive(Clone)]
struct Record {
    words: bool,
    analysis: Option<[u8; 32]>,
    stats: Stats,
}

static CACHE: LazyLock<DisplayCache<Record>> = LazyLock::new(|| DisplayCache::new(8192));

pub(super) fn display(dir: &Path, n: u32, words: bool, analysis: Option<&Analysis>) -> Stats {
    let path = dir.join("chapters").join(format!("ch_{n:03}.md"));
    let check = analysis.map(|a| (a, n == 1));
    let key = analysis.map(|a| a.key);
    CACHE
        .get(
            path,
            |row| row.words == words && (key.is_none() || key == row.analysis),
            |text| {
                Some(Record {
                    words,
                    analysis: key,
                    stats: summarize(text, words, check),
                })
            },
        )
        .map(|r| r.stats)
        .unwrap_or_else(|| summarize("", words, check))
}
