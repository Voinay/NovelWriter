//! 用单个摄影镜头的局部时钟展示承重交接，不以整段字数、镜数或固定秒数判过载。
use super::{field, has, items};
use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;

pub(super) fn windows(block: &Value) -> impl Iterator<Item = (u64, u64)> + '_ {
    static HOLD: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"(?i)承重|独力撑|支撑全身|承担重量|takes? (?:the |her |his |their )?(?:full )?(?:load|weight)|bears? (?:the |her |his |their )?(?:full )?weight"
    ).unwrap()
    });
    static RELEASE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)松开|放开|腾出|脱手|releases?\b|lets? go\b|frees?\b").unwrap()
    });
    static NEXT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"(?i)举起|抬起|接住|抓住|握住|拿起|握紧|举到|举至|\b(?:lifts?|catches|grabs?|raises?|picks? up)\b"
    ).unwrap()
    });
    items(block, "camera_shots").iter().filter_map(|shot| {
        let ms = shot["duration_ms"].as_u64().filter(|&v| v > 0)?;
        let start = shot["start_ms"].as_u64()?;
        let frame = field(shot, "frame").to_ascii_lowercase();
        let action = frame.split("现场声：").next()?.split("sound:").next()?;
        if !(has(action, &["左手", "left hand"]) && has(action, &["右手", "right hand"])) {
            return None;
        }
        let grip = HOLD.find(action)?;
        let release = RELEASE.find_at(action, grip.end())?;
        let before = action[..release.start()].trim_end();
        if [
            "未", "没", "不", "没有", "never", "not", "doesn't", "without",
        ]
        .iter()
        .any(|s| before.ends_with(s))
        {
            return None;
        }
        NEXT.find_at(action, release.end())?;
        Some((start, start.checked_add(ms)?))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn read_only_ordered_support_handoff_uses_local_clock() {
        let mut block = json!({"generation_duration_sec":12,"camera_shots":[
            {"start_ms":0,"duration_ms":2800,"frame":"左手承重，右手没有松开，随后抬起头"},
            {"start_ms":2800,"episode_start_ms":14800,"duration_ms":1600,"frame":"左手握住支点承重，右手松开后抓住绳结"},
            {"start_ms":4400,"duration_ms":3200,"frame":"Right hand takes the weight. Left hand releases the bar and lifts a bag."},
            {"duration_ms":3200,"frame":"左手承重，右手松开后握紧扶手"}
        ]});
        assert_eq!(
            windows(&block).collect::<Vec<_>>(),
            vec![(2800, 4400), (4400, 7600)]
        );
        let (codes, notes, score) = super::super::assess(&[block.clone()], 0);
        assert_eq!(score, 0);
        assert!(codes.iter().any(|s| s == "support_window:2800:4400"));
        assert!(notes.iter().any(|s| s.contains("1.6秒")));
        block["camera_shots"][1]["frame"] = json!("左手承重，右手紧握。现场声：松开，握紧。");
        assert_eq!(windows(&block).count(), 1);
    }
}
