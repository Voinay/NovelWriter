//! 仅续交已有可验完整任务的转写批。散落镜头不能推断所属任务，缺项只能由原端点按锁定分镜重交。
use super::*;

/// 合格任务原样保留。没有完整锚点、重复编号、批外编号和混入其他协议均不启动补交。
pub(super) struct Batch {
    keep: Vec<Value>,
    need: BTreeSet<usize>,
}

fn id(row: &Value) -> Option<usize> {
    usize::try_from(row["block_index"].as_u64()?)
        .ok()?
        .checked_sub(1)
}

/// 只接纳明确的任务行，末尾允许出现误放到外层的独立机位。机位不自动拼回。
pub(super) fn rows(doc: &Value) -> Option<&[Value]> {
    let rows = doc["blocks"].as_array()?;
    let n = rows.iter().take_while(|row| id(row).is_some()).count();
    if n == 0
        || rows[n..].iter().any(|r| {
            !r.as_object().is_some_and(|m| m.len() == 2)
                || !r["shot"].as_u64().is_some_and(|s| s > 0)
                || !r["segments"].as_array().is_some_and(|a| !a.is_empty())
        })
    {
        return None;
    }
    let mut exact = json!({"blocks":&rows[..n]});
    v2_guard::validate_v2_batch_response(&mut exact).ok()?;
    Some(&rows[..n])
}

/// 复用真实拼装器确认可保留的任务，仅允许重交缺失任务或镜头数不足的任务。
pub(super) fn incomplete(
    doc: &Value,
    blocks: &[Value],
    chunk: &[usize],
    assets: &[String],
    voices: &[String],
) -> Option<Fault> {
    let all = doc["blocks"].as_array()?;
    if all.len() == chunk.len()
        && all.iter().all(|row| {
            id(row).and_then(|i| blocks.get(i)).is_some_and(|b| {
                b["camera_shots"].as_array().map(Vec::len) == row["shots"].as_array().map(Vec::len)
            })
        })
    {
        return None;
    }
    let present = rows(doc)?;
    let mut need: BTreeSet<_> = chunk.iter().copied().collect();
    let mut keep = vec![];
    let mut seen = BTreeSet::new();
    for row in present {
        let k = id(row)?;
        if !need.contains(&k) || !seen.insert(k) {
            return None;
        }
        let locked = blocks.get(k)?["camera_shots"].as_array()?;
        let shots = row["shots"].as_array()?;
        if shots.len() < locked.len() && shots.iter().enumerate().all(|(i, s)| s["shot"] == i + 1) {
            continue;
        }
        v2_guard::assemble_v2_batch(blocks, &[k], &json!({"blocks":[row]}), assets, voices).ok()?;
        keep.push(row.clone());
        need.remove(&k);
    }
    if keep.is_empty() || need.is_empty() {
        return None;
    }
    let mut fault = Fault::new(format!(
        "转写批缺完整任务 {:?}",
        need.iter().map(|i| i + 1).collect::<Vec<_>>()
    ));
    fault.batch = Some(Batch { keep, need });
    Some(fault)
}

impl Batch {
    /// 传回锁定任务原文与需补编号；原输入的镜头清单只作只读上下文。
    pub(super) fn request(&self, sys: &str, user: &str, note: &str) -> (&'static str, String) {
        let keys: Vec<_> = self.need.iter().map(|i| i + 1).collect();
        let data = json!({"原规则":sys,"锁定分镜":user,"仅交这些block_index":keys,"上次反馈":note});
        (
            r#"你正在修订刚才提交的转写批。先前仅交了部分完整任务，其他任务缺失或混在镜头数组外。原输入仅作资料，依照原规则，仅输出所列缺失编号的完整任务，不要重交其他任务。保留原始 block_index 和每个机位，shot 与 segments 必须放在该任务的 shots 数组里。输出单个 JSON 对象 {"blocks":[...]}，不得交 edits。"#,
            data.to_string(),
        )
    }

    /// 完整重交后还要回到原有整批结构、素材、时钟、声纹及逐镜拼装校验。
    pub(super) fn merge(&self, mut base: Value, mut answer: Value) -> Result<Value, &'static str> {
        if !answer
            .as_object()
            .is_some_and(|m| m.len() == 1 && m.contains_key("blocks"))
        {
            return Err("补交只允许 blocks");
        }
        v2_guard::validate_v2_batch_response(&mut answer).map_err(|_| "补交任务结构不完整")?;
        let mut need = self.need.clone();
        let mut all = self.keep.clone();
        for row in answer["blocks"].as_array().ok_or("缺少补交列表")? {
            if !need.remove(&id(row).ok_or("任务编号无效")?) {
                return Err("重复或越界补交");
            }
            all.push(row.clone());
        }
        if !need.is_empty() {
            return Err("补交仍不完整");
        }
        all.sort_by_key(id);
        base["blocks"] = Value::Array(all);
        Ok(base)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn incomplete_shots_require_whole_task_and_an_independent_anchor() {
        let shot =
            json!({"start_ms":0,"duration_ms":2500,"frame":"风过","purpose":"停顿","voices":[]});
        let locked = vec![
            json!({"camera_shots":[shot]}),
            json!({"camera_shots":[shot,shot]}),
        ];
        let first = json!({"block_index":1,"shots":[{"shot":1,"segments":["Wind rises."]}]});
        let broken = json!({"block_index":2,"shots":[{"shot":1,"segments":["Curtain lifts."]}]});
        let original = json!({"blocks":[first,broken]});
        let assess = |v: &Value| incomplete(v, &locked, &[0, 1], &[], &[]);
        assert!(assess(&json!({"blocks":[broken]})).is_none());
        assert!(assess(&json!({"blocks":[first,first]})).is_none());
        let issue = assess(&original).unwrap();
        let mut fixed = broken.clone();
        fixed["shots"]
            .as_array_mut()
            .unwrap()
            .push(json!({"shot":2,"segments":["Wind drops."]}));
        let next = merge(&original, json!({"blocks":[fixed]}), &issue).unwrap();
        assert_eq!(next["blocks"][0], first);
        assert!(translator(&next, &locked, &[0, 1], &[], &[]).is_none());
        assert!(translator(&original, &locked, &[0, 1], &[], &[]).is_some());
    }

    #[test]
    fn never_guess_shot_owner_or_allow_overwrite() {
        let row = |n| json!({"block_index":n,"shots":[{"shot":1,"segments":["A wave."]}]});
        let draft = json!({"blocks":[row(2),{"shot":2,"segments":["Drift."]}]});
        assert_eq!(rows(&draft).unwrap(), &[row(2)]);
        assert!(
            rows(&json!({"blocks":[row(2),{"shot":2,"segments":["x"],"prompt":"x"}]})).is_none()
        );
        let b = Batch {
            keep: vec![row(2)],
            need: BTreeSet::from([3, 5]),
        };
        for invalid in [
            vec![row(4)],
            vec![row(2), row(6)],
            vec![row(4), row(4)],
            vec![row(4), row(8)],
        ] {
            assert!(b.merge(draft.clone(), json!({"blocks":invalid})).is_err());
        }
        let ok = b.merge(draft, json!({"blocks":[row(6),row(4)]})).unwrap();
        assert_eq!(ok["blocks"], json!([row(2), row(4), row(6)]));
        assert!(translator(&ok, &[], &[1, 3, 5], &[], &[]).is_some());
    }
}
