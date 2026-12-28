//! 对单个角色的轨迹做有限的语义区分。明确落空的尝试可以成立，缺少位移证据仍应提示。
use regex::Regex;
use std::sync::LazyLock;

static MISS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"(?i)仍有(?:可见|明显|清晰)?(?:空隙|间隙)|(?:空隙|间隙|距离)(?:仍|始终)?未(?:消失|闭合|缩小)|(?:仍|始终)隔空|(?:未|没有|不)(?:发生|进入)?(?:实体|直接)?接触|(?:未|没有|不|没能|无法)(?:抓住|握住|扣住|抓紧|握紧|扣紧|按住|压住|贴住|相触|相抵)|(?:始终|仍)相隔|(?:without|never|not) (?:making contact|touching|touches?|grabbing)|gap (?:remains|stays) open|(?:但|仍|始终|保持)留缝|隔空(?:指|瞄准|示意)|(?:保留|保持|留有)[^。；，]{0,16}(?:空隙|间隙)|位置仍分离|(?:视线|目光)[^。；，]{0,10}(?:移向|直达|越过|望向)|够不到|差.{1,5}(?:即|便|就)?(?:收回|回收|缩回)|(?:未|没|无法|不)(?:能)?(?:触及|接触|够到|抓到)|够不着|(?:仍|始终)?(?:没有|未|没|不)(?:曾|能)?(?:碰到|碰上|碰触|触碰|接触到|触到|碰(?:[^撞触到上]|$)|触(?:[^发动觉感]|$))|falls? short|out of reach|points? from afar"
).unwrap()
});
static CONTACT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)靠实|初触|相触|相抵|触到|贴住|抓住|握住|扣住|抓紧|握紧|扣紧|击中|碰到|撞上|碰上|触及|接触|抓到|够到|按住|压住|碰触|贴合|相撞|相碰|相接|触碰|挨上|\b(?:grabs?|touches?|catches|hits?)\b",
    )
    .unwrap()
});

/// 同一次交互的非接触证据。辅助字段只能佐证意图，不能推翻轨迹中已经发生的接触。
pub(super) enum Separation {
    Expected,
    Contradicted,
    Unclear,
}

/// 观察与实际接触分别判断，后续发生碰撞仍需告警。
pub(super) fn separation(traj: &str, range: &str, relative: &str) -> Separation {
    static LOOK: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)视线|目光|注视|凝视|\b(?:gaze|eyeline|looks? at)\b").unwrap()
    });
    if CONTACT.is_match(&MISS.replace_all(traj, " ")) {
        return Separation::Contradicted;
    }
    if MISS.is_match(traj)
        || (!traj.is_empty() && (MISS.is_match(range) || MISS.is_match(relative)))
        || (LOOK.is_match(traj) && LOOK.is_match(range))
    {
        Separation::Expected
    } else {
        Separation::Unclear
    }
}

/// 排除否定的接近词，再查同一参与者的实际移动，不能只靠“接”字证明可达。
pub(super) fn has_path(traj: &str, verbs: &[&str]) -> bool {
    static NEG: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"(?i)够不到|够不着|(?:没有|未能|无法|未|不)(?:接近|靠近|探近|进到|够到|碰到|(?:蹬地)?弹起|跃起|起跳|跳|腾起)|(?:cannot|can't|not|never) (?:approach|reach|move closer)"
    ).unwrap()
    });
    let positive = NEG.replace_all(traj, " ").to_ascii_lowercase();
    verbs.iter().any(|v| positive.contains(v))
}

/// 旧编剧契约使用 path，兼容原始计划、包含空值的历史任务与手工导入。
pub(super) fn trajectory(link: &serde_json::Value) -> &str {
    ["trajectory", "path"]
        .iter()
        .find_map(|k| link[*k].as_str().map(str::trim).filter(|s| !s.is_empty()))
        .unwrap_or("")
}

/// 投影到共用的轨迹字段。若两份实质内容并存则保留原值，不将矛盾的轨迹拼在一起。
pub(super) fn normalize(task: &mut serde_json::Value) {
    for link in task
        .get_mut("spatial_interactions")
        .and_then(serde_json::Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        if link["path"].as_str().is_some_and(|s| !s.trim().is_empty())
            && (link["trajectory"].as_str().unwrap_or("").trim().is_empty()
                || link["path"] == link["trajectory"])
        {
            if let Some(o) = link.as_object_mut() {
                if let Some(path) = o.remove("path") {
                    o.insert("trajectory".into(), path);
                }
            }
        }
    }
}

/// 证据只在当前轨迹连续动作之间传递。动作发生在落点之前，未成功、松脱、换句不能借用后续落点。
#[derive(Default)]
pub(super) struct PathEvidence {
    pub(super) local: bool,
    pub(super) carried: bool,
}

/// 同一步或紧邻下一步配对位移与落点。跳跃可间隔一段纯轨迹说明。持续接触的高差变化须先有抓握、再升降、最后仍握持。
pub(super) fn observe(text: &str) -> PathEvidence {
    static MOVE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"(?i)[左右前后侧]滚|滚向|滚到|滚动|滚开|蹬地|弹起|跃起|纵身|起跳|腾起|[左右前后侧]侧?[轻回]?[倾靠]|轻靠|倾身|俯身|俯下|lean(?:s|ing)?|roll(?:s|ing)?|leap(?:s|ing)?"
    ).unwrap()
    });
    static END: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"(?i)坐(?:定|稳)|落(?:座|到|在|于|地|稳)|着地|相挨|压进|相贴|贴实|轻触|贴住|回抵|(?:触|碰)[^发动觉感及碰撞空]|lands? on|against"
    ).unwrap()
    });
    static SHORT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?:俯身|前倾|向前|跃起|俯下).{0,16}(?:碰|触[^发动觉感]|贴|落向|压)").unwrap()
    });
    // 仅在同一条轨迹内连接起跳与落点。中间仅容许无新主语、无新动作的弧线说明。
    static LAUNCH: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"蹬地|弹起|腾起|起跳|跃起|跃入|跃上|跳起|跳上|跳入|蹦起|蹦上|向上蹦|纵身")
            .unwrap()
    });
    static ARC: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(?:沿|呈|划出|划过)?(?:一条|一道)?(?:短|小|低|浅)?(?:弧线?|抛物线)$").unwrap()
    });
    static TOUCHDOWN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(?:双脚|双足|脚尖|前爪|四肢)?(?:落(?:垫|台|座|地|稳)|落(?:入|在|于|到).{0,12}(?:面|台|垫|座|板|地|梁|沿|岸|阶|顶|坡|怀中)|着地|站稳|坐稳)").unwrap()
    });
    static LEAN: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?:向|往|朝)?[左右前后侧]侧?轻?靠实").unwrap());
    static GRIP: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"(?i)捞稳|承重蹬|压住|按住|贴合|[手指掌]压|抓(?:住|紧)|扣(?:住|紧)|握(?:住|紧)|\bgrips?\b"
    ).unwrap()
    });
    static RELEASE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)松开|松手|放开|脱手|断开|丢下|release|lets? go").unwrap()
    });
    static LIFT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)离地|抬升|拖起|拉起|下沉|坠下|lifted|pulled (?:up|down)").unwrap()
    });
    static HOLD: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(?:继续|仍|始终|保持).{0,6}(?:抓|扣|压|握|攥)|still (?:grip|hold)")
            .unwrap()
    });
    static FAILED: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"(?i)未|没|无法|不能|并非|失败|落空|够不着|差一点|远处|隔岸|禁止|不(?:弹|跃|蹬|蹦|初触|敢|曾|再|愿|去|肯|会|向|往|滚|落|靠|倾|动|可|相|挨|贴|碰|到|着|接触|抓|压|坐|抬|离)|\b(?:not|never|cannot|misses|fails)\b"
    ).unwrap()
    });
    let mut result = PathEvidence::default();
    for sentence in text.split(['。', '；', '！', '？', ';', '!', '?']) {
        let (mut launched, mut arc) = (false, false);
        let (mut moved, mut held, mut lifted) = (false, false, false);
        for phase in sentence
            .split(['→', '，', ',', '、'])
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if FAILED.is_match(phase) || RELEASE.is_match(phase) || MISS.is_match(phase) {
                (launched, arc) = (false, false);
                (moved, held, lifted) = (false, false, false);
                continue;
            }
            result.local |=
                LEAN.is_match(phase) || ((launched || arc) && TOUCHDOWN.is_match(phase));
            arc = launched && ARC.is_match(phase);
            launched = LAUNCH.is_match(phase);
            if lifted && HOLD.is_match(phase) {
                result.carried = true;
            }
            if held && LIFT.is_match(phase) {
                lifted = true;
            }
            let grip = GRIP.is_match(phase);
            held |= grip;
            let movement = MOVE.find(phase);
            let from = if moved {
                Some(0)
            } else {
                movement.map(|m| m.end())
            };
            result.local |= grip
                || SHORT.is_match(phase)
                || from.is_some_and(|start| {
                    let tail = &phase[start..];
                    END.is_match(tail) || CONTACT.is_match(tail)
                });
            moved = movement.is_some();
        }
    }
    result
}

#[test]
fn aliases_preserve_noncontact_and_unreachable_targets() {
    use serde_json::json;
    let mut t = json!({"spatial_interactions":[{"actor_node":"A","target_node":"B","path":"朝前倾，保持一道空隙","contact_possible":false}]});
    let check = |t: &serde_json::Value| {
        super::prompt_load_guard::check_spatial_contradictions(
            t["spatial_interactions"].as_array().unwrap(),
            &[],
        )
    };
    assert!(check(&t).is_empty());
    normalize(&mut t);
    assert!(check(&t).is_empty());
    assert_eq!(
        t["spatial_interactions"][0]["trajectory"],
        "朝前倾，保持一道空隙"
    );
    t["spatial_interactions"][0]["trajectory"] = json!("保持一道空隙，随后抓住他");
    assert!(!check(&t).is_empty());
    t["spatial_interactions"][0]["contact_possible"] = json!(true);
    t["spatial_interactions"][0]["trajectory"] = json!("只俯身观望，够不到桌面");
    assert!(!check(&t).is_empty());
    t["spatial_interactions"][0]["trajectory"] = json!("俯身按住桌面");
    assert!(check(&t).is_empty());
    t["spatial_interactions"][0]["interaction_range"] = json!("far");
    assert!(!check(&t).is_empty());
}

/// “前上方”可指身边的物件。仅在文字明确可达且轨迹有对应短距离动作时认可。
pub(super) fn reachable_offset(elev: &str, range: &str, traj: &str, local: bool) -> bool {
    static NEAR: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(前倾|俯身|伸手|踮脚)(?:即可|就可|可)(?:达|及|触及|够到)").unwrap()
    });
    static INCOMPATIBLE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)楼|桥|高台|高处|地面|层|米|远|隔|不在|无法|不可|够不到|level|distant|far|out_of_reach").unwrap()
    });
    (elev.contains("上方") || elev.contains("下方"))
        && !INCOMPATIBLE.is_match(&format!("{elev} {range}"))
        && NEAR.captures(elev).is_some_and(|m| traj.contains(&m[1]))
        && local
}

#[test]
fn near_offsets_and_misses_still_require_consistent_paths() {
    use serde_json::json;
    let check = |contact, elev: &str, range: &str, path: &str| {
        let link = json!({"actor_node":"A","target_node":"B","contact_possible":contact,
            "elevation_relation":elev,"interaction_range":range,"trajectory":path});
        super::prompt_load_guard::check_spatial_contradictions(&[link], &[])
    };
    for path in ["前移但留缝", "与物件仍有空隙"] {
        assert!(check(false, "上方", "未到接触距离", path).is_empty());
        assert!(!check(false, "上方", "未到接触距离", &format!("{path}→又触到外沿")).is_empty());
    }
    let jump = "地面→蹬地弹起→短弧落于平台";
    assert!(check(true, "下方", "直接接触", jump).is_empty());
    assert!(!check(true, "下方", "直接接触", "没有弹起→仍在下方").is_empty());
    let path = "前倾触到边沿→再后退";
    assert!(check(true, "前上方，前倾可达", "接触", path).is_empty());
    for e in ["二楼上方，前倾可达", "上方数米，前倾可达", "上方"] {
        assert!(!check(true, e, "接触", path).is_empty());
    }
    for path in ["朝右轻靠→边缘初触即停，不带动对方", "向左侧倾→两人靠实"]
    {
        assert!(check(true, "同层", "接触", path).is_empty());
        assert!(!check(true, "同层", "远处", path).is_empty());
    }
    assert!(!check(true, "同层", "接触", "向左侧倾→没有靠实").is_empty());
}

#[test]
fn phase_order_scope_and_failure_are_significant() {
    use super::spatial_checks::{check_spatial_contradictions as check, weight};
    use serde_json::json;
    assert!(observe("从坐姿前倾→额头触门边→回正").local);
    assert!(observe("侧倾→肩膀相抵").local);
    assert!(!observe("坐稳→伸腰→向左侧倾").local);
    assert!(!observe("向左轻靠→停下。两人相触").local);
    assert!(!observe("前倾→触发警报").local);
    assert!(!observe("侧倾→未触到对方").local);
    let high = |p: &str| {
        check(
            &[json!({"actor":"甲","target":"乙","contact_possible":true,
        "elevation_relation":"上方","interaction_range":"抓握","trajectory":p})],
            &[json!({"subject":"甲的同伴","direction":"跳下"})],
        )
    };
    assert!(high("握紧扶手→双脚离地→仍抓紧扶手").is_empty());
    for p in [
        "双脚离地→抓紧扶手",
        "抓紧扶手→松手→离地→仍抓着",
        "抓紧扶手→没能离地→仍握着",
    ] {
        assert!(!high(p).is_empty(), "{p}");
    }
    let gap = |p: &str| check(&[json!({"contact_possible":false,"trajectory":p})], &[]);
    assert!(gap("向上伸→间隙未闭合").is_empty());
    assert!(gap("仍隔空→未抓住").is_empty());
    assert_eq!(weight(&gap("位置未知")[0].0), 0);
    assert_eq!(weight(&gap("仍隔空→随后抓住对方")[0].0), 2);
}

#[test]
fn pair_launch_and_landing_only_through_a_flight_path() {
    use serde_json::json;
    for text in [
        "岸边蹬地→向上跃入平台→落垫收脚→站稳",
        "弹起→短弧→落入高台右半面",
        "地面→向上蹦→落在台阶并站稳",
        "起跳→沿一道抛物线→双脚落在木板上",
        "目光稍移→主动向左靠实→停住",
    ] {
        assert!(observe(text).local, "{text}");
        let link = json!({"actor_node":"A","target_node":"B","contact_possible":true,
            "interaction_range":"远处","trajectory":text});
        let hits = super::spatial_checks::check_spatial_contradictions(&[link], &[]);
        assert!(
            hits.iter()
                .any(|(k, _)| k.starts_with("spatial_distant_contact")),
            "{text}"
        );
    }
    let across = json!({"actor_node":"A","target_node":"B","contact_possible":true,
        "interaction_range":"远处","trajectory":"助跑起跳→跨过水沟→双脚落在对岸"});
    assert!(super::spatial_checks::check_spatial_contradictions(&[across], &[]).is_empty());
    for text in [
        "弹起→短弧→没有落在平台",
        "向上蹦→另一人落在台阶",
        "没能向上蹦→落在台阶",
        "向上蹦→未落在台阶",
        "向上蹦",
        "弹起→另一人抬手→落入木台",
        "弹起→短弧→同伴落在台面",
        "弹起→短弧→停顿→落入垫面",
        "弹起→短弧→落入困境",
        "跃起。落入垫面",
        "从未向左靠实",
        "始终留缝，向左轻靠",
    ] {
        assert!(!observe(text).local, "{text}");
    }
}

#[test]
fn visible_clearance_does_not_cancel_later_contact() {
    assert!(matches!(
        separation("伸手后仍有可见间隙", "", ""),
        Separation::Expected
    ));
    assert!(matches!(
        separation("仍有明显空隙→再抬手碰到目标", "", ""),
        Separation::Contradicted
    ));
}
