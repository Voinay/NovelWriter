//! 将编剧、导演的素材疑问带到拍前核对。没有核图证据时不得据此判定文件缺失。
use serde_json::Value;

/// 不将未知结构直接当作自然语言塞进模型提示词。
pub(super) fn collect(ep: &Value, out: &mut Vec<String>) {
    let mut add = |note: String| {
        if !out.contains(&note) {
            out.push(note)
        }
    };
    for note in super::causality::sequence::notes(ep) {
        add(note);
    }
    if let Some(note) = super::outcome::note(&ep["screenplay"]) {
        add(format!("拍前核文 · {note}"));
        if let Some(edit) = ep
            .pointer("/screenplay_review/revisions/ending_note")
            .and_then(Value::as_str)
        {
            add(edit.to_owned());
        }
    }
    for source in [&ep["screenplay"], &ep["director_cinematography_plan"]] {
        if let Some(gaps) = source.get("asset_gaps") {
            for gap in gaps
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or(std::slice::from_ref(gaps))
            {
                if let Some(text) = gap
                    .as_str()
                    .or_else(|| gap["reason"].as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    add(format!("拍前核图 · {text}"));
                }
            }
        }
    }
    for (i, t) in ep["video_15s_blocks"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        for note in t["event_timing_notes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            add(format!("拍前对时 · 任务 {} {note}", i + 1));
        }
    }
}

#[test]
fn asset_notes_are_advisory_and_deduplicated() {
    let ep = serde_json::json!({"screenplay":{"asset_gaps":[" 核对鞋底 ",""]},
      "director_cinematography_plan":{"asset_gaps":["核对鞋底",{"reason":"补屋顶视角"}]},
      "video_15s_blocks":[{"event_timing_notes":["检查碰撞"]}]});
    let mut out = Vec::new();
    collect(&ep, &mut out);
    collect(&ep, &mut out);
    assert_eq!(
        out,
        [
            "拍前核图 · 核对鞋底",
            "拍前核图 · 补屋顶视角",
            "拍前对时 · 任务 1 检查碰撞"
        ]
    );
}
