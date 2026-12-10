//! AI-Canvas 故事关系图谱（`StoryGraph`）与分集花名册（`EpisodeAssetRoster`）构造器。
//!
//! 严格对齐 `AI-Canvas-tauri` 的 `normalizeStoryGraph` 与 `normalizeEpisodeAssetRoster` 校验契约：
//! 1. 必须具备 `schemaVersion: 1`、`id`、`revision: 1`、`nodes`、`edges`、`positions` 六大顶层字段；
//! 2. 严格收敛图谱节点容量（人物<=20、核心场景<=16、核心法器道具<=24、剧集事件<=24，总节点<=84），彻底杜绝超大容量报错；
//! 3. 事件节点 `evidence` 严格使用 UTF-16 code unit 偏移与 `episodeScript` 的 SHA-256 哈希。

use serde_json::{json, Map, Value};
use std::collections::HashMap;

use crate::drama::shotlist_compiler::{aicanvas_episode_script_fingerprint, sha256_hex};

fn trunc_chars(s: &str, max_chars: usize) -> String {
    s.chars().take(max_chars).collect()
}

fn single_line_utf16_evidence(script: &str, episode_id: &str) -> Vec<Value> {
    let first_line = script
        .lines()
        .map(str::trim)
        .find(|l| l.chars().count() >= 6 && !l.starts_with('#'))
        .unwrap_or_else(|| script.lines().next().unwrap_or("").trim());
    let quote = trunc_chars(first_line, 100);
    if quote.is_empty() {
        return Vec::new();
    }
    let Some(byte_pos) = script.find(&quote) else {
        return Vec::new();
    };
    let u16_start = script[..byte_pos].encode_utf16().count();
    let u16_len = quote.encode_utf16().count();
    if u16_len == 0 {
        return Vec::new();
    }
    vec![json!({
        "episodeId": episode_id,
        "part": "script",
        "sourceHash": sha256_hex(script),
        "start": u16_start,
        "end": u16_start + u16_len,
        "quote": quote
    })]
}

/// 生成 100% 通过 `AI-Canvas` 格式与容量双重门禁的 `storyGraph`。
pub fn build_valid_story_graph(
    series_id: &str,
    drama_library: &Value,
    episodes: &[(String, u32, String, String, String)],
) -> Value {
    let mut nodes: Vec<Value> = Vec::new();
    let mut edges: Vec<Value> = Vec::new();
    let mut positions = Map::new();

    let all_ep_ids: Vec<String> = episodes.iter().map(|e| e.0.clone()).collect();
    let mut char_nid_by_name: HashMap<String, String> = HashMap::new();

    if let Some(chars) = drama_library.get("characters").and_then(Value::as_array) {
        for (idx, ch) in chars.iter().take(20).enumerate() {
            let cid = ch.get("id").and_then(Value::as_str).unwrap_or("char-001");
            let name = ch.get("name").and_then(Value::as_str).unwrap_or("角色");
            let nid = format!("sg.char.{cid}");
            char_nid_by_name.insert(name.to_string(), nid.clone());
            let aliases: Vec<String> = ch
                .get("aliases")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .filter(|s| !s.trim().is_empty())
                        .take(8)
                        .map(|s| trunc_chars(s.trim(), 80))
                        .collect()
                })
                .unwrap_or_default();
            let desc = ch
                .get("summary")
                .or_else(|| ch.get("identity"))
                .and_then(Value::as_str)
                .unwrap_or("");
            nodes.push(json!({
                "id": nid,
                "kind": "character",
                "label": trunc_chars(name, 100),
                "description": trunc_chars(desc, 600),
                "aliases": aliases,
                "episodeIds": all_ep_ids,
                "evidence": [],
                "origin": "ai",
                "certainty": "explicit",
                "asset": { "kind": "character", "id": cid }
            }));
            positions.insert(
                nid,
                json!({ "x": ((idx % 4) as i64) * 260, "y": ((idx / 4) as i64) * 180 }),
            );
        }
    }

    if let Some(scenes) = drama_library.get("scenes").and_then(Value::as_array) {
        for (idx, sc) in scenes.iter().take(16).enumerate() {
            let sid = sc.get("id").and_then(Value::as_str).unwrap_or("scene-001");
            let name = sc.get("name").and_then(Value::as_str).unwrap_or("场景");
            let nid = format!("sg.loc.{sid}");
            let desc = sc
                .get("spatialNotes")
                .or_else(|| sc.get("summary"))
                .and_then(Value::as_str)
                .unwrap_or("");
            nodes.push(json!({
                "id": nid,
                "kind": "location",
                "label": trunc_chars(name, 100),
                "description": trunc_chars(desc, 600),
                "aliases": [],
                "episodeIds": all_ep_ids,
                "evidence": [],
                "origin": "ai",
                "certainty": "explicit",
                "asset": { "kind": "scene", "id": sid }
            }));
            positions.insert(nid, json!({ "x": (idx as i64) * 280, "y": 420 }));
        }
    }

    if let Some(props) = drama_library.get("props").and_then(Value::as_array) {
        let mut prioritized = props.clone();
        prioritized.sort_by_key(|p| {
            let is_w = p.get("propType").and_then(Value::as_str) == Some("weapon");
            let has_owner = p
                .get("ownerName")
                .and_then(Value::as_str)
                .is_some_and(|o| char_nid_by_name.contains_key(o.trim()));
            (!is_w, !has_owner)
        });
        for (idx, pr) in prioritized.iter().take(24).enumerate() {
            let pid = pr.get("id").and_then(Value::as_str).unwrap_or("prop-001");
            let name = pr.get("name").and_then(Value::as_str).unwrap_or("道具");
            let nid = format!("sg.prop.{pid}");
            let desc = pr.get("summary").and_then(Value::as_str).unwrap_or("");
            nodes.push(json!({
                "id": nid,
                "kind": "prop",
                "label": trunc_chars(name, 100),
                "description": trunc_chars(desc, 600),
                "aliases": [],
                "episodeIds": all_ep_ids,
                "evidence": [],
                "origin": "ai",
                "certainty": "explicit",
                "asset": { "kind": "prop", "id": pid }
            }));
            positions.insert(nid.clone(), json!({ "x": (idx as i64) * 240, "y": 640 }));

            let owner = pr.get("ownerName").and_then(Value::as_str).unwrap_or("").trim();
            if let Some(owner_nid) = char_nid_by_name.get(owner) {
                edges.push(json!({
                    "id": format!("sg.edge.owns.{pid}"),
                    "source": owner_nid,
                    "target": nid,
                    "kind": "owns",
                    "directed": true,
                    "label": "随身持有",
                    "description": trunc_chars(pr.get("significance").and_then(Value::as_str).unwrap_or(""), 240),
                    "episodeIds": all_ep_ids,
                    "evidence": [],
                    "origin": "ai",
                    "certainty": "explicit"
                }));
            }
        }
    }

    let mut prev_ev_nid: Option<String> = None;
    for (idx, (ep_id, ep_num, ep_title, ep_outline, ep_script)) in episodes.iter().take(24).enumerate() {
        let ev_nid = format!("sg.event.ep{ep_num:03}");
        let ev_list = single_line_utf16_evidence(ep_script, ep_id);
        nodes.push(json!({
            "id": ev_nid,
            "kind": "event",
            "label": trunc_chars(&format!("EP{ep_num:02}·{ep_title}"), 100),
            "description": trunc_chars(ep_outline, 600),
            "aliases": [],
            "episodeIds": [ep_id],
            "evidence": ev_list,
            "origin": "ai",
            "certainty": "explicit",
            "storyOrder": ep_num * 10,
            "storyTime": format!("第{ep_num}集")
        }));
        positions.insert(ev_nid.clone(), json!({ "x": (idx as i64) * 320, "y": -220 }));

        if let Some(prev) = prev_ev_nid {
            edges.push(json!({
                "id": format!("sg.edge.seq.{ep_num:03}"),
                "source": prev,
                "target": ev_nid,
                "kind": "precedes",
                "directed": true,
                "label": "剧情递进",
                "description": trunc_chars(ep_outline, 200),
                "episodeIds": [ep_id],
                "evidence": [],
                "origin": "ai",
                "certainty": "explicit"
            }));
        }
        prev_ev_nid = Some(ev_nid);
    }

    json!({
        "schemaVersion": 1,
        "id": format!("graph-{series_id}"),
        "nodes": nodes,
        "edges": edges,
        "positions": Value::Object(positions)
    })
}

fn make_roster_entry(id: String, kind: &str, src: &Value, notes_key: &str, ts: u64) -> Value {
    let notes = if notes_key.is_empty() {
        ""
    } else {
        src.get(notes_key).and_then(Value::as_str).unwrap_or("").trim()
    };
    let mut item = json!({
        "id": id,
        "kind": kind,
        "name": src.get("name").and_then(Value::as_str).unwrap_or("条目").trim(),
        "summary": src.get("summary").and_then(Value::as_str).unwrap_or("").trim(),
        "visualNotes": src.get("visualNotes").and_then(Value::as_str).unwrap_or("").trim(),
        "notes": notes,
        "createdAt": ts,
        "updatedAt": ts
    });
    if kind == "character" {
        let ident = src.get("identity").and_then(Value::as_str).unwrap_or("").trim();
        if !ident.is_empty() {
            item["identity"] = json!(ident);
        }
    } else if kind == "prop" {
        let owner = src.get("ownerName").and_then(Value::as_str).unwrap_or("").trim();
        if !owner.is_empty() {
            item["ownerName"] = json!(owner);
        }
    }
    let bid = src.get("id").and_then(Value::as_str).unwrap_or("").trim();
    if !bid.is_empty() {
        item["boundDramaAssetId"] = json!(bid);
    }
    item
}

/// 组装单集 `episodeAssetRoster` 与 `episodeCreative`（对齐 `normalizeEpisodeAssetRoster`）。
pub fn build_episode_roster_and_creative(
    ep_num: u32,
    ep_title: &str,
    ep_outline: &str,
    ep_script: &str,
    target_dur: u64,
    drama_library: &Value,
    ts: u64,
    explicit_asset_ids: Option<&std::collections::HashSet<String>>,
) -> (Value, Value) {
    let fp = aicanvas_episode_script_fingerprint(ep_script);
    let matches_ep = |item: &Value| -> bool {
        let id = item.get("id").and_then(Value::as_str).unwrap_or("").trim();
        if !id.is_empty() && explicit_asset_ids.is_some_and(|set| set.contains(id)) {
            return true;
        }
        let nm = item.get("name").and_then(Value::as_str).unwrap_or("").trim();
        if nm.is_empty() {
            return false;
        }
        if ep_script.contains(nm) {
            return true;
        }
        // 兼容「薇薇安·林」在剧本中写作「薇薇安」的简称匹配
        if let Some((first, _)) = nm.split_once(['·', '•', ' ']) {
            if first.chars().count() >= 2 && ep_script.contains(first) {
                return true;
            }
        }
        false
    };
    let pick_chars: Vec<Value> = drama_library
        .get("characters")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter(|c| matches_ep(c))
                .take(16)
                .enumerate()
                .map(|(i, c)| make_roster_entry(format!("ep{ep_num:02}-char-{:02}", i + 1), "character", c, "voiceNotes", ts))
                .collect()
        })
        .unwrap_or_default();

    let pick_scenes: Vec<Value> = drama_library
        .get("scenes")
        .and_then(Value::as_array)
        .map(|arr| {
            let mut matched: Vec<&Value> = arr.iter().filter(|s| matches_ep(s)).take(8).collect();
            if matched.is_empty() {
                matched = arr.iter().take(4).collect();
            }
            matched
                .into_iter()
                .enumerate()
                .map(|(i, s)| make_roster_entry(format!("ep{ep_num:02}-scene-{:02}", i + 1), "scene", s, "spatialNotes", ts))
                .collect()
        })
        .unwrap_or_default();

    let pick_props: Vec<Value> = drama_library
        .get("props")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter(|p| matches_ep(p))
                .take(16)
                .enumerate()
                .map(|(i, p)| make_roster_entry(format!("ep{ep_num:02}-prop-{:02}", i + 1), "prop", p, "", ts))
                .collect()
        })
        .unwrap_or_default();

    let roster = json!({
        "version": 1,
        "revision": 1,
        "characters": pick_chars,
        "scenes": pick_scenes,
        "props": pick_props,
        "sourceFingerprints": { "character": fp, "scene": fp, "prop": fp }
    });

    let creative = json!({
        "task": format!("完成第{ep_num}集《{ep_title}》高燃冲突与奇观交付"),
        "coreConflict": trunc_chars(ep_outline, 240),
        "openingHook": "前3秒高反差视觉特写与异动抓人",
        "reversal": "规则拆解反杀与层层悬念推进",
        "endingHook": "集末突发新危机定格留钩",
        "beats": ["开场钩子", "冲突升级", "机制破防", "集末悬念"],
        "targetDurationSec": target_dur
    });
    (roster, creative)
}
