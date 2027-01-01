//! 只读地展示已选稿件的试读依据与另一版本，不把工作记录传给下游创作模型。
use super::*;

fn nonempty(v: &Value) -> Option<&str> {
    v.as_str().map(str::trim).filter(|s| !s.is_empty())
}

fn tools(rec: &Value, draft: &str) -> Vec<String> {
    let key = if draft == "alternative" {
        "alternative_craft"
    } else {
        "first_craft"
    };
    rec[key]["applied"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| nonempty(&item["name"]))
        .filter(|s| s.chars().count() <= 24)
        .take(2)
        .map(str::to_owned)
        .collect()
}

fn extract(rec: &Value) -> Option<Value> {
    if rec["status"] != "selected" || rec["schema"] != 2 {
        return None;
    }
    let selected = nonempty(&rec["selected"])?;
    let other = match selected {
        "first" if rec["revision"].is_object() => "revision",
        "first" => "alternative",
        "alternative" | "revision" => "first",
        _ => return None,
    };
    let used = tools(rec, selected);
    let original = nonempty(&rec[selected]["text"])?;
    if rec["mode"] == "quick" {
        return (!used.is_empty() && selected == "first")
            .then(|| json!({"quick":true,"tools":used,"reason":"","tied":false,"other":null}));
    }
    let reason =
        nonempty(&rec["comparison"]["reason"]).or_else(|| nonempty(&rec["review"]["reason"]))?;
    let mut alternative = nonempty(&rec[other]["text"])
        .filter(|s| *s != original)
        .map(|text| json!({"title":nonempty(&rec[other]["title"]), "text":text}));
    let other_tools = tools(rec, other);
    if let Some(ref mut alt) = alternative {
        if !other_tools.is_empty() {
            alt["tools"] = json!(other_tools);
        }
    }
    let mut note =
        json!({"reason":reason,"tied":rec["comparison"]["tied"]==true,"other":alternative});
    if !used.is_empty() {
        note["tools"] = json!(used);
    }
    Some(note)
}

/// 仅读取当前项目明确引用的成功快照；旧作、损坏或缺失的工作记录不影响读正文。
pub(crate) fn selected_snapshot(dir: &Path, bible: &Value) -> Option<Value> {
    if bible["project_mode"] != "ip_story"
        || !matches!(
            bible["creative_mode"].as_str(),
            Some("deep" | "standard" | "quick")
        )
    {
        return None;
    }
    let name = bible["creative_record"].as_str()?;
    let id = name.strip_prefix("creative-req-")?.strip_suffix(".json")?;
    if uuid::Uuid::parse_str(id).ok()?.to_string() != id {
        return None;
    }
    let state = dir.join("state");
    let path = state.join(name);
    if state.is_symlink() || path.is_symlink() || !path.is_file() {
        return None;
    }
    let rec = super::super::storage::read_json_opt(&path)?;
    if rec["mode"] != bible["creative_mode"] {
        return None;
    }
    extract(&rec)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn view_only_shows_other_text_and_public_reason() {
        let mut r = json!({"schema":2,"selected":"revision","status":"selected","first":{"text":"A","title":"old"},
          "revision":{"text":"B"},"review":{"reason":"earlier"},"comparison":{"reason":"later","tied":true},"idea":{"core":"private"}});
        let out = extract(&r).unwrap();
        assert_eq!(
            out,
            json!({"reason":"later","tied":true,"other":{"title":"old","text":"A"}})
        );
        r["first"]["text"] = json!("B");
        assert!(extract(&r).unwrap()["other"].is_null());
        r["status"] = json!("needs_work");
        assert!(extract(&r).is_none());
    }
    #[test]
    fn technique_names_follow_selected_version_without_exposing_internal_brief() {
        let mut r = json!({"schema":2,"mode":"deep","selected":"alternative","status":"selected",
            "first":{"text":"A"},"alternative":{"text":"B"},"comparison":{"reason":"细节"},
            "first_craft":{"applied":[{"name":"关系","excerpt":"private"}]},
            "alternative_craft":{"applied":[{"name":"无言","source":"private"}]}});
        let d = extract(&r).unwrap();
        assert_eq!(d["tools"], json!(["无言"]));
        assert_eq!(d["other"]["tools"], json!(["关系"]));
        assert!(!d.to_string().contains("private"));
        r["mode"] = json!("quick");
        r["selected"] = json!("first");
        let q = extract(&r).unwrap();
        assert_eq!(q["reason"], "");
        assert_eq!(q["quick"], true);
        assert!(q["other"].is_null());
        r["first_craft"] = Value::Null;
        assert!(extract(&r).is_none());
    }
    #[test]
    fn links_only_to_this_short_work() {
        let dir = std::env::temp_dir().join(format!("nw-snapshot-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("state")).unwrap();
        let name = format!("creative-req-{}.json", uuid::Uuid::new_v4());
        let mut bible =
            json!({"project_mode":"ip_story","creative_mode":"standard","creative_record":name});
        let data = json!({"schema":2,"status":"selected","mode":"standard","selected":"first","first":{"text":"ok"},"review":{"reason":"好"}});
        atomic_write_json(&dir.join("state").join(&name), &data).unwrap();
        assert_eq!(selected_snapshot(&dir, &bible).unwrap()["reason"], "好");
        bible["project_mode"] = json!("novel");
        assert!(selected_snapshot(&dir, &bible).is_none());
        bible["project_mode"] = json!("ip_story");
        bible["creative_record"] = json!(format!("../state/{name}"));
        assert!(selected_snapshot(&dir, &bible).is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
