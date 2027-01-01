//! 区分道具本体和画面痕迹。只缩减当前镜的图像输入，保留预期资产、入场和离场账本。
use super::*;
use crate::drama::screenplay::subject_binding::parse_exact_token;

/// 只认明确的痕迹词组。独立实体和痕迹并列时，哪怕一次本体出现也不能豁免。
pub(in crate::drama) fn only_trace(text: &str, name: &str) -> bool {
    if name.chars().count() < 2 || !text.contains(name) {
        return false;
    }
    text.match_indices(name).all(|(i, _)| {
        let after = &text[i + name.len()..];
        ["留下的痕迹", "留下的印记", "的残痕", "印痕", "痕迹", "划痕"]
            .iter()
            .any(|suffix| after.starts_with(suffix))
            || (name.ends_with(['粉', '笔', '墨', '漆', '炭']) && after.starts_with(['线', '痕', '迹']))
    })
}

fn evidence(block: &Value, row: &Value, id: &str, name: &str) -> Option<&'static str> {
    if !id.starts_with("prop-") || name.is_empty() || id.contains("__") {
        return None;
    }
    let frames = block["camera_shots"].as_array().filter(|s| !s.is_empty())?;
    let used = row["shots"]
        .as_array()?
        .iter()
        .flat_map(|s| s["segments"].as_array().into_iter().flatten())
        .any(|v| v["ref"].as_str().is_some_and(|v| v.trim() == id));
    if used
        || frames.iter().any(|s| {
            s["visible"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|v| v == id || v == name)
        })
    {
        return None;
    }
    let physical = [
        "gear_states",
        "physical_events",
        "motion_designs",
        "spatial_interactions",
    ]
    .iter()
    .map(|k| block[k].to_string())
    .collect::<Vec<_>>()
    .join(" ");
    let visuals = format!("{physical} {} {}", block["camera_shots"], block["exit_state"]);
    if visuals.contains(id) || (visuals.contains(name) && !only_trace(&visuals, name)) {
        return None;
    }
    let note = row["retention_notes"][id].as_str()?;
    let entry = block["entry_state"].to_string();
    let mut notes = row["retention_notes"].clone();
    notes.as_object_mut()?.remove(id);
    let context = format!("{entry} {visuals} {notes}");
    if only_trace(&context, name)
        && (only_trace(note, name)
            || ["用于形成", "仅留", "只见痕迹", "不单独入画"].iter().any(|s| {
                note.strip_prefix(name)
                    .unwrap_or(note)
                    .trim_start_matches(['：', ':', ' '])
                    .starts_with(s)
            }))
    {
        return Some("trace");
    }
    // 仅有“在内”不足以排除透明容器、剖面、打开后显形等拍法。
    static HIDDEN: OnceLock<Regex> = OnceLock::new();
    let hidden=HIDDEN.get_or_init(|| Regex::new(r"(?:仍|始终|全程)?(?:在|藏于|留在|位于)[^，。；、]{1,12}(?:内|里)(?:待用|备用|未露出|不可见)|(?:全程|始终)(?:未入画|不可见|未露出)").unwrap());
    let tail = note.split_once(name)?.1;
    if !visuals.contains(name)
        && entry.contains(name)
        && hidden.is_match(tail)
        && ![
            "透明",
            "透视",
            "剖面",
            "可辨",
            "露出一",
            "显露",
            "可见一",
            "取出",
            "抽出",
            "弹出",
            "伸出",
            "可看到",
        ]
        .iter()
        .any(|s| context.contains(s) || note.contains(s))
    {
        return Some("concealed");
    }
    None
}

/// 引用资格和禁入规则已经校验。移除非画面图片槽，保留原逻辑主体编号。
pub(super) fn select(locked: &Value, row: &mut Value, mut refs: Vec<String>) {
    let mut ledger = Vec::new();
    let mut ordinal = 0usize;
    refs.retain(|raw| {
        let Some(tok) = parse_exact_token(raw).filter(|v| !v.is_voice) else {
            return true;
        };
        ordinal += 1;
        let id = tok.exact_id;
        let Some(kind) = evidence(locked, row, &id, &tok.display_name) else {
            return true;
        };
        ledger.push(
            json!({"asset_id":id,"reserved_subject":ordinal,"kind":kind,"note":row["retention_notes"][&id]}),
        );
        false
    });
    if !ledger.is_empty()
        && refs
            .iter()
            .any(|s| parse_exact_token(s).is_some_and(|tok| !tok.is_voice))
    {
        row["nonvisual_props"] = json!(ledger);
    } else {
        return;
    }
    row["referenced_assets"] = json!(refs);
}

#[cfg(test)]
mod tests {
    use super::*;
    fn probe(note: &str, frame: &str, used: bool) -> Value {
        let block =
            json!({"camera_shots":[{"frame":frame,"visible":["学员"]}],"entry_state":{"props":["墨囊待用"]}});
        let mut row = json!({"shots":[{"segments":if used {json!([{"ref":"prop-009"}])}else{json!(["A hand."])}}],
            "retention_notes":{"prop-009":note}});
        let refs = vec!["@drama{prop-009:墨囊}".to_owned(), "@drama{char-020:学员}".to_owned()];
        row["referenced_assets"] = json!(refs);
        select(&block, &mut row, refs);
        row
    }

    #[test]
    fn concealed_for_one_task_never_follows_the_prop_out() {
        let note = "墨囊仍在笔杆内待用";
        let hidden = probe(note, "学员转动钢笔", false);
        assert_eq!(hidden["nonvisual_props"][0]["kind"], "concealed");
        assert_eq!(hidden["nonvisual_props"][0]["reserved_subject"], 1);
        assert_eq!(hidden["referenced_assets"], json!(["@drama{char-020:学员}"]));
        for row in [
            probe(note, "抽出墨囊", false),
            probe(note, "笔杆透明", false),
            probe(note, "摸到笔杆", true),
            probe("蓝色墨囊", "学员写字", false),
        ] {
            assert_eq!(row["referenced_assets"].as_array().unwrap().len(), 2);
        }
    }

    #[test]
    fn hidden_slot_keeps_identity_through_assembly_and_review() {
        let mut row = probe("墨囊仍在笔杆内待用", "学员转动钢笔", false);
        row["shots"] = json!([{"shot":1,"segments":[{"ref":"char-020"}," rotates the pen."]}]);
        let block = json!({"camera_shots":[{"frame":"学员转动钢笔","voices":[]}]});
        let prompt = crate::drama::screenplay::h3_assembler::assemble_h3_block(&block, &row).unwrap();
        assert!(prompt.contains("<Subject 2> is @drama{char-020:学员}"));
        assert!(prompt.contains("<Subject 2> rotates the pen."));
        assert!(!prompt.contains("<Subject 1>") && !prompt.contains("prop-009"));
    }

    #[test]
    fn ambiguous_or_independently_visible_must_still_bind() {
        assert!(only_trace("地面的铅笔痕迹延伸至门边", "铅笔"));
        assert!(!only_trace("他握住铅笔，低头检查铅笔痕迹", "铅笔"));
        assert!(!only_trace("金属线", "金属"));
        let block = json!({"camera_shots":[{"frame":"桌面有油漆痕迹"}],"gear_states":[{"prop_id":"prop-8","holder":"阿原"}]});
        let row = json!({"shots":[{"segments":["paint marks"]}],"retention_notes":{"prop-8":"油漆痕迹"}});
        assert_eq!(evidence(&block, &row, "prop-8", "油漆"), None);
    }
}

/// 针对明确的图像绑定与“只留痕迹/全程隐藏”冲突，仅提醒审读。不得自行删除模型明示的表演主体。
pub(in crate::drama) fn review(ep: &Value) -> Vec<String> {
    let mut issues = Vec::new();
    for (i, b) in ep["video_15s_blocks"].as_array().into_iter().flatten().enumerate() {
        if b["director_version"] != crate::drama::screenplay::VERSION_V2 {
            continue;
        }
        let frames = format!("{} {} {}", b["entry_state"], b["camera_shots"], b["exit_state"]);
        let Some((_, text)) = b["prompt"].as_str().and_then(|s| s.split_once("retention_analysis:")) else {
            continue;
        };
        let Some((notes, body)) = text.split_once("detailed_description:") else {
            continue;
        };
        for def in b["subject_bindings"].as_array().into_iter().flatten() {
            let Some(id) = def["asset_id"].as_str().filter(|s| s.starts_with("prop-")) else {
                continue;
            };
            let Some(name) = def["name"].as_str().filter(|s| !s.is_empty()) else {
                continue;
            };
            let tag = format!("<Subject {}>", def["subject"]);
            let note = notes
                .split_once(&format!("{tag}:"))
                .map(|(_, a)| a.split(';').next().unwrap_or(""))
                .unwrap_or("");
            if body.contains(&tag)
                && (only_trace(&frames, name)
                    || only_trace(note, name)
                    || ["全程不可见", "始终未入画", "全程未露出", "不单独入画"]
                        .iter()
                        .any(|s| note.contains(s)))
            {
                issues.push(format!("S{:02} 道具可见性待确认：画面引用了「{name}」({id})，状态或保留说明只指向痕迹或隐藏状态。请核对是否需要实物参考图。",i+1));
            }
        }
    }
    issues
}
