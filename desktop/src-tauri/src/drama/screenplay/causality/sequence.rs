//! 用已锁分镜和原文核对动作先后与跨镜延迟。时间窗只表示可能范围，不把镜头起点当动作起点。
use super::*;
use crate::drama::screenplay::{adaptation::setups, VERSION_V2};

static DELAY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"(?i)(?:^|[。！？；，,、\s])(?P<lead>又?过了?|等了?|隔了?|after\s+)?(?P<n>\d+(?:\.\d+)?|半|[一二两三四五六七八九十]|one|two|three)\s*(?P<unit>毫秒|秒|seconds?|ms\b)(?P<suffix>之?后|才|过去|[，,]|\s+later\b|[.。]|$)"
).unwrap()
});
static ORDER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"(?i)已经[^。！？]{1,34}才|先[^。！？]{1,32}(?:然后|再|才)|之后才|随后才|\bonly after\b|\bnot until\b"
).unwrap()
});
static SYNC: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)同步|同时|\bin (?:exact |perfect )?sync\b|\bsimultaneously\b|\bat the same time\b",
    )
    .unwrap()
});

fn delay(src: &str) -> Option<u64> {
    let hit = DELAY.captures(src)?;
    if hit.name("lead").is_none() && matches!(&hit["suffix"], "" | "，" | "," | "." | "。") {
        return None;
    }
    let n = match &hit["n"] {
        "半" => 0.5,
        "一" | "one" => 1.,
        "二" | "两" | "two" => 2.,
        "三" | "three" => 3.,
        "十" => 10.,
        s => ["四", "五", "六", "七", "八", "九"]
            .iter()
            .position(|c| *c == s)
            .map(|i| (i + 4) as f64)
            .or_else(|| s.parse().ok())?,
    };
    let raw = hit["unit"].to_lowercase();
    let ms = if raw.contains("毫秒") || raw.contains("ms") {
        n
    } else {
        n * 1000.
    };
    (ms.is_finite() && ms >= 1.).then_some(ms.round() as u64)
}

struct Shot<'a> {
    task: usize,
    index: usize,
    start: u64,
    end: u64,
    body: &'a str,
    shot: &'a Value,
}

impl Shot<'_> {
    fn label(&self) -> String {
        format!("T{:02}镜{}", self.task + 1, self.index + 1)
    }

    fn covers(&self, id: usize) -> bool {
        self.shot["beat_ids"]
            .as_array()
            .is_some_and(|ids| ids.iter().any(|v| v == &id))
    }
}

// 采用实际使用的动作正文，忽略说明、对白、音乐和未采纳提案。
fn shots(tasks: &[Value]) -> Option<Vec<Shot<'_>>> {
    let mut rows = vec![];
    let mut base = 0u64;
    for (task, b) in tasks.iter().enumerate() {
        let list = b["camera_shots"].as_array()?;
        let text = b["prompt"]
            .as_str()
            .and_then(|p| p.split_once("detailed_description:"))
            .and_then(|(_, tail)| tail.split_once("overall_soundscape:"))
            .map(|(body, _)| body)
            .unwrap_or("");
        let mut offset = 0;
        for (index, shot) in list.iter().enumerate() {
            let local = shot["start_ms"].as_u64()?;
            if local != offset {
                return None;
            }
            let start = base.checked_add(local)?;
            offset = local.checked_add(shot["duration_ms"].as_u64()?)?;
            let body = text
                .split_once(&header(index, shot))
                .map(|(_, tail)| tail.split("[Shot ").next().unwrap_or(""))
                .unwrap_or("");
            rows.push(Shot {
                task,
                index,
                start,
                end: base.checked_add(offset)?,
                body,
                shot,
            });
        }
        // 按剪辑长度连续计时，不使用生成器补齐的尾部。
        if let Some(target) = b["target_duration_sec"].as_f64() {
            if (target * 1000.).round() as u64 != offset {
                return None;
            }
        }
        base = base.checked_add(offset)?;
    }
    Some(rows)
}

fn affirmative_sync(body: &str) -> bool {
    static SPEECH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<d>.*?</d>").unwrap());
    let plain = SPEECH.replace_all(body, " ");
    SYNC.find_iter(&plain).any(|m| {
        let prefix = plain[..m.start()].trim_end().to_lowercase();
        ![
            "不",
            "并非",
            "没有",
            "未",
            "避免",
            "禁止",
            "非",
            "not",
            "never",
            "no longer",
            "out of",
            "without",
        ]
        .iter()
        .any(|neg| prefix.ends_with(neg))
    })
}

fn span(a: &Shot<'_>, b: &Shot<'_>, tasks: &[Value]) -> Option<(u64, u64)> {
    if a.start > b.start
        || tasks[a.task..=b.task]
            .iter()
            .any(|t| t["narrative_time"] != "sequential")
    {
        return None;
    }
    Some((b.start.saturating_sub(a.end), b.end - a.start))
}

fn unique<'a>(rows: &'a [Shot<'a>], id: usize) -> Option<&'a Shot<'a>> {
    let mut hits = rows.iter().filter(|s| s.covers(id));
    let one = hits.next()?;
    hits.next().is_none().then_some(one)
}

// setup_beat 表示铺垫，不一定就是计时起点。多候选分别计算，交给导演确认。
fn inspect(ep: &Value, critic: bool) -> Vec<String> {
    if ep["director_version"] != VERSION_V2 {
        return vec![];
    }
    let tasks = ep["video_15s_blocks"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let Some(rows) = shots(tasks) else {
        return vec![];
    };
    let mut notes = vec![];
    for beat in ep["screenplay"]["beats"].as_array().into_iter().flatten() {
        let Some(id) = beat["beat_id"].as_u64().map(|n| n as usize) else {
            continue;
        };
        let src = beat["source"].as_str().unwrap_or("");
        let parents = setups(beat, id).unwrap_or_default();
        let order = ORDER.is_match(src);
        let wait = delay(src);
        if order && !affirmative_sync(src) {
            for s in rows.iter().filter(|s| s.covers(id)) {
                if affirmative_sync(s.body) {
                    notes.push(format!("{} 拍{id}原文有先后，正文又有同步描写。核对是否同一动作被提前做了一遍，区分并行背景与人物反应。",s.label()));
                }
            }
        }
        let Some(b) = unique(&rows, id) else { continue };
        let mut anchors = vec![];
        let mut outside = vec![];
        // 引文本身已经包含起始动作时，不能将历史铺垫当成计时起点。
        let internal = DELAY
            .find(src)
            .is_some_and(|hit| !src[..hit.start()].trim().is_empty());
        let nonlinear = ["simultaneous", "withhold"].iter().any(|k| {
            beat.get(*k)
                .is_some_and(|v| !v.is_null() && v != false && v != "")
        });
        for parent in parents {
            let Some(a) = unique(&rows, parent) else {
                continue;
            };
            if let Some(ms) = wait {
                if internal || nonlinear {
                    continue;
                }
                if let Some((min, max)) = span(a, b, tasks) {
                    if ms < min || ms > max {
                        outside.push(format!(
                            "拍{parent} {} 至{} 可容{min}–{max}毫秒",
                            a.label(),
                            b.label()
                        ));
                    }
                    anchors.push(format!("拍{parent} {} {}–{}", a.label(), a.start, a.end));
                }
            } else if critic && (order || LINK.is_match(src) || a.task != b.task) {
                anchors.push(format!("拍{parent} {}", a.label()));
            }
        }
        if !outside.is_empty() {
            notes.push(format!("拍{id}原文间隔{}毫秒。若按这些铺垫起算，{}。核实真正的触发动作、插入反应及是否有意变速。",wait.unwrap_or_default(),outside.join("，")));
        }
        if critic && (wait.is_some() || !anchors.is_empty()) {
            let time = wait.map_or(String::new(), |ms| {
                format!("原文{ms}毫秒，成片{}–{}毫秒", b.start, b.end)
            });
            notes.push(format!(
                "{} → 拍{id} {} {time}",
                if anchors.is_empty() {
                    "核实起点".into()
                } else {
                    anchors.join("、")
                },
                b.label()
            ));
        }
    }
    notes
}

/// 锁定分镜之前提醒导演自行排演，不改变剧本和输出结构。
pub(in crate::drama::screenplay) fn rehearsal(doc: &Value, enabled: bool) -> String {
    if !enabled {
        return String::new();
    }
    let mut hints = vec![];
    for b in doc["beats"].as_array().into_iter().flatten() {
        let src = b["source"].as_str().unwrap_or("");
        let id = &b["beat_id"];
        if let Some(ms) = delay(src) {
            hints.push(format!("拍{id}核对原文间隔{ms}毫秒的起止动作"));
        } else if ORDER.is_match(src) || LINK.is_match(src) {
            hints.push(format!("拍{id}核对先后和施受关系"));
        }
    }
    if hints.is_empty() {
        return String::new();
    }
    format!("\n【排演线索】{}。从观众能辨认的触发动作排到回应，沿用前镜的姿态与支点，跨机位的等待只算一次。区分叙事时间与放映时间，声桥、并行或主观变速由你选择。\n",hints.join("、"))
}

#[cfg(test)]
mod tests;

/// 仅在既有终审提供相关镜号。没有额外必填字段或模型轮次。
pub(in crate::drama) fn brief(ep: &Value) -> String {
    if ep["director_version"] != VERSION_V2 {
        return String::new();
    }
    let cues = inspect(ep, true);
    format!("\n【动作与因果回看】按实际声画核对动作起姿、触发、受力或选择、结果与下一镜承接。谁先动，谁看见或听到后才反应？避免提前表演、跨切重复、凭空换手或颠倒主动与被动。原文明示间隔，从触发动作到回应算一次，计入中间反应与跨任务时间。下列是候选铺垫和镜窗，非动作时刻。允许声桥、倒叙、并行、主观变速和留白。只修确有误读的正文，锁定调度若确实无法成立沿用原冲突通道。\n{}\n",cues.join("\n"))
}

/// 只展示仍在采用稿中的具体疑点，不新增阻断或自动重写。
pub(in crate::drama) fn notes(ep: &Value) -> Vec<String> {
    inspect(ep, false)
        .into_iter()
        .map(|n| format!("拍前对时 · {n}"))
        .collect()
}
