//! 封存本次选中的创作素材并执行 R74 0ms 技能规范排序与冲突护栏。
//!
//! 关键不变量：
//! 1. 技能仅作作者可选参考方法，绝不注入匿名选稿、独立审读、商业批准或长篇小说指令；
//! 2. 无论勾选先后，一律按规范 `id` 字典序处理，保证同组正逆序输入产生完全一致的实际载荷；
//! 3. 在无对白/默片或忠实/亲历委托下，0ms 确定性跳过明文冲突技能并透明披露生效与跳过清单。

use super::{
    store_init::InitShortFilmProjectInput, ShortFilmAuthScope, ShortFilmCommission,
    ShortFilmSkillEvaluation, ShortFilmSkillRole, ShortFilmSkillSkipItem,
};
use crate::drama::ip_vault::IpProfile;
use crate::novel::{
    adaptation_goal::AdaptationGoal,
    skills_parser::{collect_all_skills, LoadedSkill},
    skills_routing::{evaluate_skill_for_role, SkillInjectionManifest, SkillRole, SkillSkipEntry},
};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::Path;

const DIALOGUE_CONFLICT_SKILL_IDS: &[&str] = &[
    "cn-viral-banter-currency",
    "comedy-and-banter-timing",
    "dialogue-subtext",
    "anti-dialogue-bloat",
];

const FIDELITY_CONFLICT_SKILL_IDS: &[&str] = &[
    "twist-and-suspense-chain",
    "thai-emotional-twist",
    "kishotenketsu-warm-twist",
    "hook-and-cliffhanger",
    "short-story-paywall-hook",
    "goldfinger-and-upgrade-cap",
    "world-rules-and-consequences",
    "multi-tier-foreshadowing",
    "dramatic-irony-and-promise",
];

/// 在用户选定时即投影文字信息，后续 IP 改名不会漂移到这次创意，无需发送素材路径。
pub(super) fn ip_snapshot(ip: &IpProfile, input: &InitShortFilmProjectInput) -> Value {
    let speech = !input
        .sound
        .as_ref()
        .is_some_and(|s| s.no_dialogue || s.no_character_voice);
    let cast: Vec<_> = ip
        .members
        .iter()
        .filter(|m| input.selected_member_ids.contains(&m.id))
        .map(|m| {
            let name = input.role_names.get(&m.id).unwrap_or(&m.name);
            let mut person = json!({"本片角色":name,"外形":m.appearance,"表演":m.performance});
            if name.trim() == m.name.trim() {
                person["性格"] = json!(m.personality);
                person["特征"] = json!(m.ability_or_trait);
                if speech {
                    person["习惯用语"] = json!(m.catchphrase);
                }
            }
            person
        })
        .collect();
    let places: Vec<_> = ip
        .signature_scenes
        .iter()
        .filter(|s| input.selected_scene_ids.contains(&s.id))
        .map(|s| json!({"场景":s.name,"空间":s.spatial_notes,"时段":s.time_of_day}))
        .collect();
    let props: Vec<_> = ip
        .signature_props
        .iter()
        .filter(|p| input.selected_prop_ids.contains(&p.id))
        .map(|p| json!({"道具":p.name,"描述":p.description}))
        .collect();
    let products: Vec<_> = ip
        .hero_products
        .iter()
        .filter(|p| input.selected_product_ids.contains(&p.id))
        .map(|p| json!({"产品":p.name,"描述":p.description,"类型":p.kind}))
        .collect();
    json!({"班底":cast,"场景":places,"道具":props,"产品":products,"边界":ip.red_lines})
}

fn is_silent_commission(c: &ShortFilmCommission) -> bool {
    let goal = AdaptationGoal::for_short(c.delivery_goal, c.story_type.as_deref().unwrap_or(""));
    goal == AdaptationGoal::Silent
        || c.sound
            .as_ref()
            .is_some_and(|s| s.no_dialogue || s.no_character_voice)
}

fn is_fidelity_commission(c: &ShortFilmCommission) -> bool {
    let goal = AdaptationGoal::for_short(c.delivery_goal, c.story_type.as_deref().unwrap_or(""));
    c.auth_scope == ShortFilmAuthScope::Fidelity || goal == AdaptationGoal::Diary
}

fn detect_commission_conflict(c: &ShortFilmCommission, sk: &LoadedSkill) -> Option<(&'static str, &'static str)> {
    let id = sk.id.as_str();
    if is_silent_commission(c)
        && (DIALOGUE_CONFLICT_SKILL_IDS.contains(&id)
            || (!sk.scopes.is_empty() && sk.scopes.iter().all(|s| s == "dialogue")))
    {
        return Some((
            "conflict_no_dialogue",
            "当前委托为无对白/默片约束，已自动跳过对白/金句类技法",
        ));
    }
    if is_fidelity_commission(c) && FIDELITY_CONFLICT_SKILL_IDS.contains(&id) {
        return Some((
            "conflict_fidelity_scope",
            "当前委托为忠实整理或亲历纪实，已自动跳过强反转/虚构爽点类技法",
        ));
    }
    None
}

fn detect_output_contract_conflict(sk: &LoadedSkill, expect_json: bool) -> bool {
    let asks_prose = sk.body.contains("只交正文") || sk.body.contains("只输出正文");
    let asks_json = sk.body.contains("只返回一个 JSON")
        || sk.body.contains("严格输出单个 JSON")
        || sk.body.contains("只输出 JSON");
    if expect_json {
        asks_prose || asks_json
    } else {
        asks_prose || asks_json
    }
}

fn humanize_skip_reason(code: &str) -> String {
    match code {
        "not_found" => "未在本地技能库找到该技法".into(),
        "output_contract_conflict" => "技法包含互斥的输出格式指令，已自动跳过以防破坏交付结构".into(),
        "empty_or_full" => "超出单次上下文预算或技法正文为空，已自动跳过".into(),
        "excluded_voice_skill_for_writer" | "excluded_voice_skill_for_director" => {
            "声线设计技能不适用于当前岗位".into()
        }
        "excluded_camera_skill_for_writer" => "镜头调度技能留给导演分镜阶段使用".into(),
        "excluded_model_syntax_for_writer" | "excluded_model_syntax_for_director" => {
            "视频模型方言转写技能留给下游方言适配使用".into()
        }
        other => format!("不适用于当前岗位（{other}）"),
    }
}

/// 内置跨岗位技法的导演部分。只在短片导演使用该项时生效，不按编号或关键词删改用户技法。
fn director_skill_body(skill: &LoadedSkill) -> &str {
    match (skill.builtin, skill.id.as_str()) {
        (true, "visual-storytelling-beats") => concat!(
            "让观众看见或听见转折发生。题眼可以落在动作、实景文字、声音或原有对白中，",
            "依照剧本决定组合和留白。已有定妆的角色、场景，把篇幅留给变化。\n\n",
            "物理因果四环可用来检查关键动作。靠近、接触、发力、落定之间，哪些变化让观众看懂了结果？",
            "由导演挑出能说明因果的瞬间，也可以用环境反馈、画外声音或旁人反应承接。\n\n",
            "按戏剧轻重分配时长，给原有对白和反应留出可表演的时间。区分出镜说话、画外声和器物发声，",
            "依本片形象设定安排发声方式。交代屏幕和纸面文字实际附着的位置，保留作品的风格。",
        ),
        _ => &skill.body,
    }
}

/// 0ms 纯本地评估某岗位下技能的规范排序、生效清单与冲突跳过清单。
pub(crate) fn evaluate_skills_for_commission(
    root: &Path,
    c: &ShortFilmCommission,
    role: ShortFilmSkillRole,
    override_ids: Option<&[String]>,
    expect_json: bool,
) -> (Vec<Value>, ShortFilmSkillEvaluation, SkillInjectionManifest) {
    let raw_ids: Vec<String> = override_ids
        .map(|s| s.to_vec())
        .unwrap_or_else(|| c.enabled_skill_ids.clone());
    // 按字典序规范排序并去重，确保任意勾选顺序均输出完全一致的注入序列。
    let canonical_set: BTreeSet<String> = raw_ids
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let canonical_order_ids: Vec<String> = canonical_set.into_iter().collect();

    let mut manifest = SkillInjectionManifest {
        role: role.as_str().into(),
        ..Default::default()
    };
    let mut eval = ShortFilmSkillEvaluation {
        role,
        requested_ids: raw_ids,
        canonical_order_ids: canonical_order_ids.clone(),
        injected_ids: vec![],
        truncated_ids: vec![],
        skipped: vec![],
        total_chars: 0,
        truncated: false,
    };
    if canonical_order_ids.is_empty() {
        return (vec![], eval, manifest);
    }

    let skills = collect_all_skills(root);
    let routing_role = match role {
        ShortFilmSkillRole::Idea | ShortFilmSkillRole::Writer => SkillRole::Writer,
        ShortFilmSkillRole::Director => SkillRole::Director,
    };
    let mut used = Vec::new();
    for id in &canonical_order_ids {
        let Some(sk) = skills.iter().find(|s| s.id == *id) else {
            manifest.skipped.push(SkillSkipEntry { id: id.clone(), reason: "not_found".into() });
            eval.skipped.push(ShortFilmSkillSkipItem {
                id: id.clone(),
                name: None,
                reason_code: "not_found".into(),
                reason_text: humanize_skip_reason("not_found"),
            });
            continue;
        };
        if let Some((code, text)) = detect_commission_conflict(c, sk) {
            manifest.skipped.push(SkillSkipEntry { id: id.clone(), reason: code.into() });
            eval.skipped.push(ShortFilmSkillSkipItem {
                id: id.clone(),
                name: Some(sk.name.clone()),
                reason_code: code.into(),
                reason_text: text.into(),
            });
            continue;
        }
        let mut method = sk.clone();
        if role == ShortFilmSkillRole::Idea && method.scopes.iter().any(|s| s == "premise") {
            method.scopes.push("writing".into());
        }
        if let Err(reason) = evaluate_skill_for_role(&method, routing_role, &[]) {
            manifest.skipped.push(SkillSkipEntry { id: id.clone(), reason: reason.into() });
            eval.skipped.push(ShortFilmSkillSkipItem {
                id: id.clone(),
                name: Some(sk.name.clone()),
                reason_code: reason.into(),
                reason_text: humanize_skip_reason(reason),
            });
            continue;
        }
        if detect_output_contract_conflict(sk, expect_json) {
            manifest.skipped.push(SkillSkipEntry {
                id: id.clone(),
                reason: "output_contract_conflict".into(),
            });
            eval.skipped.push(ShortFilmSkillSkipItem {
                id: id.clone(),
                name: Some(sk.name.clone()),
                reason_code: "output_contract_conflict".into(),
                reason_text: humanize_skip_reason("output_contract_conflict"),
            });
            continue;
        }
        // 兼容既有委托。未找到或不适用的技法不占本环节名额。
        if used.len() >= 5 {
            let code = "skill_limit";
            manifest.skipped.push(SkillSkipEntry { id: id.clone(), reason: code.into() });
            eval.skipped.push(ShortFilmSkillSkipItem {
                id: id.clone(), name: Some(sk.name.clone()), reason_code: code.into(),
                reason_text: "本环节已采用五项技法，其他保留在委托中".into(),
            });
            continue;
        }
        let effective_body = if role == ShortFilmSkillRole::Director {
            director_skill_body(sk)
        } else {
            &sk.body
        };
        let mut parts = Vec::new();
        for part in effective_body.split("\n\n").filter(|s| !s.trim().is_empty()) {
            let len = part.chars().count() + 2;
            if manifest.total_chars + len > 8400 {
                manifest.truncated = true;
                manifest.truncated_ids.push(id.clone());
                break;
            }
            parts.push(part);
            manifest.total_chars += len;
        }
        if parts.is_empty() {
            manifest.skipped.push(SkillSkipEntry {
                id: id.clone(),
                reason: "empty_or_full".into(),
            });
            eval.skipped.push(ShortFilmSkillSkipItem {
                id: id.clone(),
                name: Some(sk.name.clone()),
                reason_code: "empty_or_full".into(),
                reason_text: humanize_skip_reason("empty_or_full"),
            });
        } else {
            used.push(json!({"方法": sk.name, "参考": parts.join("\n\n")}));
            manifest.injected_ids.push(id.clone());
        }
    }
    eval.injected_ids = manifest.injected_ids.clone();
    eval.truncated_ids = manifest.truncated_ids.clone();
    eval.total_chars = manifest.total_chars;
    eval.truncated = manifest.truncated;
    (used, eval, manifest)
}

/// 面向创意岗位的兼容入口（等价于 `ShortFilmSkillRole::Idea`）。
pub(super) fn apply_skills(
    root: &Path,
    c: &ShortFilmCommission,
    payload: String,
) -> (String, SkillInjectionManifest) {
    apply_skills_for_role(root, c, ShortFilmSkillRole::Idea, payload, false)
}

/// 按岗位将过滤后的技能注入 JSON 载荷，并返回审计清单。
pub(crate) fn apply_skills_for_role(
    root: &Path,
    c: &ShortFilmCommission,
    role: ShortFilmSkillRole,
    payload: String,
    expect_json: bool,
) -> (String, SkillInjectionManifest) {
    let (used, _eval, manifest) = evaluate_skills_for_commission(root, c, role, None, expect_json);
    if used.is_empty() {
        return (payload, manifest);
    }
    let mut request: Value = serde_json::from_str(&payload).expect("serialized film commission");
    if role == ShortFilmSkillRole::Director {
        request["导演参考方法（优先级低于原始委托与原剧本的声音/留白设计；视觉或环境声能传达时不强加台词或口播，不套用固定镜数/字数配额与视频模型方言语法，不改变JSON交付格式）"] =
            json!(used);
    } else {
        request["作者参考方法（仅在与创作意图、事实和授权相符时选用，不改变交付格式）"] =
            json!(used);
    }
    (request.to_string(), manifest)
}
