//! 按放映顺序读 shows。仅在转写副本标注揭示位置，既不改锁定分镜，也不替作者推断谜底。
use super::super::is_supported_version;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
struct Moment {
    appearances: usize,
    first: Option<(usize, usize)>,
    setup: bool,
    payoff: bool,
    hidden: bool,
}

type Index = BTreeMap<u64, Moment>;

fn map(blocks: &[Value]) -> Index {
    let mut index = Index::new();
    for (t, task) in blocks.iter().enumerate() {
        if !is_supported_version(&task["director_version"]) {
            continue;
        }
        for beat in task["beat_context"].as_array().into_iter().flatten() {
            let Some(n) = beat["beat_id"].as_u64() else {
                continue;
            };
            if beat["withhold"]
                .as_str()
                .is_some_and(|s| !s.trim().is_empty())
            {
                index.entry(n).or_default().hidden = true;
            }
            let parent = &beat["setup_beat"];
            for k in parent
                .as_u64()
                .into_iter()
                .chain(
                    parent
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_u64),
                )
                .filter(|k| *k > 0 && *k < n)
            {
                index.entry(k).or_default().setup = true;
                index.entry(n).or_default().payoff = true;
            }
        }
        for (i, camera) in task["camera_shots"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            let ids = camera["beat_ids"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_u64)
                .collect::<BTreeSet<_>>();
            for n in ids {
                let item = index.entry(n).or_default();
                item.appearances += 1;
                if camera["shows"]
                    .as_array()
                    .is_some_and(|v| v.contains(&json!(n)))
                {
                    item.first.get_or_insert((t + 1, i + 1));
                }
            }
        }
    }
    index
        .retain(|_, m| m.hidden || m.first.is_some() && (m.setup || m.payoff || m.appearances > 1));
    index
}

fn local(index: &Index, item: &mut Value) -> bool {
    let Some(t) = item["block_index"].as_u64() else {
        return false;
    };
    let mut marks = vec![];
    let Some(beats) = item.get_mut("beat_context").and_then(Value::as_array_mut) else {
        return false;
    };
    for beat in beats {
        let Some(n) = beat["beat_id"].as_u64() else {
            continue;
        };
        let Some(m) = index.get(&n) else { continue };
        let mut mark = json!({"beat":n});
        let Some(obj) = beat.as_object_mut() else {
            continue;
        };
        if m.hidden {
            // 隐藏的答案属于终审，不借引文或心理说明把答案塞回视频描述。
            for k in ["withhold", "source", "motive", "source_claim"] {
                obj.remove(k);
            }
            mark["暂缓"] = json!(true);
        }
        match m.first {
            Some((task, _)) if task > t as usize => {
                // 只用本地导演画面和声音槽。跨任务节拍里整段动作、台词或引文可包含后段结果。
                obj.retain(|k, _| matches!(k.as_str(), "beat_id" | "scene" | "pov"));
                mark["未到揭示"] = json!(true);
            }
            Some((task, _)) if task < t as usize => {
                mark["已经交代"] = json!(true);
            }
            Some((_, shot)) => {
                mark["首次可辨镜"] = json!(shot);
                if m.setup {
                    mark["铺垫"] = json!(true);
                }
                if m.payoff {
                    mark["回扣"] = json!(true);
                }
            }
            None => {}
        }
        marks.push(mark);
    }
    if marks.is_empty() {
        return false;
    }
    item["观看顺序"] = json!(marks);
    true
}

/// 由同一份导演稿生成每批的局部提示。全片的未来镜号和内容不附在前批上。
pub(in crate::drama) fn translate(ep: &Value, items: &mut [Value]) -> &'static str {
    let Some(blocks) = ep["video_15s_blocks"].as_array() else {
        return "";
    };
    let index = map(blocks);
    if index.is_empty() {
        return "";
    }
    let mut any = false;
    for item in items {
        if item["block_index"]
            .as_u64()
            .and_then(|t| usize::try_from(t).ok())
            .and_then(|t| t.checked_sub(1))
            .and_then(|i| blocks.get(i))
            .is_some_and(|v| is_supported_version(&v["director_version"]))
        {
            any |= local(&index, item);
        }
    }
    if !any {
        return "";
    }
    "\n观看顺序只供调度。按本任务摄影镜号写观众何时看清、听全，镜内也能靠走位、焦点或声音完成。未到揭示时只演当下，暂缓的答案不点破，已经交代的事不重演。给关键动作或反应留足原定时间，不将分析、拍号、后期配乐写入成片提示。"
}

/// 终审在读完实际声画后，反查首次可辨的位置。只给索引，不把意图当成审片结论。
pub(in crate::drama) fn review(ep: &Value) -> String {
    let Some(blocks) = ep["video_15s_blocks"].as_array() else {
        return String::new();
    };
    let marks: Vec<_> = map(blocks)
        .into_iter()
        .filter_map(|(n, m)| {
            let (task, shot) = m.first?;
            Some(json!([n, task, shot]))
        })
        .collect();
    if marks.is_empty() {
        return String::new();
    }
    format!("\n【分镜计划，拍号/任务/摄影镜号】{}。按已读的实际声画复查先前是否意外揭底、到此能否看清或听完、切出是否抢掉反应。注意参考图与声音也可能先泄露结果。只修有依据的偏差，允许同框、静止、声桥和故意留白。\n",json!(marks))
}

#[cfg(test)]
mod tests;
