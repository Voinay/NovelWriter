//! 同场景多状态参考图字节级防撞校验器 + 时序物理状态兼容性检查器（零 LLM / 生图费用）。
//!
//! 1. `detect_duplicate_scene_state_images`：同母场景的不同状态资产若指向字节完全一致的图片文件，阻断生成；
//! 2. `detect_scene_state_temporal_conflicts`：结合累计世界状态账本（`completed_events` + `environment_damage`）
//!    与 `styled_assets.json` 场景变体描述，拦截两类通用时序错配：
//!    - `premature_post_state`：不可逆破坏/关闭/坍塌尚未发生（或本镜正在发生）却提前引用已完成态变体；
//!    - `stale_pre_state_after_event`：不可逆破坏已完成后，非 `flashback` 镜又退回完好/破坏前状态图。

use regex::Regex;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

fn resolve_locked_scene_image(drama_dir: &Path, asset_id: &str) -> Option<PathBuf> {
    [
        drama_dir.join("reference_images").join(format!("{asset_id}.png")),
        drama_dir.join("reference_images").join(format!("{asset_id}.jpg")),
        drama_dir.join("reference_images").join(format!("{asset_id}.jpeg")),
        drama_dir.join("reference_images").join(format!("{asset_id}.webp")),
        drama_dir.join("renders").join("locked").join(format!("{asset_id}.png")),
        drama_dir.join("assets").join(format!("{asset_id}.png")),
    ]
    .into_iter()
    .find(|p| p.is_file())
}

/// 只检查项目内合法资产名对应的锁图文件是否存在。
pub(super) fn locked(dir: &Path, id: &str) -> bool {
    !id.is_empty() && !id.contains(['/', '\\']) && resolve_locked_scene_image(dir, id).is_some()
}

fn sha256_prefix(path: &Path) -> Option<String> {
    let bytes = fs::read(path).ok()?;
    Some(format!("{:x}", Sha256::digest(&bytes)).chars().take(16).collect())
}

/// 扫描本集全部镜头的场景引用，检测同一母场景的不同状态资产是否指向完全相同的图片文件。
pub fn detect_duplicate_scene_state_images(ep: &Value, drama_dir: &Path) -> Vec<Value> {
    let scene_re = Regex::new(r"@drama\{(scene-\d+(?:__state-\d+)?)").unwrap();
    let mut by_base: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    if let Some(blks) = ep.get("video_15s_blocks").and_then(Value::as_array) {
        for (bi, blk) in blks.iter().enumerate() {
            let label = format!("S{:02}", bi + 1);
            for tok in blk.get("referenced_assets").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
                for caps in scene_re.captures_iter(tok) {
                    let full = caps[1].to_string();
                    let base = full.split("__").next().unwrap_or(&full).to_string();
                    by_base.entry(base).or_default().entry(full).or_insert_with(|| label.clone());
                }
            }
        }
    }
    let mut conflicts = Vec::new();
    for (base, variants) in by_base {
        if variants.len() < 2 { continue; }
        let mut by_hash: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for aid in variants.keys() {
            if let Some(h) = resolve_locked_scene_image(drama_dir, aid).and_then(|p| sha256_prefix(&p)) {
                by_hash.entry(h).or_default().insert(aid.clone());
            }
        }
        for (hash, ids) in by_hash {
            if ids.len() >= 2 {
                conflicts.push(json!({ "base_scene_id": base, "sha256_prefix": hash, "asset_ids": ids.into_iter().collect::<Vec<_>>() }));
            }
        }
    }
    conflicts
}

const IRREVERSIBLE_CATEGORIES: &[(&str, &[&str])] = &[
    ("collapse", &["倾倒", "倾覆", "倒塌", "坍塌", "崩塌", "垮塌", "砸断", "collapse", "collapsed", "toppled"]),
    ("destruction", &["烧毁", "炸毁", "废墟", "焦黑", "焚毁", "destroyed", "burned", "ruins"]),
];

pub(super) fn detect_categories(text: &str) -> BTreeSet<&'static str> {
    // 只有场景对象的封闭才改变场景；不能把便携装备的锁扣当作通道。
    use std::sync::OnceLock;
    static CLOSURE: OnceLock<Regex> = OnceLock::new();
    static SETTLED: OnceLock<Regex> = OnceLock::new();
    static NEGATED: OnceLock<Regex> = OnceLock::new();
    let closure = CLOSURE.get_or_init(|| Regex::new(r"(?:门|闸|通道|道路|路口|走廊|入口|出口|隧道|桥面|车道|大桥|街区|街道|大楼|区域|园区|广场|站台|港口|现场)(?:已被|已经|已|被|仍|完全|彻底|紧紧|全部|正式){0,3}(?:锁死|封闭|封锁|关闭|关上|关严|已关|截断)|封路|封桥|封城|封锁(?:道路|街区|入口|出口|现场|通道)|(?:门|闸)已关|\b(?:gate|door|road|exit|entrance|bridge|street|route|passage|tunnel)\s+(?:(?:is|was|now|has been)\s+)?(?:blocked|sealed|closed|locked)\b|\b(?:blocked|sealed|closed|locked)\s+(?:gate|door|road|exit|entrance|bridge|street|route|passage|tunnel)\b").unwrap());
    let settled = SETTLED.get_or_init(|| Regex::new(r"倒架[^，。；！？\n ]{0,16}(?:落定|已完成|已结束|止动)|(?:桁架|支架|屋架|钢架|楼体|楼板|桥体|桥面|墙体|建筑)(?:已经|已|整体|全部|完全){0,3}(?:坠落|塌落|垮落|倾塌|倒地|落定)|(?:桁架|支架|屋架|钢架|楼体|桥体|墙体|建筑)(?:已经|已)倒(?:[，。；、！？,;.!?\s]|$)").unwrap());
    let negated = NEGATED.get_or_init(|| Regex::new(r"(?:封路|封桥|封城)(?:广播|预告|提示音)|(?:尚未|还未|未曾|未|没有|即将|将要|防止|避免)(?:发生|被|完全|整体)?(?:倾倒|倾覆|倒塌|坍塌|崩塌|垮塌|砸断|倒架|封路|封桥|封城|封锁|烧毁|炸毁|焚毁)|\b(?:not|never|before|prevent)\s+(?:yet\s+)?(?:collapsed?|toppled|destroyed|burned|blocked|closed|sealed)\b").unwrap());
    let lower = text.to_ascii_lowercase();
    // 限定否定范围为具体名词与并列事件，不跨到转折、已发生事实或其他分句。
    static ABSENT: OnceLock<Regex> = OnceLock::new();
    let absent = ABSENT.get_or_init(|| {
        let noun = r"(?:道路|建筑|门|楼体|桥体|桥面|桁架|支架|墙体|屋架|钢架|楼板|通道|路面|街区|大桥|入口|出口|桥梁|车道|隧道|房屋|厂房|屋顶|站台|走廊|墙壁)";
        let event = format!(r"(?:{noun}(?:(?:或|、|以及|和|与|及){noun})*)?(?:倾倒|倾覆|倒塌|坍塌|崩塌|垮塌|砸断|倒架|封路|封桥|封城|封锁|烧毁|炸毁|焚毁|塌落|垮落|倾塌|封闭|关闭|废墟)");
        // “没有已发生的…”是否定整件事。时态必须紧跟否定词，不能越过主语去否定另一件已发生的事。
        let absent_fact = r"(?:没有|无|并无|不存在|未见)(?:任何)?(?:(?:已经|已)?(?:发生过?|出现|完成|造成|形成)的?)?";
        let prefix = format!(r"(?:{absent_fact}|(?:不|未|不要|禁止)预置|(?:尚未|还未|未曾|未|没有|无|即将|将要|防止|避免)(?:发生过?|出现|已完成的|完成的|被|完全|整体)?)");
        Regex::new(&format!(r"{prefix}{event}(?:(?:或|、|以及|和){event})*")).unwrap()
    });
    let without = absent.replace_all(&lower, " ");
    let low = negated.replace_all(&without, " ");
    let mut out = BTreeSet::new();
    for &(cat, terms) in IRREVERSIBLE_CATEGORIES {
        if terms.iter().any(|t| low.contains(t)) {
            out.insert(cat);
        }
    }
    if closure.is_match(&low) { out.insert("closure"); }
    if settled.is_match(&low) { out.insert("collapse"); }
    out
}

fn state_has_post_event_marker(text: &str) -> bool {
    !detect_categories(text).is_empty()
}

/// 逐镜校验场景变体文本状态是否与累计世界状态账本（`completed_events` + `environment_damage`）发生时序冲突。
pub fn detect_scene_state_temporal_conflicts(ep: &Value, styled_assets: &Value) -> Vec<Value> {
    // 入口开闭必须与本镜一致。其他区域的封闭或先前的损坏不能证明门已关。
    let open_gate = Regex::new(r"(?i)(?:门|闸)(?:仍然|仍|还|保持|正|已)?(?:敞开|打开|开启|开着|大开|开(?:[，。；、\s]|$)|未关(?:闭|上)?|尚未关(?:闭|上)?)|\b(?:door|gate)\s+(?:(?:is|was|still|remains|wide)\s+){0,3}open\b").unwrap();
    let closed_gate = Regex::new(r"(?i)(?:门|闸)(?:已被|已经|已|被|仍|完全|彻底|紧紧){0,3}(?:锁死|封闭|封锁|关闭|关上|关严|已关)|\b(?:door|gate)\s+(?:(?:is|was|now|has been)\s+)?(?:blocked|sealed|closed|locked)\b|\b(?:blocked|sealed|closed|locked)\s+(?:gate|door)\b").unwrap();
    let mut variant_desc: HashMap<String, String> = HashMap::new();
    let mut base_has_post_variant: HashMap<String, bool> = HashMap::new();
    for sc in styled_assets.get("scene_sheets").and_then(Value::as_array).into_iter().flatten() {
        let Some(sid) = sc.get("asset_id").and_then(Value::as_str) else { continue };
        for (vi, sv) in sc.get("state_variants").and_then(Value::as_array).into_iter().flatten().enumerate() {
            let vid = sv.get("asset_id").and_then(Value::as_str).filter(|s| !s.is_empty())
                .map(String::from).unwrap_or_else(|| format!("{sid}__state-{:02}", vi + 1));
            let desc = format!(
                "{} {}",
                sv.get("variant_name").and_then(Value::as_str).unwrap_or(""),
                sv.get("state_prompt").and_then(Value::as_str).unwrap_or("")
            );
            if state_has_post_event_marker(&desc) {
                base_has_post_variant.insert(sid.to_string(), true);
            }
            variant_desc.insert(vid, desc);
        }
    }

    let scene_re = Regex::new(r"@drama\{(scene-\d+(?:__state-\d+)?)").unwrap();
    let mut conflicts = Vec::new();
    let mut prior_cats: HashMap<String, BTreeSet<&'static str>> = HashMap::new();
    let intact_terms = ["完好", "正常", "未破坏", "未倒", "未塌", "intact", "undamaged"];

    for (bi, blk) in ep.get("video_15s_blocks").and_then(Value::as_array).into_iter().flatten().enumerate() {
        let label = format!("S{:02}", bi + 1);
        let bkey = blk.get("row_id").and_then(Value::as_str).unwrap_or("").to_string();
        let ntime = blk.get("narrative_time").and_then(Value::as_str).unwrap_or("sequential");
        let entry_blob = format!(
            "{} {}",
            blk.pointer("/entry_state/completed_events").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" ")).unwrap_or_default(),
            blk.pointer("/entry_state/environment_damage").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" ")).unwrap_or_default()
        );
        let entry_cats = detect_categories(&entry_blob);
        let beat_blob = format!(
            "{} {}",
            blk.get("beat_summary").and_then(Value::as_str).unwrap_or(""),
            blk.get("physical_events").and_then(Value::as_array).map(|a| a.iter().filter_map(|e| e.get("description").and_then(Value::as_str)).collect::<Vec<_>>().join(" ")).unwrap_or_default()
        );
        let beat_cats = detect_categories(&beat_blob);

        let mut scene_ids: Vec<String> = Vec::new();
        for tok in blk.get("referenced_assets").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
            for caps in scene_re.captures_iter(tok) {
                let id = caps[1].to_string();
                if !scene_ids.contains(&id) { scene_ids.push(id); }
            }
        }
        let strict = super::screenplay::is_supported_version(&blk["director_version"]);
        if ntime != "flashback" || (strict && !entry_blob.is_empty()) {
            for sid in &scene_ids {
                let base = sid.split("__").next().unwrap_or(sid);
                let established = if ntime=="flashback" { BTreeSet::new() } else {prior_cats.get(base).cloned().unwrap_or_default()};
                let mut all_prior: BTreeSet<&'static str> = established.union(&entry_cats).copied().collect();
                if let Some(vdesc) = variant_desc.get(sid) {
                    let vcats = detect_categories(vdesc);
                    let gate_conflict = open_gate.is_match(&entry_blob) && closed_gate.is_match(vdesc);
                    if gate_conflict { all_prior.remove("closure"); }
                    let premature: Vec<&str> = vcats.iter().filter(|c| !all_prior.contains(*c)).copied().collect();
                    let entry_says_intact = intact_terms.iter().any(|t| entry_blob.contains(t));
                    if !premature.is_empty() && (strict || gate_conflict || entry_says_intact || !beat_cats.is_empty() || all_prior.is_empty()) {
                        conflicts.push(json!({
                            "kind": "premature_post_state",
                            "block_index": bi + 1, "block_key": bkey, "title": label,
                            "scene_asset_id": sid, "categories": premature, "established_categories": all_prior,
                            "message": format!("{label} 引用了已完成态场景 {sid}（含 {:?}），但进入本镜前尚未完成该变化", premature),
                        }));
                    } else if !all_prior.is_empty() && intact_terms.iter().any(|t| vdesc.contains(t)) && vcats.is_empty() {
                        conflicts.push(json!({
                            "kind": "stale_pre_state_after_event",
                            "block_index": bi + 1, "block_key": bkey, "title": label,
                            "scene_asset_id": sid, "categories": all_prior.iter().copied().collect::<Vec<_>>(),
                            "message": format!("{label} 在不可逆变化完成后退回了完好态场景 {sid}"),
                        }));
                    }
                } else if !all_prior.is_empty() && base_has_post_variant.get(base).copied().unwrap_or(false) && sid == base {
                    conflicts.push(json!({
                        "kind": "stale_pre_state_after_event",
                        "block_index": bi + 1, "block_key": bkey, "title": label,
                        "scene_asset_id": sid, "categories": all_prior.iter().copied().collect::<Vec<_>>(),
                        "message": format!("{label} 在不可逆变化完成后仍引用基础母场景 {sid}，建议使用变化后状态图"),
                    }));
                }
            }
        }

        if ntime == "flashback" { continue; }
        // 将本镜结束状态累计写入后续世界状态账本
        let exit_blob = format!(
            "{} {}",
            blk.pointer("/exit_state/completed_events").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" ")).unwrap_or_default(),
            blk.pointer("/exit_state/environment_damage").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" ")).unwrap_or_default()
        );
        let exit_cats = detect_categories(&exit_blob);
        for sid in &scene_ids {
            let base = sid.split("__").next().unwrap_or(sid).to_string();
            let entry = prior_cats.entry(base).or_default();
            entry.extend(entry_cats.iter().copied());
            entry.extend(exit_cats.iter().copied());
        }
    }
    conflicts
}

/// 生成带可执行替换建议的场景时序冲突简表（供 Pass-3 修正参考图选择）。
pub fn build_scene_state_temporal_brief(ep: &Value, styled_assets: &Value, drama_dir: Option<&Path>) -> Vec<Value> {
    let raw = detect_scene_state_temporal_conflicts(ep, styled_assets);
    if raw.is_empty() { return Vec::new(); }
    let mut intact_by_base: HashMap<String, String> = HashMap::new();
    let mut post_by_state = HashMap::new();
    for sc in styled_assets.get("scene_sheets").and_then(Value::as_array).into_iter().flatten() {
        let Some(sid) = sc.get("asset_id").and_then(Value::as_str) else { continue };
        for (vi, sv) in sc.get("state_variants").and_then(Value::as_array).into_iter().flatten().enumerate() {
            let vid = sv.get("asset_id").and_then(Value::as_str).filter(|s| !s.is_empty()).map(String::from).unwrap_or_else(|| format!("{sid}__state-{:02}", vi + 1));
            if drama_dir.is_some_and(|dir| !locked(dir, &vid)) { continue; }
            let desc = format!("{} {}", sv.get("variant_name").and_then(Value::as_str).unwrap_or(""), sv.get("state_prompt").and_then(Value::as_str).unwrap_or(""));
            if detect_categories(&desc).is_empty() && desc.contains("完好") { intact_by_base.entry(sid.into()).or_insert(vid); }
            else if !detect_categories(&desc).is_empty() {
                // 一张图可能同时含倒塌和封闭。只推荐与入场时已完成的变化集合一致的候选。
                post_by_state.entry((sid, detect_categories(&desc))).or_insert(vid);
            }
        }
    }
    raw.into_iter().map(|mut c| {
        let sid = c["scene_asset_id"].as_str().unwrap_or("");
        let base = sid.split("__").next().unwrap_or(sid);
        let prior: BTreeSet<_> = c.get("established_categories").unwrap_or(&c["categories"])
            .as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let tip = if prior.is_empty() {
            let alt = intact_by_base.get(base).map(String::as_str).unwrap_or(base);
            if drama_dir.is_some_and(|dir| !locked(dir, alt)) {
                format!("缺少已锁的中性或完好场景，请报告缺口，勿提前挂终态 {sid}")
            } else { format!("核对中性或完好态 {alt}（勿提前挂终态 {sid}）") }
        } else if let Some(alt) = post_by_state.get(&(base, prior)) {
            format!("核对入场状态候选 {alt}，保留已完成变化，不能提前出现后续变化；同步正文和引用")
        } else {
            "无完全匹配的场景候选。保留已完成变化并报告缺口，勿退回旧场景或提前引用终态。".into()
        };
        c["suggested_fix"] = json!(tip);
        c
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equipment_does_not_close_the_scene_and_completed_falls_persist() {
        assert!(detect_categories("箱扣已关，卡扣锁死，钢架尚未倒塌").is_empty());
        assert!(detect_categories("钢架已倒，现场落石").contains("collapse"));
        assert!(detect_categories("钢架已倒向东侧但仍被绳支撑").is_empty());
        assert!(detect_categories("钢架未倒，仍在摇晃").is_empty());
        assert!(!detect_categories("封桥广播本镜画外响起").contains("closure"));
        assert!(detect_categories("桥面已经封闭，封桥广播响起").contains("closure"));
        assert!(detect_categories("金属闸门锁死").contains("closure"));
        assert!(detect_categories("the tunnel was sealed").contains("closure"));
        assert!(detect_categories("the truss has not collapsed").is_empty());
        let styled=json!({"scene_sheets":[{"asset_id":"scene-002","state_variants":[{"variant_name":"钢架倒塌后"}]}]});
        let ep=json!({"video_15s_blocks":[
          {"narrative_time":"flashback","exit_state":{"completed_events":["主楼已倒塌"]},"referenced_assets":["@drama{scene-002}"]},
          {"entry_state":{"environment_damage":["钢架尚未倒塌，背包扣锁死"]},"exit_state":{"completed_events":["倒架与金属碎片落定"]},"referenced_assets":["@drama{scene-002}"]},
          {"referenced_assets":["@drama{scene-002__state-01}"]},
          {"referenced_assets":["@drama{scene-002}"]}
        ]});
        let issues=detect_scene_state_temporal_conflicts(&ep,&styled);
        assert_eq!(issues.len(),1,"{issues:?}");
        assert_eq!(issues[0]["block_index"],4);
        assert_eq!(issues[0]["categories"],json!(["collapse"]));
    }

    #[test]
    fn test_detects_identical_scene_state_bytes() {
        let tmp = std::env::temp_dir().join(format!("nw_ssg_test_{}", std::process::id()));
        let refs = tmp.join("drama").join("reference_images");
        let _ = fs::create_dir_all(&refs);
        let _ = fs::write(refs.join("scene-001__state-01.png"), b"same-image-bytes");
        let _ = fs::write(refs.join("scene-001__state-03.png"), b"same-image-bytes");
        let _ = fs::write(refs.join("scene-001__state-02.png"), b"different-bytes");
        let ep = json!({ "video_15s_blocks": [
            {"referenced_assets": ["@drama{scene-001__state-03:大雾夜}"]},
            {"referenced_assets": ["@drama{scene-001__state-01:倾塌态}"]},
            {"referenced_assets": ["@drama{scene-001__state-02:晨光}"]}
        ]});
        let conflicts = detect_duplicate_scene_state_images(&ep, &tmp.join("drama"));
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0]["asset_ids"], json!(["scene-001__state-01", "scene-001__state-03"]));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_temporal_scene_state_pre_mid_post_and_flashback() {
        let styled = json!({ "scene_sheets": [{
            "asset_id": "scene-001",
            "state_variants": [
                {"variant_name": "倾塌态", "state_prompt": "结构已倒塌砸断通道，铁门已关，封路。"},
                {"variant_name": "完好夜雨", "state_prompt": "结构完好，夜雨正常。"}
            ]
        }]});
        let ep = json!({ "video_15s_blocks": [
            {"row_id": "s1", "beat_summary": "人物奔跑", "entry_state": {"environment_damage": ["结构完好"]}, "exit_state": {}, "referenced_assets": ["@drama{scene-001__state-01:倾塌态}"]},
            {"row_id": "s2", "beat_summary": "结构倾倒过程", "entry_state": {"environment_damage": []}, "exit_state": {"environment_damage": ["结构已倒塌", "铁门已关", "封路"]}, "referenced_assets": ["@drama{scene-001__state-01:倾塌态}"]},
            {"row_id": "s3", "beat_summary": "回忆之前", "narrative_time": "flashback", "entry_state": {}, "exit_state": {}, "referenced_assets": ["@drama{scene-001__state-02:完好夜雨}"]},
            {"row_id": "s4", "beat_summary": "倒塌后离场", "narrative_time": "sequential", "entry_state": {}, "exit_state": {}, "referenced_assets": ["@drama{scene-001__state-02:完好夜雨}"]}
        ]});
        let c = detect_scene_state_temporal_conflicts(&ep, &styled);
        assert!(c.iter().any(|x| x["block_index"] == 1 && x["kind"] == "premature_post_state"));
        assert!(c.iter().any(|x| x["block_index"] == 2 && x["kind"] == "premature_post_state"));
        assert!(!c.iter().any(|x| x["block_index"] == 3));
        assert!(c.iter().any(|x| x["block_index"] == 4 && x["kind"] == "stale_pre_state_after_event"));
    }
}

#[cfg(test)]
#[test]
fn partial_scene_change_does_not_authorize_closed_gate() {
    let styled = json!({"scene_sheets":[{"asset_id":"scene-009","state_variants":[
        {"state_prompt":"屋架已倾塌，闸门已关"},{"state_prompt":"屋架已倾塌，闸门仍开"}]}]});
    let mut ep = json!({"video_15s_blocks":[{"entry_state":{"environment_damage":["屋架已倾塌，闸门仍开"]},
        "referenced_assets":["@drama{scene-009__state-01:仓库}"]}]});
    let check = |ep: &Value| build_scene_state_temporal_brief(ep, &styled, None);
    assert_eq!(check(&ep).len(), 1);
    let unavailable = build_scene_state_temporal_brief(&ep,&styled,Some(Path::new("missing-test-directory")));
    assert!(!unavailable[0]["suggested_fix"].to_string().contains("scene-009__state-02"));
    assert!(check(&ep)[0]["suggested_fix"]
        .as_str()
        .unwrap()
        .contains("scene-009__state-02"));
    ep["video_15s_blocks"][0]["entry_state"]["environment_damage"] = json!(["屋架已倾塌，闸门已关"]);
    assert!(check(&ep).is_empty());
}
