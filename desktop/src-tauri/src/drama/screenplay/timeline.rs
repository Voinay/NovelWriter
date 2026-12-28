//! 从导演选中的任务范围计算配乐与声画时间。时间基于叙事长度，排除模型补足的尾部。
use serde_json::{json, Value};

fn clock(ticks: u64) -> String {
    let base = format!("{:02}:{:02}", ticks / 600, (ticks / 10) % 60);
    if ticks % 10 == 0 {
        base
    } else {
        format!("{base}.{}", ticks % 10)
    }
}

/// 对齐配乐卡点，补齐任务实际局部时刻与摄影镜头 ID。
pub(super) fn align(episode: &mut Value) -> Result<(), String> {
    let mut ticks = vec![0u64];
    for task in episode["video_15s_blocks"]
        .as_array_mut()
        .ok_or("缺少任务")?
    {
        let start = *ticks.last().unwrap();
        ticks.push(
            start
                + (task["target_duration_sec"].as_f64().ok_or("缺少目标时长")? * 10.).round()
                    as u64,
        );
        for shot in task["camera_shots"].as_array_mut().ok_or("缺少摄影镜头")? {
            shot["episode_start_ms"] =
                json!(start * 100 + shot["start_ms"].as_u64().ok_or("缺少局部时刻")?);
        }
    }
    let Some(cues) = episode
        .pointer_mut("/bgm_cue_sheet/cues")
        .and_then(Value::as_array_mut)
    else {
        return Ok(());
    };
    for cue in cues {
        let range = cue["block_id"].as_str().ok_or("配乐缺少任务范围")?;
        let (l, r) = range.split_once('-').unwrap_or((range, range));
        if l.trim().chars().next() != r.trim().chars().next() {
            return Err(format!("配乐任务前缀混用 {range}"));
        }
        let index = |s: &str| {
            s.trim()
                .strip_prefix(['S', 'T'])
                .filter(|v| !v.is_empty() && v.bytes().all(|c| c.is_ascii_digit()))
                .and_then(|s| s.parse::<usize>().ok())
                .filter(|&i| i > 0 && i < ticks.len())
                .ok_or("配乐任务号越界")
        };
        let (first, last) = (index(l)?, index(r)?);
        if first > last {
            return Err("配乐区间反向".into());
        }
        cue["block_id"] = if first == last {
            json!(format!("S{first:02}"))
        } else {
            json!(format!("S{first:02}-S{last:02}"))
        };
        cue["time_range"] = json!(format!(
            "{}-{}",
            clock(ticks[first - 1]),
            clock(ticks[last])
        ));
    }
    Ok(())
}
