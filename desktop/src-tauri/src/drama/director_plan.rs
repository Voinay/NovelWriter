//! Pass-1 全题材动态时长导演规划器 + 动作生成可行性门禁（Dynamic-Duration Director Plan v3.0）。
//! 哲学：让剧情决定镜头，让镜头决定时长，模型单次上限（如 15s）仅为约束条件而非剧本容器。
//! 1. 按 7 类剧情自由分配自然时长（2s~15s，绝不凑 15s）；2. 区分「摄影机切镜 ≠ 视频生成任务切分」；
//! 3. 连续物理事件优先单次完成（超上限或确需隔离才拆任务）；4. 短镜标注 `trim_hint`（`keep_full|keep_head|keep_tail`）。

use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashMap;

use crate::novel::llm::LLMClient;
use crate::response::{AppError, AppResult};

/// Pass-1：全题材动态时长导演规划、6 类动作可行性门禁与结构化跨镜状态账本。
#[allow(clippy::too_many_arguments)]
pub async fn plan_episode_cinematography(
    client: &LLMClient, ep_num: u32, title: &str, chapter_text: &str, bible: &Value, styled_assets: &Value,
    chapter_appearance: Option<&Value>, pacing_desc: &str, aspect_ratio: &str,
    max_clip_sec: u32, min_clip_sec: u32, max_images: usize, hybrid_hint: &str, neighbor_hint: &str,
) -> AppResult<Value> {
    let visual_anchor = styled_assets.get("visual_style_anchor").and_then(Value::as_str).filter(|s| !s.trim().is_empty()).unwrap_or("实拍35mm电影写实质感");
    let relay_cap = max_images.saturating_sub(1);
    let staging = super::staging::PLAN;
    let sys = format!(
        "你是资深全题材影视分镜导演。现在是【第 1 阶段：全剧本动态时长扁平分镜规划 + 动作可行性降维】（暂不写最终模型提示词）。\n\
本集规格：{pacing_desc}（画幅 `{aspect_ratio}`；视频模型单次生成硬限制 `{min_clip_sec}~{max_clip_sec}s`——**`{max_clip_sec}s` 仅是单次生成上限，绝不是固定剧本容器！**）。\n\
{staging}\n\
【7 条全题材动态时长、连续性与可拍性铁律】：\n\
1. **彻底取消固定 15s 容器与自由度原则**：按剧情节奏、对白语速与动作完整性，直接规划扁平有序的独立视频生成任务（如 `7s、2.5s、12s、6s、14s、3s`，总长自然累加，**严禁为凑 15s 切断动作或拖慢表演**）。不以镜头数量、长短比例或接力比例作为质量指标。\n\
2. **核心概念：摄影机切镜 ≠ 视频生成任务切分，且任务内切镜受 `physical_events` 保护**：一次生成任务**内部允许包含多个摄影机镜头**；但凡不可逆连续物理事件（坠落、碰撞、破碎、跳跃腾空、道具交接、坍塌等），在 `physical_events` 中标注 `camera_cut_policy`（`avoid_during_action` 或允许同向 `allow_match_cut`）。**预警切镜只表现运动前张力（如晃动、抬头发现，尚未开始坠落/撞击），事件一旦起势则保持连贯完成，反应放在事件前或结束后**。\n\
3. **连续物理事件优先单次完成 + 接力/开场解耦（`continuity_mode` + `opening_frame_mode`）**：\n\
   - 连续物理事件 ≤`{max_clip_sec}s` 时默认在同一次视频生成任务内完成；超过上限时在自然断点拆分；复杂无断点时优先简化构图与接触关系。\n\
   - 确需无缝承接上一任务尾帧姿态时设 `continue_tail`、`relay_from_block_index` 与 `opening_frame_mode: \"relay_tail\"`（**必须继承上一镜结束姿态并补足过渡动作，严禁跳过中间动作瞬移至奔跑中段**）；独立动作/对话镜设 `independent` + `opening_frame_mode: \"in_medias_res\"`（人物已在画内处于进行中，场景图仅作环境参考）；确需空镜建立氛围才设 `establishing_empty`。\n\
   - 标注 `narrative_time`（`sequential|simultaneous|insert|flashback|time_skip`）与可选 `screen_direction`（如 `left_to_right`/`right_to_left`）。\n\
4. **低于下限短镜的叙事裁剪策略（`trim_hint`）**：若自然时长低于 `{min_clip_sec}s`，填 `target_duration_sec` 与 `generation_duration_sec: {min_clip_sec}`，并标 `trim_hint.policy`（`keep_tail|keep_head|keep_full`）。\n\
5. **意图驱动的运动设计（`motion_designs`）+ 空间可达（`spatial_interactions`）+ 7 要素因果链保护**：\n\
   - 涉及险情/救援/冲突/抉择时，保留「受险对象 + 危险来源 + 发现者 + 主动干预与接触方式 + 直接结果 + 选择代价 + 下一步衔接」，禁弱化为无主被动句；区分必须出镜对象与画外动机对象（画外对象标 `offscreen_entity_ids`）。\n\
   - 原文优先于设定与改编推断。关键连击、接触和救援按原文分别保留次数、发起者、干预者、停手者及先后关系，不能把甲的主动干预改给乙，不能凭结果补写新动机。人设和原文指代有分歧时保留原文的连续物理轨迹，不得拆成两人分别发力的两次独立干预。超载先移走余波，勿把先后发生的动作合并或倒置。\n\
   - 动作表现由剧情动机决定：**禁套用单一固定表演模板**；用 `intent/agency/emotional_motivation/direction/speed_profile/contact_or_gap/outcome/follow_through` 区分主动放弃、迟疑、虚弱与意外错过。\n\
   - 涉及接触、闪避、追赶、交接或高低差时，填写 `spatial_interactions` 核验前后相对方位、移动方向、高低与轨迹可达；非常规物理运动优先通过轨迹、速度差与环境交互呈现，避免编造发光绳或光柱。\n\
   - **场景变体时序与槽位预算**：严格对照 `asset_brief.scenes[].state_variants` 选图——变化前/进行中禁挂已完成态，变化后禁退完好态；单镜视觉参考上限 `{max_images}`（`continue_tail` 预留 1 槽，可用 `{relay_cap}` 槽）。高并发/多形态角色转换优先精简次要背景或将余波移交邻镜，仍超限或过载则在自然动作边界拆分（禁切断不可中断事件，禁删必需主体）；多形态转换优先在任务边界完成。\n\
   - **代词与主动性消歧**：原文代词/行为主体有歧义时，交叉核对上下文、`character_agency_anchors` 与场记锚点归属主动行为，新增辅助动作与原文事实区分。\n\
6. **结构化跨镜状态账本与多维装备状态（`entry_state`/`exit_state` + `gear_states`）**：逐镜承接 `characters`、`weapons_props`、`environment_damage`、`completed_events`（一次性事件完结禁重演）、`world_physics`；`gear_states` 按需填写独立可选维度（`prop_id/holder/attachment/visibility/usage_state/physical_state/condition/quantity`），本镜可见但随人离画的装备另标 exit_visibility=offscreen。独立道具必填 prop_id，缺卡则保留 name，常服配件只记入 weapons_props。同款多件共用真实 prop_id，用 instance_id 区分实物，状态或序号不拼入资产名。换手或放下时可分写 entry_holder、exit_holder（无人持有写 none）、exit_physical_state；holder 不写过程。按观众注意顺序试演关键变化。看清动作起因、选择改变和余韵所需的视野与时间，焦点移动不能看见框外；可用同框、运镜或声桥，能读懂就不拆。\n\
7. **单行紧凑 JSON 与防截断瘦身**：严格输出**单行紧凑 JSON**（禁止多行缩进与多余空格）；1 句 ≤25 词光学圣经定调全集；每个状态短语 ≤20 字；`expected_asset_ids` 仅列本镜需要绑定参考图的已知 ID（用于前置槽位预算评估）；`entry_state`/`exit_state` 每镜均为对象，各至少保留一个有效字符串数组，省略无变化子字段；仅顺叙尾帧接力且明确指定父镜时可省略完全相同的 entry_state，出场状态必须明确；无事件/运动/空间矛盾/装备变化的镜头直接省略对应数组；仅明确确认单镜无切时输出 `camera_cut_points: []`；仅确属画外动机对象时输出 `offscreen_entity_ids`。\n\
严格输出单个 JSON Object：\n\
{{\"directing_style_method\": str, \"lighting_color_bible\": {{\"one_line_style_anchor\": str, \"key_light\": str, \"atmosphere\": str}}, \"spatial_blocking_map\": {{\"camera_axis_rule\": str, \"elevation_note\": str, \"nodes\": [{{\"node_id\": \"P1\", \"location\": str}}]}}, \"minor_cast_specs\": [{{\"role_label\": str, \"distinct_visual_spec\": str}}], \"hybrid_style_schedule\": {{\"enabled\": false, \"transition_block\": 0, \"anime_blocks\": [], \"return_block\": 0}}, \"block_blueprints\": [{{\"block_index\": 1, \"expected_asset_ids\": [\"char-001\", \"scene-001\"], \"scene_type\": \"action|rescue|dialogue|suspense|emotion|atmosphere|transition\", \"narrative_time\": \"sequential|simultaneous|insert|flashback|time_skip\", \"opening_frame_mode\": \"relay_tail|in_medias_res|establishing_empty\", \"screen_direction\": \"\", \"target_duration_sec\": 7.0, \"generation_duration_sec\": 7, \"camera_cut_points\": [3.0], \"offscreen_entity_ids\": [], \"trim_hint\": {{\"policy\": \"keep_full|keep_head|keep_tail\", \"narrative_anchor\": str}}, \"continuity_mode\": \"independent|continue_tail\", \"relay_from_block_index\": null, \"action_feasibility\": {{\"risk_level\": \"low|medium|high\", \"mitigation\": str}}, \"physical_events\": [{{\"event_id\": \"ev_01\", \"description\": str, \"start_sec\": 3.0, \"end_sec\": 6.5, \"camera_cut_policy\": \"avoid_during_action|allow_match_cut\", \"start_state\": str, \"end_state\": str, \"preferred_cut_points\": [\"before_motion\", \"after_completion\"]}}], \"motion_designs\": [{{\"subject\": str, \"intent\": str, \"agency\": \"active|passive\", \"emotional_motivation\": str, \"direction\": str, \"speed_profile\": str, \"contact_or_gap\": str, \"outcome\": str, \"follow_through\": str}}], \"spatial_interactions\": [{{\"actor\": str, \"target\": str, \"actor_node\": \"\", \"target_node\": \"\", \"relative_position\": str, \"interaction_range\": str, \"trajectory\": str, \"elevation_relation\": str, \"contact_possible\": true}}], \"gear_states\": [{{\"prop_id\": \"\", \"holder\": \"\", \"attachment\": \"\", \"visibility\": \"\", \"usage_state\": \"\", \"physical_state\": \"\", \"condition\": \"\", \"quantity\": 1}}], \"must_keep_beats\": [str], \"entry_state\": {{\"characters\": [str], \"weapons_props\": [str], \"environment_damage\": [str], \"completed_events\": [str], \"world_physics\": [str]}}, \"exit_state\": {{\"characters\": [str], \"weapons_props\": [str], \"environment_damage\": [str], \"completed_events\": [str], \"world_physics\": [str]}}, \"shot_size\": \"远景|全景|中景|近景|特写\", \"camera_movement\": str, \"beat_goal\": str, \"acting_and_micro_expression\": str, \"edit_transition\": \"动作接镜|视线衔接|运镜惯性|硬切|J-Cut\"}}]}}\n\
（硬性提醒：`independent` 镜头禁止使用 `opening_frame_mode: \"relay_tail\"`；`action`/`rescue`/`suspense` 镜必须填非空 `must_keep_beats`。）"
    );

    let asset_brief: Value = json!({
        "visual_style_anchor": visual_anchor,
        "character_agency_anchors": crate::drama::production_guards::extract_bible_agency_anchors(bible),
        "characters": styled_assets.get("character_sheets").and_then(Value::as_array).map(|a| {
            a.iter().map(|c| json!({
                "id": c.get("asset_id"), "name": c.get("name"), "gender_age": c.get("gender_age"),
                "role": c.get("role"), "wardrobe": c.get("wardrobe_default"), "is_object": c.get("is_object_speaker"),
                "outfits": c.get("outfit_variants").and_then(Value::as_array).map(|o| o.iter().filter_map(|v| v.get("variant_name")).collect::<Vec<_>>()).unwrap_or_default()
            })).collect::<Vec<_>>()
        }).unwrap_or_default(),
        "scenes": styled_assets.get("scene_sheets").and_then(Value::as_array).map(|a| {
            a.iter().map(|s| {
                let sid = s.get("asset_id").and_then(Value::as_str).unwrap_or("");
                let svs: Vec<Value> = s.get("state_variants").and_then(Value::as_array).map(|arr| {
                    arr.iter().enumerate().map(|(vi, v)| json!({
                        "id": v.get("asset_id").and_then(Value::as_str).filter(|x| !x.is_empty()).map(String::from).unwrap_or_else(|| format!("{sid}__state-{:02}", vi + 1)),
                        "name": v.get("variant_name"),
                        "summary": v.get("state_prompt").and_then(Value::as_str).map(|p| p.chars().take(80).collect::<String>()).unwrap_or_default()
                    })).collect()
                }).unwrap_or_default();
                json!({ "id": s.get("asset_id"), "name": s.get("name"), "spatial_notes": s.get("spatial_notes"), "lighting_anchor": s.get("lighting_anchor"), "state_variants": svs })
            }).collect::<Vec<_>>()
        }).unwrap_or_default(),
        "props": styled_assets.get("prop_sheets").and_then(Value::as_array).map(|a| {
            a.iter().map(|p| json!({"id": p.get("asset_id"), "name": p.get("name"), "owner": p.get("owner_name"), "desc": p.get("description")})).collect::<Vec<_>>()
        }).unwrap_or_default(),
    });

    let anchor_section = chapter_appearance
        .map(|v| {
            let mut copy = v.clone();
            if let Some(wp) = copy.get("weapon_prop_states") {
                let norm = crate::drama::asset_gear_policy::normalize_gear_states(wp);
                copy["weapon_prop_states"] = json!(norm);
            }
            copy
        })
        .and_then(|v| serde_json::to_string_pretty(&v).ok())
        .map(|s| format!("\n\n【本章场记出场清单、剧情锚点与归一化装备状态】：\n{s}"))
        .unwrap_or_default();

    let user = format!(
        "【视觉资产简表】：\n{}{anchor_section}\n{hybrid_hint}{neighbor_hint}\n\n【故事核心梗概】：{}\n\n【第 {ep_num} 章原文《{title}》】：\n{chapter_text}",
        serde_json::to_string_pretty(&asset_brief).unwrap_or_default(),
        bible.get("logline").and_then(Value::as_str).unwrap_or("")
    );
    let plan = client
        .call_json("reasoning", &format!("drama_director_plan_ep{ep_num:02}"), &sys, &user, Some(16384))
        .await?;
    if let Err(reasons) = validate_director_plan_completeness(&plan, max_clip_sec, 1) {
        return Err(AppError::llm(format!("Pass-1 导演蓝图结构不完整：{}", reasons.join("；"))));
    }
    Ok(plan)
}

/// 校验 Pass-1 导演蓝图结构完整性，拦截截断后勉强闭合的残缺 JSON。
pub fn validate_director_plan_completeness(plan: &Value, max_clip_sec: u32, min_blocks: usize) -> Result<(), Vec<String>> {
    let mut errs = Vec::new();
    if !plan.is_object() { return Err(vec!["顶层不是 JSON 对象".into()]); }
    let anchor = plan.pointer("/lighting_color_bible/one_line_style_anchor").and_then(Value::as_str).unwrap_or("").trim();
    if anchor.is_empty() { errs.push("缺少 lighting_color_bible.one_line_style_anchor".into()); }
    let Some(bps) = plan.get("block_blueprints").and_then(Value::as_array) else {
        errs.push("缺少 block_blueprints 数组".into()); return Err(errs);
    };
    if bps.len() < min_blocks { errs.push(format!("block_blueprints 数量不足({} < {min_blocks})", bps.len())); }
    for (idx, bp) in bps.iter().enumerate() {
        let lbl = format!("BP{:02}", idx + 1);
        if bp.get("block_index").and_then(Value::as_u64) != Some((idx + 1) as u64) {
            errs.push(format!("{lbl}: block_index 不连续"));
        }
        let st = bp.get("scene_type").and_then(Value::as_str).unwrap_or("").trim();
        let bg = bp.get("beat_goal").and_then(Value::as_str).unwrap_or("").trim();
        let sz = bp.get("shot_size").and_then(Value::as_str).unwrap_or("").trim();
        if st.is_empty() || bg.is_empty() || sz.is_empty() { errs.push(format!("{lbl}: 缺少 scene_type/beat_goal/shot_size")); }
        let tgt = bp.get("target_duration_sec").and_then(Value::as_f64).unwrap_or(0.0);
        let gen = bp.get("generation_duration_sec").and_then(Value::as_u64).unwrap_or(0);
        if tgt <= 0.0 || tgt > max_clip_sec as f64 || gen == 0 || gen > max_clip_sec as u64 { errs.push(format!("{lbl}: 时长越界({tgt}/{gen}s)")); }
        let cm = bp.get("continuity_mode").and_then(Value::as_str).unwrap_or("");
        let om = bp.get("opening_frame_mode").and_then(Value::as_str).unwrap_or("");
        if !matches!(cm, "independent" | "continue_tail") { errs.push(format!("{lbl}: 非法 continuity_mode={cm}")); }
        if cm == "independent" && om == "relay_tail" { errs.push(format!("{lbl}: independent 禁止 opening_frame_mode=relay_tail")); }
        if cm == "continue_tail" {
            if idx == 0 { errs.push(format!("{lbl}: 首镜禁止 continue_tail")); }
            if let Some(ri) = bp.get("relay_from_block_index").and_then(Value::as_u64) {
                if ri == 0 || ri as usize > idx { errs.push(format!("{lbl}: relay_from_block_index={ri} 越界")); }
            }
        }
        let has_beats = bp.get("must_keep_beats").and_then(Value::as_array).is_some_and(|a| !a.is_empty());
        if !has_beats && matches!(st, "action" | "rescue" | "suspense") {
            errs.push(format!("{lbl}: {st} 镜缺少 must_keep_beats"));
        }
    }
    for (i,b) in bps.iter().enumerate() {
        let inherits = crate::drama::storyboard_state::may_inherit(bps,i);
        if (!inherits && !crate::drama::storyboard_state::valid(&b["entry_state"])) || !crate::drama::storyboard_state::valid(&b["exit_state"]) {
            errs.push(format!("BP{:02} 缺少有效 entry_state/exit_state 对象",i+1));
        }
    }
    if errs.is_empty() { Ok(()) } else { Err(errs) }
}

/// 出片前确定性分镜质检与自动修复门禁（支持拆分感知重映射，禁止父蓝图覆盖拆分后的子块）。
pub fn lint_and_enrich_episode_blocks(ep: &mut Value, director_plan: Option<&Value>) {
    let mut warnings: Vec<String> = Vec::new();
    let blueprint_by_idx: HashMap<usize, &Value> = director_plan.and_then(|p| p.get("block_blueprints")).and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(|b| Some((b.get("block_index")?.as_u64()? as usize, b))).collect()).unwrap_or_default();
    let (split_flags, src_bp_ids) = crate::drama::plan_remap::remap_split_episode_blocks(ep, director_plan);
    let no_voice_re = Regex::new(r"(?i)\s*No voice references?\.?").unwrap();
    let (mut wide_count, mut total_blocks) = (0usize, 0usize);
    let mut size_counts: HashMap<String, usize> = HashMap::new();
    let ep_num_key = ep.get("episode_num").and_then(Value::as_u64).unwrap_or(1);
    let mut active_gears_by_key: HashMap<String, Vec<Value>> = HashMap::new();
    if let Some(blks) = ep.get_mut("video_15s_blocks").and_then(Value::as_array_mut) {
        total_blocks = blks.len();
        for (i, blk) in blks.iter_mut().enumerate() {
            let idx_num = (i + 1) as u64;
            let is_split = split_flags.get(i).copied().unwrap_or(false);
            if let Some(bp) = src_bp_ids.get(i).copied().flatten().and_then(|s| blueprint_by_idx.get(&s)) {
                crate::drama::continuity::project_source(blk, bp, is_split);
                for (dst, src) in [("shot_size", "shot_size"), ("camera", "camera_movement"), ("lens_mm", "lens_mm"), ("camera_angle", "camera_angle"), ("transition", "edit_transition"), ("lighting", "local_lighting_note"), ("scene_type", "scene_type"), ("production_mode", "production_mode"), ("continuity_mode", "continuity_mode"), ("narrative_time", "narrative_time"), ("opening_frame_mode", "opening_frame_mode"), ("screen_direction", "screen_direction")] {
                    if is_split && matches!(dst, "continuity_mode" | "opening_frame_mode" | "production_mode") { continue; }
                    if blk.get(dst).and_then(Value::as_str).map(|s| s.trim().is_empty()).unwrap_or(true) {
                        if let Some(val) = bp.get(src).and_then(Value::as_str).filter(|s| !s.trim().is_empty()) { blk[dst] = json!(val); }
                    }
                }
                if !is_split {
                    for key in ["must_keep_beats", "entry_state", "exit_state", "budget_hint", "trim_hint", "action_feasibility", "physical_events", "motion_designs", "spatial_interactions"] {
                        let missing = match blk.get(key) { None | Some(Value::Null) => true, Some(Value::Array(a)) => a.is_empty(), Some(Value::Object(o)) => o.is_empty(), Some(Value::String(s)) => s.trim().is_empty(), _ => false };
                        if missing { if let Some(v) = bp.get(key).filter(|v| !v.is_null()) { blk[key] = v.clone(); } }
                    }
                    for tri_key in ["camera_cut_points", "gear_states", "offscreen_entity_ids"] {
                        if matches!(blk.get(tri_key), None | Some(Value::Null)) {
                            if let Some(v) = bp.get(tri_key).filter(|v| !v.is_null()) { blk[tri_key] = v.clone(); }
                        }
                    }
                    if blk.get("target_duration_sec").is_none() { if let Some(td) = bp.get("target_duration_sec").and_then(Value::as_f64) { blk["target_duration_sec"] = json!(td); } }
                    if blk.get("generation_duration_sec").is_none() { if let Some(gd) = bp.get("generation_duration_sec").and_then(Value::as_u64) { blk["generation_duration_sec"] = json!(gd); } }
                }
            }
            let own_key = blk.get("row_id").and_then(Value::as_str).filter(|s| !s.is_empty()).map(String::from).unwrap_or_else(|| format!("shot-ep{ep_num_key:02}-{idx_num:02}"));
            match blk.get("gear_states").cloned() {
                Some(raw_g) if !raw_g.is_null() => {
                    let norm_g = crate::drama::asset_gear_policy::normalize_gear_states(&raw_g);
                    blk["gear_states"] = json!(norm_g);
                }
                _ => {
                    // 仅对 `continue_tail` 且存在明确 `relay_from_block_key` 父任务时继承父任务活跃装备
                    if blk.get("continuity_mode").and_then(Value::as_str) == Some("continue_tail") {
                        if let Some(pkey) = blk.get("relay_from_block_key").and_then(Value::as_str) {
                            if let Some(pgears) = active_gears_by_key.get(pkey).filter(|v| !v.is_empty()) {
                                blk["gear_states"] = json!(pgears);
                            }
                        }
                    }
                }
            }
            active_gears_by_key.insert(own_key, crate::drama::asset_gear_policy::relay_gear_states(blk));
            let has_subs = blk.get("subshots").and_then(Value::as_array).is_some_and(|a| !a.is_empty());
            if blk.get("production_mode").and_then(Value::as_str).map(|s| s.trim().is_empty()).unwrap_or(true) {
                blk["production_mode"] = json!(if has_subs { "relay_action" } else { "dynamic_clip" });
            }
            if blk.get("continuity_mode").and_then(Value::as_str).map(|s| s.trim().is_empty()).unwrap_or(true) {
                blk["continuity_mode"] = json!(if blk.get("relay_from_block_key").and_then(Value::as_str).is_some() { "continue_tail" } else { "independent" });
            }
            if blk.get("narrative_time").and_then(Value::as_str).map(|s| s.trim().is_empty()).unwrap_or(true) {
                blk["narrative_time"] = json!("sequential");
            }
            if blk.get("opening_frame_mode").and_then(Value::as_str).map(|s| s.trim().is_empty()).unwrap_or(true) {
                let cm = blk.get("continuity_mode").and_then(Value::as_str).unwrap_or("independent");
                let st = blk.get("scene_type").and_then(Value::as_str).unwrap_or("");
                blk["opening_frame_mode"] = json!(if cm == "continue_tail" { "relay_tail" } else if st == "atmosphere" { "establishing_empty" } else { "in_medias_res" });
            }

            // 修复 subshots 内与音频参考自相矛盾的 No voice reference.
            if let Some(subs) = blk.get_mut("subshots").and_then(Value::as_array_mut) {
                for sub in subs.iter_mut() {
                    let sub_has_aud = sub.get("referenced_assets").and_then(Value::as_array)
                        .is_some_and(|a| a.iter().any(|v| v.as_str().is_some_and(|s| s.contains("#voice/"))));
                    if sub_has_aud {
                        if let Some(sp) = sub.get("prompt").and_then(Value::as_str).map(String::from) {
                            if no_voice_re.is_match(&sp) {
                                sub["prompt"] = json!(no_voice_re.replace_all(&sp, "").trim());
                            }
                        }
                    }
                }
            }

            let shot_size = blk.get("shot_size").and_then(Value::as_str).unwrap_or("中景").trim().to_string();
            if shot_size.contains("远") || shot_size.contains("全") || shot_size.to_ascii_lowercase().contains("wide") {
                wide_count += 1;
            }
            *size_counts.entry(shot_size).or_insert(0) += 1;

            // 修复 H3 提示词里「同时挂载了音频参考又写 No voice reference.」的自相矛盾 Bug
            let has_audio_ref = blk
                .get("referenced_assets")
                .and_then(Value::as_array)
                .is_some_and(|a| a.iter().any(|v| v.as_str().is_some_and(|s| s.contains("#voice/"))));
            if has_audio_ref {
                if let Some(p) = blk.get("prompt").and_then(Value::as_str).map(String::from) {
                    if no_voice_re.is_match(&p) {
                        let fixed = no_voice_re.replace_all(&p, "").to_string();
                        blk["prompt"] = json!(fixed.trim());
                    }
                }
            }

            if blk.get("camera").and_then(Value::as_str).map(|s| s.trim().is_empty()).unwrap_or(true) {
                warnings.push(format!("第 {idx_num} 块缺少具体运镜描述 camera"));
            }
        }
    }

    if let Some(blocks) = ep.get_mut("video_15s_blocks").and_then(Value::as_array_mut) {
        crate::drama::storyboard_state::inherit_entries(blocks);
    }
    if total_blocks >= 3 && wide_count == 0 {
        warnings.push("整集缺少远景/全景建立镜头（建议第 1 块及场景切换处使用远景/全景建立空间尺度）".into());
    }
    if total_blocks >= 4 {
        for (sz, cnt) in &size_counts {
            if *cnt * 100 / total_blocks > 60 {
                warnings.push(format!("景别过于单一：「{sz}」占比达到 {cnt}/{total_blocks}，缺少远→中→特呼吸节奏"));
            }
        }
    }

    if let Some(plan) = director_plan {
        ep["director_cinematography_plan"] = plan.clone();
    }
    super::screenplay::boundaries::review(ep, &mut warnings);
    ep["qa_warnings"] = json!(warnings);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drama::normalizer::normalize_drama_pack;

    #[test]
    fn test_v30_flat_dynamic_duration_and_relay_lint() {
        let plan = json!({"block_blueprints": [
            {"block_index": 1, "scene_type": "atmosphere", "target_duration_sec": 7.0, "generation_duration_sec": 7, "shot_size": "远景", "camera_movement": "缓推", "continuity_mode": "independent", "trim_hint": {"policy": "keep_full", "narrative_anchor": "建立空间"}, "entry_state": {"characters": [], "weapons_props": [], "environment_damage": [], "completed_events": [], "world_physics": []}, "exit_state": {"characters": [], "weapons_props": [], "environment_damage": [], "completed_events": [], "world_physics": []}},
            {"block_index": 2, "scene_type": "rescue", "target_duration_sec": 2.5, "generation_duration_sec": 4, "shot_size": "特写", "camera_movement": "仰拍急切", "continuity_mode": "independent", "trim_hint": {"policy": "keep_tail", "narrative_anchor": "保留抬头反应"}, "action_feasibility": {"risk_level": "low", "mitigation": "独立切镜"}, "entry_state": {"characters": ["路人门内"], "weapons_props": [], "environment_damage": [], "completed_events": [], "world_physics": []}, "exit_state": {"characters": ["路人抬头"], "weapons_props": [], "environment_damage": [], "completed_events": [], "world_physics": []}},
            {"block_index": 3, "scene_type": "action", "target_duration_sec": 6.0, "generation_duration_sec": 6, "shot_size": "中景", "camera_movement": "横跟", "continuity_mode": "continue_tail", "relay_from_block_index": 1, "action_feasibility": {"risk_level": "medium", "mitigation": "单镜单一结果"}},
            {"block_index": 4, "scene_type": "dialogue", "target_duration_sec": 3.0, "generation_duration_sec": 4, "shot_size": "近景", "camera_movement": "固定微呼吸", "continuity_mode": "independent", "trim_hint": {"policy": "keep_full", "narrative_anchor": "对白完整"}}
        ]});
        let mut ep = json!({"episode_num": 1, "episode_id": "ep-001", "title": "动态时长回归集", "video_15s_blocks": [
            {"block_index": 1, "duration_sec": 7, "prompt": "Wide establishing shot.", "referenced_assets": []},
            {"block_index": 2, "duration_sec": 4, "prompt": "Child looks up.", "referenced_assets": []},
            {"block_index": 3, "duration_sec": 6, "prompt": "Continue dash. No voice reference.", "referenced_assets": ["@drama{char-001#voice/clip-char-001-ref:甲}"]},
            {"block_index": 4, "duration_sec": 4, "prompt": "Calm single dialogue.", "referenced_assets": []}
        ]});
        lint_and_enrich_episode_blocks(&mut ep, Some(&plan));
        let blks = ep["video_15s_blocks"].as_array().unwrap();
        assert_eq!(blks[0]["production_mode"], "dynamic_clip");
        assert_eq!(blks[1]["target_duration_sec"], 2.5);
        assert_eq!(blks[1]["trim_hint"]["policy"], "keep_tail");
        assert_eq!(blks[2]["continuity_mode"], "continue_tail");
        assert_eq!(blks[2]["relay_from_block_key"], "shot-ep01-01");
        assert!(!blks[2]["prompt"].as_str().unwrap().contains("No voice reference"));
        let norm = normalize_drama_pack(Some(json!({"episodes": [ep]}))).unwrap();
        let nb = norm["episodes"][0]["video_15s_blocks"].as_array().unwrap();
        assert_eq!(nb[2]["continuity_mode"], "continue_tail");
        assert_eq!(nb[1]["generation_duration_sec"], 4);
    }

    #[test]
    fn test_director_plan_completeness_validator() {
        let valid = json!({
            "lighting_color_bible": {"one_line_style_anchor": "Cold rain sodium practicals."},
            "block_blueprints": [
                {"block_index": 1, "scene_type": "action", "opening_frame_mode": "in_medias_res", "target_duration_sec": 7.0, "generation_duration_sec": 7, "continuity_mode": "independent", "shot_size": "全景", "beat_goal": "起势", "must_keep_beats": ["主角避开落物"], "entry_state": {"characters":["甲"]}, "exit_state": {"characters":["甲避开"]}},
                {"block_index": 2, "scene_type": "dialogue", "opening_frame_mode": "relay_tail", "target_duration_sec": 5.0, "generation_duration_sec": 5, "continuity_mode": "continue_tail", "relay_from_block_index": 1, "shot_size": "近景", "beat_goal": "收尾", "must_keep_beats": ["交代线索"], "exit_state": {"characters":["甲"]}}
            ]
        });
        assert!(validate_director_plan_completeness(&valid, 15, 2).is_ok());
        for idx in [0,1] {
            let mut flashback=valid.clone();
            flashback["block_blueprints"][idx]["narrative_time"]=json!("flashback");
            assert!(validate_director_plan_completeness(&flashback, 15, 2).is_err());
        }
        let bad = json!({
            "lighting_color_bible": {"one_line_style_anchor": "Cold rain."},
            "block_blueprints": [
                {"block_index": 1, "scene_type": "action", "opening_frame_mode": "relay_tail", "target_duration_sec": 7.0, "generation_duration_sec": 7, "continuity_mode": "independent", "shot_size": "全景", "beat_goal": "起势", "must_keep_beats": [], "entry_state": {}},
                {"block_index": 3, "scene_type": "dialogue", "opening_frame_mode": "in_medias_res", "target_duration_sec": 5.0, "generation_duration_sec": 5, "continuity_mode": "independent", "shot_size": "近景", "beat_goal": "残缺", "must_keep_beats": []}
            ]
        });
        let errs = validate_director_plan_completeness(&bad, 15, 2).unwrap_err();
        assert!(errs.iter().any(|e| e.contains("relay_tail")));
        assert!(errs.iter().any(|e| e.contains("block_index")));
        assert!(errs.iter().any(|e| e.contains("must_keep_beats")));
        assert!(errs.iter().any(|e| e.contains("entry_state/exit_state")));
    }
}
