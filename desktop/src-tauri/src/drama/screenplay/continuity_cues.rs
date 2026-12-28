//! 从已锁拍表定位值得回看的尝试与回指。仅发送拍号，不预测指代对象、改写剧情或增加审核门槛。
use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;

// 只取动作里的受阻或重试信号。对白里的“我不行”可能是推辞，不能据此推断行动失败。
static ATTEMPT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)未能|未果|未遂|落空|失败|扑空|徒劳|白费|(?:没能|没法|无法|未曾)\S{1,6}|(?:够|够得|碰|按|打|抓|拿|推|拉|打捞|接|递|搬|拨|拧|拔|挤|跳|迈|伸|抬|跨|说|问|喊)不(?:到|着|开|动|进|出|起|上|过|通)|再试|重试|又试|\b(?:fail(?:s|ed)? to|could not|couldn't|out of reach|tries again|second attempt)\b").unwrap()
});

// 只看原作或动作中的明确指示语，不以物名相同、左右方向或同一场景推断是同一件物品。
static REFERENT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:原来|先前|刚才|原先)那|(?:同一|这|那)(?:件|块|枚|盏|台|柄|瓶|面|朵|颗|根|扇|张|把|支|串|副|封|辆|本|条|只|艘|双|顶|杯)|原物|先前的|\b(?:the same|that very|the original)\b").unwrap()
});

/// 导演和终审使用相同的定位。索引是剧本拍号，和任务内镜号无关。
pub(super) fn brief(doc: &Value) -> String {
    let mut attempts = vec![];
    let mut objects = vec![];
    for (i, b) in doc["beats"].as_array().into_iter().flatten().enumerate() {
        let action = b["action"].as_str().unwrap_or("");
        let source = b["source"].as_str().unwrap_or("");
        if attempts.len() < 5 && ATTEMPT.is_match(action) {
            attempts.push(i + 1);
        }
        if objects.len() < 5 && (REFERENT.is_match(source) || REFERENT.is_match(action)) {
            objects.push(i + 1);
        }
    }
    let mut cues = String::new();
    if !attempts.is_empty() {
        cues.push_str(&format!("拍{attempts:?}若有重试，前次真正受阻在哪里？后来的改变是否作用于同一个障碍？留意反应、策略或外界变化。\n"));
    }
    if !objects.is_empty() {
        cues.push_str(&format!("拍{objects:?}若指向先前同一物件，回看首次出现的持有人、附着点与状态。转场、局部特写或换视角勿擅增副本。\n"));
    }
    if cues.is_empty() {
        cues
    } else {
        format!("【仅供回看，拍号不代表有错】{cues}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn locate_without_forcing_an_outcome_or_exposing_hidden_facts() {
        let doc = json!({"beats":[
            {"action":"老人拧不开瓶盖。","withhold":"保密身份"},
            {"action":"她拿来一块布。","source":"她递来那条手巾。"},
            {"action":"He tries again."},
            {"action":"She turns the same envelope over."}
        ]});
        let copy = doc.clone();
        let msg = brief(&doc);
        assert!(msg.contains("拍[1, 3]") && msg.contains("拍[2, 4]"));
        assert!(!msg.contains("保密身份"));
        assert_eq!(doc, copy);
        let ep = json!({"director_version":super::super::VERSION,"screenplay":doc});
        assert!(super::super::source_context(&ep, "").contains(&msg));
        assert!(super::super::source_context(&json!({"screenplay":doc}), "").is_empty());
    }

    #[test]
    fn no_new_obligations_for_parallel_action_dialogue_or_similar_objects() {
        let doc = json!({"beats":[
            {"action":"她侧过脸。","lines":[{"line":"再试一次？我够不到。"}]},
            {"action":"两位顾客各提一个箱子，背向离开。"},
            {"action":"她看向画面右边。他从反打左边入画。","audience":"她以为上一次失败了。"}
        ]});
        assert!(brief(&doc).is_empty());
        assert!(
            brief(&json!({"beats":vec![json!({"action":"未能打开。"});40]}))
                .contains("[1, 2, 3, 4, 5]")
        );
    }
}
