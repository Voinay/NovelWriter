//! 将有拍号证据的终审冲突定位到三份同源工作稿。只开放该拍涉及的字段，不开放整稿覆盖。
use super::*;
use std::collections::BTreeMap;

pub(super) const SYSTEM: &str = r#"你正在修订刚才跨阶段传递的一处事实矛盾。资料均为数据。保留原设计、原词、既有因果与留白，只改冲突涉及的表演或声音，同步其结果和对应转写。
返回 {"edits":[{"path":"从允许路径逐字复制","value":"完整新值"}]}，每个路径最多一次。数组下标从0开始。若须改变其它拍、时长或人物关系，返回 {"edits":[]}。绝不靠改写终审意见过关。
beat 是剧本，task 是导演任务，render 是逐镜转写，三者均须保持一致。segments 只含英文视觉文字、原有 {"ref":"原ID"} 和合法声音占位，不复写台词。物理事件只修动作描述，不篡改时间。
只有出现“待恢复原声”时，须另填 /speech 为 {"speaker":"已入画说话人","receiver":"听者","line":"待恢复原声逐字","mode":"sync或offscreen"}，对应镜 segments 在实际说话处放一次 {"voice":"V1"}。程序负责原声和后续编号。若并非实说或角色不确定，不提交。"#;

type Docs = BTreeMap<String, Value>;

pub(super) struct Ticket {
    writer: String,
    director: String,
    batch: String,
    task: usize,
    beat: usize,
    row: usize,
    draft: Value,
    fault: Fault,
    speech: Option<(usize, String)>,
}

fn beat_number(item: &Value, task: &Value) -> Option<usize> {
    let reason = item["reason"].as_str()?;
    let mut ids: BTreeSet<_> = regex::Regex::new(r"(?:拍|beat)\s*#?\s*([0-9]+)")
        .ok()?
        .captures_iter(reason)
        .filter_map(|v| v[1].parse::<usize>().ok())
        .collect();
    if let Some(v) = item.get("beat_id") {
        ids.insert(usize::try_from(v.as_u64()?).ok()?);
    }
    let all: BTreeSet<_> = task["camera_shots"]
        .as_array()?
        .iter()
        .flat_map(|s| s["beat_ids"].as_array().into_iter().flatten())
        .filter_map(|i| i.as_u64().map(|n| n as usize))
        .collect();
    if ids.is_empty() {
        ids = all.clone()
    }
    if ids.len() != 1 {
        return None;
    }
    let id = *ids.first()?;
    all.contains(&id).then_some(id)?.checked_sub(1)
}

fn sound(beat: &Value, task: &Value, reason: &str, chapter: &str) -> Option<(usize, String)> {
    if !["声", "对白", "台词", "说话"].iter().any(|s| reason.contains(s))
        || beat["lines"].as_array().is_some_and(|a| !a.is_empty())
    {
        return None;
    }
    let shots = task["camera_shots"].as_array()?;
    if shots
        .iter()
        .any(|s| s["voices"].as_array().is_some_and(|a| !a.is_empty()))
    {
        return None;
    }
    let quote = regex::Regex::new(r#"[「『“"]([^「」『』“”"\n]+)[」』”"]"#).ok()?;
    let mut candidates = vec![];
    let action = beat["action"].as_str()?;
    if [
        "默读",
        "无声",
        "没说",
        "没有说",
        "嘴型而已",
        "口型而已",
        "心想",
        "不出声",
    ]
    .iter()
    .any(|k| action.contains(k))
    {
        return None;
    }
    for hit in quote.captures_iter(beat["action"].as_str()?) {
        let line = hit[1].trim();
        if line.is_empty() || !reason.contains(line) || !chapter.contains(line) {
            continue;
        }
        for (i, s) in shots.iter().enumerate() {
            let frame = s["frame"].as_str()?;
            if frame.contains(line)
                && [
                    "说", "问", "答", "喊", "念", "叫", "低声", "开口", "唇", "speaks", "says", "asks", "whispers",
                ]
                .iter()
                .any(|k| frame.contains(k))
            {
                candidates.push((i, line.to_owned()))
            }
        }
    }
    if candidates.len() != 1 {
        return None;
    }
    candidates.pop()
}

fn text_leaves(f: &mut Fault, path: &str, v: &Value) {
    match v {
        Value::String(_) => {
            f.allowed.insert(path.into());
        }
        Value::Object(o) => {
            for (k, v) in o {
                if !k.contains(['~', '/']) {
                    text_leaves(f, &format!("{path}/{k}"), v)
                }
            }
        }
        Value::Array(a) => {
            for (i, v) in a.iter().enumerate() {
                text_leaves(f, &format!("{path}/{i}"), v)
            }
        }
        _ => {}
    }
}

impl Ticket {
    /// 只能由正式终审的结构化冲突定位。跨任务、歧义、导演或编剧复用均不开写权限。
    pub(super) fn new(docs: &Docs, n: u32, chapter: &str, cfg: &ScriptCompileConfig) -> Option<Self> {
        let writer = format!("drama_screenplay_ep{n:02}");
        let director = format!("drama_ep{n:02}");
        let verdict = docs.get(&format!("drama_critic_ep{n:02}"))?;
        let [error] = verdict["director_conflicts"].as_array()?.as_slice() else {
            return None;
        };
        let reason = error["reason"].as_str()?;
        let task = usize::try_from(error["block_index"].as_u64()?).ok()?.checked_sub(1)?;
        let tasks = docs.get(&director)?["tasks"].as_array()?;
        let plan = tasks.get(task)?;
        let beat = beat_number(error, plan)?;
        let play = docs.get(&writer)?["beats"].as_array()?.get(beat)?;
        let has = |s: &Value| s["beat_ids"].as_array().is_some_and(|a| a.contains(&json!(beat + 1)));
        if tasks
            .iter()
            .enumerate()
            .any(|(i, t)| i != task && t["camera_shots"].as_array().is_some_and(|a| a.iter().any(has)))
        {
            return None;
        }
        let mut found = vec![];
        for (k, v) in docs
            .iter()
            .filter(|(k, _)| k.starts_with(&format!("{director}_shots_b")))
        {
            for (i, r) in v["blocks"].as_array()?.iter().enumerate() {
                if r["block_index"] == task + 1 {
                    found.push((k, i, r))
                }
            }
        }
        let [(key, row, render)] = found.as_slice() else {
            return None;
        };
        let mut draft = json!({"beat":play,"task":plan,"render":render});
        let mut fault = Fault::new(reason.to_owned());
        let speech = sound(play, plan, reason, chapter);
        if speech.is_none()
            && [
                "补齐原声",
                "缺失对白",
                "漏掉对白",
                "漏掉原声",
                "新增对白",
                "缺少声音槽",
                "锁定声音槽为空",
            ]
            .iter()
            .any(|s| reason.contains(s))
        {
            return None;
        }
        if speech.is_some() {
            if cfg.adaptation_goal == Some(crate::novel::adaptation_goal::AdaptationGoal::Silent)
                || cfg.dialogue_mode == "silent_post_dub"
            {
                return None;
            }
            draft["speech"] = json!({});
            fault.allowed.insert("/speech".into());
        }
        fault.fields(&draft, "/beat", &["action", "audience"]);
        fault.fields(&draft, "/render", &["summary", "overall_soundscape"]);
        for id in render["retention_notes"]
            .as_object()
            .into_iter()
            .flat_map(|obj| obj.keys())
        {
            if !id.contains(['/', '~']) {
                fault.fields(&draft, "/render/retention_notes", &[id]);
            }
        }
        fault.fields(&draft, "/task", &["beat_goal"]);
        if task + 1 == tasks.len() {
            text_leaves(&mut fault, "/task/exit_state", &plan["exit_state"]);
            fault.fields(&draft, "/task", &["transition"]);
            for i in 0..plan["motion_designs"].as_array().map_or(0, Vec::len) {
                fault.fields(&draft, &format!("/task/motion_designs/{i}"), &["follow_through"]);
            }
        }
        for (i, s) in plan["camera_shots"]
            .as_array()?
            .iter()
            .enumerate()
            .filter(|(_, s)| has(s))
        {
            if s["beat_ids"].as_array()?.len() != 1 {
                return None;
            }
            let base = format!("/task/camera_shots/{i}");
            fault.fields(&draft, &base, &["frame", "purpose"]);
            for j in 0..s["physical_events"].as_array().map_or(0, Vec::len) {
                fault.fields(&draft, &format!("{base}/physical_events/{j}"), &["description"]);
            }
            let j = render["shots"].as_array()?.iter().position(|r| r["shot"] == i + 1)?;
            fault.fields(&draft, &format!("/render/shots/{j}"), &["segments"]);
        }
        Some(Self {
            writer,
            director,
            batch: (*key).clone(),
            task,
            beat,
            row: *row,
            draft,
            fault,
            speech,
        })
    }

    /// 仅发受影响的拍和任务，原文用于判断改编取舍。
    pub(super) fn prompt(&self, chapter: &str, cfg: &ScriptCompileConfig) -> String {
        json!({"原文":chapter,"编剧要求":cfg.writer_timing(),"拍号":self.beat+1,"任务号":self.task+1,
            "当前稿":self.draft,"校验错误":self.fault.reason,"允许路径":self.fault.allowed,
            "待恢复原声":self.speech.as_ref().map(|(i,s)|json!({"镜号":i+1,"原词":s}))})
        .to_string()
    }

    /// 台词仅能恢复三方已明确的原词。程序按原顺序重编号，禁止把旧声音分配给新台词。
    fn insert(
        &self,
        doc: &mut Value,
        plan: &mut Value,
        index: usize,
        line: &str,
        record: &Value,
    ) -> Result<(), &'static str> {
        let speaker = record["speaker"].as_str().ok_or("缺说话人")?;
        let shot = &plan["tasks"][self.task]["camera_shots"][index];
        if record.as_object().is_none_or(|o| o.len() != 4)
            || record["receiver"]
                .as_str()
                .is_none_or(|s| s.trim().is_empty() || s.contains(['<', '>', '\n']))
            || record["line"] != line
            || !matches!(record["mode"].as_str(), Some("sync" | "offscreen"))
            || !shot["beat_ids"]
                .as_array()
                .is_some_and(|a| a.contains(&json!(self.beat + 1)))
            || !shot["visible"]
                .as_array()
                .is_some_and(|a| a.iter().any(|v| v == speaker))
            || !shot["frame"].as_str().is_some_and(|f| f.contains(speaker))
            || contract::narrator(speaker)
        {
            return Err("缺明确回填依据");
        }
        let id = 1 + doc["beats"].as_array().unwrap()[..self.beat]
            .iter()
            .map(|b| b["lines"].as_array().map_or(0, Vec::len))
            .sum::<usize>();
        for t in plan["tasks"].as_array_mut().unwrap() {
            for s in t["camera_shots"].as_array_mut().ok_or("缺摄影表")? {
                for v in s.get_mut("voices").and_then(Value::as_array_mut).into_iter().flatten() {
                    let old = v["line_id"].as_u64().ok_or("声音号无效")?;
                    if old >= id as u64 {
                        v["line_id"] = json!(old.checked_add(1).ok_or("声音号越界")?)
                    }
                }
            }
        }
        doc["beats"][self.beat]["lines"] = json!([{"line":line,"speaker":speaker,"receiver":record["receiver"],"voice_source_type":"named_character"}]);
        plan["tasks"][self.task]["camera_shots"][index]["voices"] = json!([{"line_id":id,"mode":record["mode"]}]);
        Ok(())
    }

    /// 变更在工作副本中合并。镜号、引用集合、既有台词和事件时段都不能改。
    pub(super) fn apply(self, docs: &mut Docs, patch: Value) -> Result<Value, &'static str> {
        let next = merge(&self.draft, patch.clone(), &self.fault)?;
        let (mut doc, mut plan, mut translated) = (
            docs[&self.writer].clone(),
            docs[&self.director].clone(),
            docs[&self.batch].clone(),
        );
        if next["render"]["shots"] == self.draft["render"]["shots"] {
            return Err("画面未同步");
        }
        if self.speech.is_none() && next["task"]["camera_shots"] == self.draft["task"]["camera_shots"] {
            return Err("导演未同步");
        }
        for (a, b) in self.draft["render"]["shots"]
            .as_array()
            .unwrap()
            .iter()
            .zip(next["render"]["shots"].as_array().unwrap())
        {
            let ids = |s: &Value| {
                s["segments"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|v| v["ref"].as_str().map(str::to_owned))
                    .collect::<BTreeSet<_>>()
            };
            if ids(a) != ids(b) {
                return Err("不可增删镜内主体");
            }
        }
        doc["beats"][self.beat] = next["beat"].clone();
        plan["tasks"][self.task] = next["task"].clone();
        translated["blocks"][self.row] = next["render"].clone();
        if let Some((i, s)) = &self.speech {
            self.insert(&mut doc, &mut plan, *i, s, &next["speech"])?;
        }
        docs.insert(self.writer, doc);
        docs.insert(self.director, plan);
        docs.insert(self.batch, translated);
        Ok(
            json!({"block_index":self.task+1,"beat_id":self.beat+1,"paths":patch["edits"].as_array().unwrap().iter().map(|v|&v["path"]).collect::<Vec<_>>()}),
        )
    }
}
