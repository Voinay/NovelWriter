//! 生成可拍性复核。使用现有事件和接力关系，只提示风险，不代替动作时序、切镜或素材门禁。
use serde_json::Value;
pub(super) mod motion;
mod transfer;
pub(super) mod visual;
use motion::{chain_size, unsupported_grips};

fn field<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("").trim()
}

fn items<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v.get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
}

fn has(s: &str, terms: &[&str]) -> bool {
    terms.iter().any(|t| s.contains(t))
}

/// 返回待核对因素和建议。一个复杂事件仍为一个事件，不能由此推断内部切点。
pub(super) fn assess(blocks: &[Value], index: usize) -> (Vec<String>, Vec<String>, u32) {
    let block = &blocks[index];
    let mut factors = Vec::new();
    let mut suggestions = Vec::new();
    for ev in items(block, "physical_events") {
        let count = chain_size(field(ev, "description"));
        if count < 4 {
            continue;
        }
        let id = field(ev, "event_id");
        let id = if id.is_empty() { "event" } else { id };
        factors.push(format!("dense_event_chain:{id}:{count}"));
        suggestions.push(format!(
            "事件 {id} 多次变换动作。明确各次接触和落点，移开次要并行表演，保持受保护动作连续。"
        ));
    }
    let mut score = u32::from(!factors.is_empty());
    if let Some((start, end)) = motion::handoff_window(block, action_body(block)) {
        factors.push(format!("support_time_gap:{start}-{end}"));
        suggestions.push(format!("{start}秒动作结束至{end}秒切镜之间可能来不及换手。留出可见的承重交接，后移切点或精简次要插镜，勿切断动作并同步更新切点。"));
        score += 1;
    }
    for (from, to) in transfer::windows(block) {
        factors.push(format!("support_window:{from}:{to}"));
        suggestions.push(format!("本任务{}–{}秒（共{}秒）有单手承重、另一手松开再操作。核对支点先稳定、释放后再接触新目标，保留可见落点。", from as f64 / 1000., to as f64 / 1000., (to-from) as f64 / 1000.));
    }
    score += motion::review_hands(block, action_body(block), &mut factors, &mut suggestions);
    score += visual::review_direction(block, &mut factors, &mut suggestions);
    let grips = unsupported_grips(block);
    if !grips.is_empty() {
        score += 1;
    }
    for actor in grips {
        factors.push(format!("support_transition:{actor}"));
        suggestions.push(format!(
            "核对{actor}双手发力前物件由何处承重。拍清支撑转换或持续夹持位置，勿凭空增加装备。"
        ));
    }
    if let Some(view) = constrained_view(block) {
        for (position, (i, child)) in children(blocks, index).enumerate() {
            let n = child["block_index"].as_u64().unwrap_or(i as u64 + 1);
            factors.push(format!("relay_exit_view:{n}"));
            suggestions.push(format!("{view}收尾将被第{n}镜继承。核对能否从同视点起拍，必要时在动作结束后回到可见支点与姿态的构图。"));
            score += u32::from(position == 0);
        }
    }
    if ambiguous_effect(block) {
        score += 1;
        factors.push("abstract_effect_unanchored".into());
        suggestions
            .push("说明感知效果依附的表面或介质、相对尺度与亮度变化；保留原作实体的材质和体积。".into());
    }
    (factors, suggestions, score)
}

// 以重映射后的实际父键为准，仅蓝图或无键旧数据回退到显式序号。
fn children(blocks: &[Value], index: usize) -> impl Iterator<Item = (usize, &Value)> {
    let parent = &blocks[index];
    let number = parent["block_index"].as_u64().unwrap_or(index as u64 + 1);
    blocks
        .iter()
        .enumerate()
        .skip(index + 1)
        .filter(move |(_, next)| {
            if next["continuity_mode"] != "continue_tail" {
                return false;
            }
            let key = field(next, "relay_from_block_key");
            if key.is_empty() {
                return next["relay_from_block_index"].as_u64() == Some(number);
            }
            field(parent, "row_id") == key || field(parent, "block_key") == key
        })
}

fn action_body(b: &Value) -> &str {
    let prompt = field(b, "prompt");
    let body = prompt
        .split_once("detailed_description:")
        .map_or(prompt, |(_, body)| body);
    body.split("overall_soundscape:").next().unwrap_or("")
}

fn constrained_view(b: &Value) -> Option<&'static str> {
    let text = format!(
        "{} {} {}",
        field(b, "camera_movement"),
        field(b, "camera"),
        action_body(b)
    )
    .to_lowercase();
    // 摄影指令也常写作“切入…视点”。只识别切到某视点的短语，避免把地点说明当成切换。
    let text = text
        .split_inclusive(['。', '，', '；', ',', ';'])
        .map(|clause| {
            if clause.contains("视点")
                && has(clause, &["转", "切入", "切至", "切到"])
                && !clause.contains("客观")
            {
                clause.replace("视点", "主观视点")
            } else {
                clause.to_owned()
            }
        })
        .collect::<String>();
    let views: &[(&str, &[&str])] = &[
        (
            "主观",
            &[
                "主观",
                "第一视点",
                "感知视点",
                "第一人称",
                "内视角",
                "pov",
                "point of view",
                "’s view",
                "'s view",
            ],
        ),
        (
            "俯视",
            &[
                "垂直俯拍",
                "正俯拍",
                "鸟瞰",
                "top-down",
                "bird's-eye",
                "directly overhead",
            ],
        ),
        (
            "局部",
            &["大特写", "极近特写", "微距", "extreme close", "macro shot"],
        ),
        (
            "常规视点",
            &[
                "回到侧",
                "切回侧",
                "回到中景",
                "拉回全景",
                "退回中景",
                "切回中景",
                "客观机位",
                "拉回中景",
                "切回全景",
                "切回客观",
                "回到客观",
                "切回同轴",
                "切回同侧",
                "cut to the same-side",
                "cut back to the same-side",
                "cut to a same-side",
                "return to a side",
                "side view",
                "side-on",
                "pull back to reveal",
                "pulls back to reveal",
                "side profile",
                "wide shot",
                "medium shot",
                "third-person",
                "external view",
            ],
        ),
    ];
    views
        .iter()
        .filter_map(|(kind, terms)| {
            terms
                .iter()
                .filter_map(|s| text.rfind(s))
                .max()
                .map(|p| (p, *kind))
        })
        .max_by_key(|(p, _)| *p)
        .map(|(_, kind)| kind)
        .filter(|kind| *kind != "常规视点")
}
/// 在完整任务序列上反查真正的接力子镜，跨批次只带入构图和可见支点，不复制后续剧情。
pub(super) fn with_openings(blocks: &[Value], index: usize, mut item: Value) -> Value {
    visual::add_context(blocks, index, &mut item);
    super::screenplay::add_context(&blocks[index], &mut item);
    // Pass-2B 和终审共用。全局光色基调不能替代本镜的风格切换指令。
    for key in ["lighting", "transition"] {
        let text = field(&blocks[index], key);
        if !text.is_empty() {
            item[key] = Value::String(text.to_owned());
        }
    }
    let openings: Vec<_> = children(blocks, index)
        .map(|(i, next)| {
            let mut opening = serde_json::json!({"block_index":i+1});
            for key in ["camera", "shot_size", "screen_direction"] {
                let text = field(next, key);
                if !text.is_empty() {
                    opening[key] = Value::String(text.chars().take(64).collect());
                }
            }
            for key in ["characters", "weapons_props"] {
                let visible: Vec<_> = items(&next["entry_state"], key)
                    .iter()
                    .filter_map(Value::as_str)
                    .take(4)
                    .map(|s| Value::String(s.chars().take(48).collect()))
                    .collect();
                if !visible.is_empty() {
                    opening[key] = Value::Array(visible);
                }
            }
            opening
        })
        .collect();
    if !openings.is_empty() {
        item["relay_openings"] = Value::Array(openings);
    }
    item
}

// 仅复核抽象路径的视觉表达，不把故事里的实体光源一概视为特效错误。
fn ambiguous_effect(block: &Value) -> bool {
    let body = action_body(block);
    let text = if body.is_empty() {
        items(block, "physical_events")
            .iter()
            .map(|ev| field(ev, "description"))
            .collect::<Vec<_>>()
            .join("。")
    } else {
        body.to_owned()
    };
    text.to_ascii_lowercase()
        .split(['。', '！', '？', '.', '!', '?', '\n'])
        .any(|s| {
            let abstract_path = has(
                s,
                &[
                    "受力线",
                    "受力路径",
                    "能量轨迹",
                    "力场线",
                    "感知轨迹",
                    "应力线",
                    "force path",
                    "load path",
                    "stress line",
                    "energy trail",
                    "field line",
                ],
            );
            let anchor = has(
                s,
                &[
                    "表面",
                    "附着",
                    "贴着",
                    "沿着",
                    "边缘",
                    "纹理",
                    "贴地",
                    "空气中",
                    "surface",
                    "along ",
                    "across ",
                    "on the ",
                    "on its ",
                    "in the air",
                ],
            );
            let quality = has(
                s,
                &[
                    "细如",
                    "纤细",
                    "明暗",
                    "反光",
                    "薄光",
                    "淡光",
                    "渐隐",
                    "闪烁",
                    "微光",
                    "光晕",
                    "涟漪",
                    "hairline",
                    "thin ",
                    "highlight",
                    "shimmer",
                    "faint ",
                    "glint",
                    "flicker",
                    "fade",
                    "ripple",
                ],
            );
            abstract_path && !(anchor && quality)
        })
}

/// 将复核约束交给原有模型阶段，不额外产生模型请求或固定分镜模板。
pub(super) const PLAN: &str = "高风险任务按可见结果组织，区分主动作与旁人独立操作，分别记录起止和结果，不把多人的并行动作塞成一个事件。可移的说明和反应安排在受力前后，原文要求同步的动作保留同时性。需改变观察尺度的辨认与大幅位移优先分开规划，完整连续受力不得从中切开。空间节点写具体结构、材质和有依据的高度或相对尺度。主动抓握与随后被动位移分别交代。连续事件用 description 短语以 → 串起可见的动作变化和落点，不拆成切点。motion_designs 按人写清持物、换手与承重点，双手另有任务时先解决物件支撑。按接力子镜起姿反推父镜末机位、可见接触点与动作余量，无法自然承接则独立起镜。区分实体与感知特效，后者说明依附介质与相对尺度。";

/// 下游提示词只呈现可见动作，不泄漏编译内部字段。
pub(super) const DIRECTION: &str = "在正文落实 lighting/transition 里的画风变化及触发时机，不照抄字段。image_budget 含接力和计划场景，补图后重算，不得超限。单人变身优先按 action_mitigation 只挂主形态，同一主体写清另一阶段外观、触发和恢复，不新增第二人；必须双挂却超限时报告冲突，禁止删必要参考或切断动作。同步重排定义、正文编号和引用。prior_world_physics 仅供核对同场延续，勿重演过去事件。world_physics 中关键现象要在起幅或触发时独立展示，用固定参照物显出轨迹或悬停。接力首帧对齐可见构图与接触，镜头展开时按场记交代画外仍持续的现象，不重演起因。涉及跨节点动作时，先同框交代结构、材质、高差、空隙和固定参照物，区分水平行程和垂直落差，无高度数值时用可见参照交代高低，勿编数字。被动位移拍清受力起点、身体滞后、原支撑脱离及新落点，不能演成主动接近；隔空作用拍清施力端所在支点与目标之间的空隙，借已有环境显出方向。同场相似物件分别写清端点、材质和用途，避免合并。关键接触明确左右手与物件，持握贯穿位移直到交接或落稳。切镜后先承接 carry_after_cut 的位置、开合与支撑，改切点须按新时序复核。决定动机的细节在人物反应前近看清楚，保留台词与口型，勿用对白替代画面证据。双手改作他用前写清物件由何处承重，接替承重需在切镜前留出可见的动作时间。relay_openings 仅供反向规划，末镜头须让下镜能从同视点起步，看清必要姿态、支点及活动空间，不提前演下镜动作。局部或主观视点若不兼容，在连续动作外回到接力构图并同步切点。感知特效以具体表面或介质上的光色、尺度和消退表现，保留真实物体的材质与比例。内部字段名和箭头不写入正文。";

/// 仅拆分候选需要完整槽位预算和切分边界，其余只传可拍性建议。
pub(super) fn planning_note(b: &Value) -> Option<Value> {
    if b["split_recommended"] == true
        || items(b, "factors")
            .iter()
            .any(|v| v == "task_overload_no_safe_split")
    {
        return Some(b.clone());
    }
    let notes: Vec<_> = items(b, "factors")
        .iter()
        .zip(items(b, "suggestions"))
        .filter(|(code, _)| {
            matches!(
                code.as_str().unwrap_or("").split(':').next(),
                Some(
                    "dense_event_chain"
                        | "support_transition"
                        | "support_window"
                        | "relay_exit_view"
                        | "abstract_effect_unanchored"
                )
            )
        })
        .map(|(_, note)| note)
        .collect();
    (!notes.is_empty()).then(|| serde_json::json!({"block_index":b["block_index"],"suggestions":notes}))
}
