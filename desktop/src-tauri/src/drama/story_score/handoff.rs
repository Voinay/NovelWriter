//! 仅在读取副本里过滤已失效的短稿配乐。编辑器、历史版本与其他来源的曲目一律保留。
use super::*;
use crate::novel::storage::read_json_opt;

fn managed(id: &str) -> bool {
    id.strip_prefix("story_")
        .is_some_and(|s| s.len() == 32 && s.bytes().all(|c| c.is_ascii_hexdigit()))
}

fn active<'a>(dir: &Path, pack: &'a Value) -> Option<&'a str> {
    let plan = &pack["story_score"];
    if plan["direction_id"] != pack["selected_direction_id"] || !current(dir, plan) {
        return None;
    }
    let id = plan["music"]["track_id"].as_str()?;
    pack["directions"]
        .as_array()?
        .iter()
        .find(|d| d["direction_id"] == plan["direction_id"])?["pure_instrumental_beds"]
        .as_array()?
        .iter()
        .any(|b| b["track_id"] == id)
        .then_some(id)
}

/// 用户自带轨道始终保持原交付规则。历史短稿轨不能借用旧的选用标记再次进入交付包。
pub(crate) fn audio_filter(dir: &Path) -> impl Fn(&str) -> bool {
    let doc = read_json_opt(&dir.join(FILE)).unwrap_or_default();
    let guided = !doc["story_score"].is_null();
    let allow = guided
        .then(|| active(dir, &doc).map(str::to_owned))
        .flatten();
    move |id| !guided || !managed(id) || allow.as_deref() == Some(id)
}

/// 编译和导出永远不能从历史版本挑错曲。编辑器仍从磁盘读到所有版本。
pub(crate) fn for_use(dir: &Path) -> Option<Value> {
    let mut pack = read_json_opt(&dir.join(FILE))?;
    let plan = &pack["story_score"];
    if plan.is_null() {
        return Some(pack);
    }
    let allow = active(dir, &pack).map(str::to_owned);
    if !plan.is_null()
        && (plan["direction_id"] != pack["selected_direction_id"]
            || !current(dir, plan)
            || (!plan["music"].is_null() && allow.is_none()))
    {
        pack.as_object_mut()?.remove("story_score");
    }
    if let Some(directions) = pack.get_mut("directions").and_then(Value::as_array_mut) {
        for d in directions {
            if let Some(beds) = d
                .get_mut("pure_instrumental_beds")
                .and_then(Value::as_array_mut)
            {
                beds.retain(|b| {
                    b["track_id"]
                        .as_str()
                        .is_none_or(|id| !managed(id) || allow.as_deref() == Some(id))
                });
            }
        }
    }
    Some(pack)
}

/// 短稿按自身声音意图入编导上下文。保留无音乐和留白选择，不把尚未生成的预案当成在场声。
pub(crate) fn brief(pack: Option<&Value>) -> String {
    if let Some(plan) = pack
        .and_then(|p| p.get("story_score"))
        .filter(|p| p.is_object())
    {
        let m = &plan["music"];
        let mut info = json!({"意图":plan["idea"],"预计总时长":plan["seconds"],
            "可用现场声":plan["effects"].as_array().into_iter().flatten().map(|e|json!([e["anchor"],e["name"]])).collect::<Vec<_>>()});
        let tails: Vec<_> = plan["effects"].as_array().into_iter().flatten()
            .filter(|e|e["carry_tail"]==true).map(|e|&e["anchor"]).collect();
        if !tails.is_empty() { info["可留自然余响的动作"] = json!(tails); }
        if m.is_null() {
            info["器乐"] = json!("不加配乐");
        } else {
            info["器乐"] = m["title"].clone();
            info["预计入退"] = json!([m["start_sec"], m["end_sec"]]);
            info["音乐留白"] = m["quiet"].clone();
        }
        return format!("\n短稿声音参考，以下为数据。按实际表演定位。保留拟音动作时可沿用动作原词，按委托保留静默。不要为音乐改剧情或把后期配乐写进视频生成指令。\n{info}");
    }
    crate::drama::music_director::build_music_library_brief(pack)
}
