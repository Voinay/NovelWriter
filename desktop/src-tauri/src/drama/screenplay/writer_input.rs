//! 仅在编剧返回边界适配完整拍表。不补文、不猜顺序，原文和对白仍由剧本校验。
use super::required;
#[cfg(test)]
use serde_json::json;
use serde_json::Value;

fn beat(v: &Value) -> bool {
    ["scene", "source", "action", "audience"]
        .iter()
        .all(|key| required(v, key).is_ok())
        && v.get("lines").is_none_or(Value::is_array)
        && [
            "beats",
            "tasks",
            "camera_shots",
            "episode_outline",
            "voice_policy",
        ]
        .iter()
        .all(|k| v.get(k).is_none())
}

/// 单元素数组可能已由协议层拆成对象。正规剧本对象连同可选创作字段原样保留。
pub(super) fn prepare(doc: &mut Value) -> Result<(), String> {
    crate::drama::output_rows::envelope(
        doc,
        "beats",
        beat,
        "编剧缺少完整拍表，每拍需要 scene、source、action、audience，不能混用角色表或导演任务",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::novel::json_parser::extract_json_payload;

    #[test]
    fn wrap_only_complete_beats_and_keep_regular_fields() {
        let b = json!({"scene":"车站","action":"她上车","source":"上车","audience":"告别","withhold":"去向","evidence_from":"action"});
        let mut regular = json!({"beats":[b],"episode_outline":"出发","custom":{"lens":"自由"}});
        let original = regular.clone();
        prepare(&mut regular).unwrap();
        assert_eq!(regular, original);
        for raw in [json!([b]), json!([b, b])] {
            let mut v = extract_json_payload(&raw.to_string()).unwrap();
            prepare(&mut v).unwrap();
            assert_eq!(v["beats"], raw);
            assert!(v.get("episode_outline").is_none());
            assert!(super::super::script(&mut v, "无此引文", 18).is_err());
        }
        for mut invalid in [
            json!([]),
            json!([b,{"name":"角色"}]),
            json!([b, null]),
            json!({"scene":"室内","source":"门","action":"关门","audience":" ","lines":[]}),
            json!({"tasks":[b]}),
            json!({"beats":[]}),
            json!([{"name":"甲","role":"乙"}]),
        ] {
            assert!(prepare(&mut invalid).is_err());
        }
    }
}
