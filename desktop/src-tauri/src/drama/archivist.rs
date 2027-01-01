//! 专职「单章场记与资产账本 Agent（Chapter Archivist Agent）」—— 写一章记一章，百章百万字不漏不串。
//!
//! 架构设计（O(1) 单章恒定上下文开销）：
//! 1. 每次仅读取 **单章 100% 完整正文（绝不截断）** + **极轻量已有资产花名册索引（ID/名称/别名/归属，附本段相关的道具关系）**；
//! 2. 增量产出《第 N 章资产变更单》：新增人物/器物角色、角色换装追加、新增场景、单件原子化道具（严禁合并打包）；
//! 3. 同步写入单章剧情简要（`state/chapter_summaries.json`）与单章实际出场资产清单（`drama/archivist_ledger.json`），
//!    保证后续改编任意单集剧本时精准挂载本章出场角色、换装与道具，绝不跨章串戏。

mod contract;
mod identity;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;
use tauri::AppHandle;

use crate::drama::asset_dedup::{
    outfit_duplicates_default, prop_names_match, record_prop_alias, should_admit_prop,
    MAX_NEW_PROPS_PER_CHAPTER,
};
use crate::drama::asset_stylist::{
    build_character_card, build_prop_card, build_scene_card, default_visual_style,
    ensure_initial_styled_assets, merge_scene_and_prop_variants, resolve_parent_scene_link,
    resolve_scene_anchor_id,
};
use crate::drama::normalizer::{normalize_styled_assets, normalize_voice_cast, sanitize_scene_parent_links};
use crate::novel::chapter_index::upsert_chapter_synopsis_record;
use crate::novel::detail::{get_project_detail, ProjectDetail};
use crate::novel::languages::default_voice_tag_for_lang;
use crate::novel::llm::{emit_progress, LLMClient};
use crate::novel::presets::load_creation_profile;
use crate::novel::skills_store::archivist_skills;
use crate::novel::storage::{
    atomic_write_json, collect_chapter_titles, list_chapter_numbers, read_json_opt, utc_now_iso,
};
use crate::novel::sync_guard::clear_role_change_notice;
use crate::response::{AppError, AppResult};
use crate::security::path_policy::resolve_project_dir;

fn names_match(existing_name: &str, aliases: &[String], candidate: &str) -> bool {
    let clean_cand = candidate.trim();
    if clean_cand.is_empty() { return false; }
    let ex = existing_name.trim();
    if ex == clean_cand || existing_name.contains(clean_cand) || clean_cand.contains(ex) { return true; }
    aliases.iter().any(|a| { let t = a.trim(); !t.is_empty() && (t == clean_cand || t.contains(clean_cand) || clean_cand.contains(t)) })
}

fn next_asset_id(prefix: &str, arr: &[Value]) -> String {
    let max_n = arr.iter().filter_map(|v| v.get("asset_id").and_then(Value::as_str)?.strip_prefix(&format!("{prefix}-"))?.parse::<usize>().ok()).max().unwrap_or(arr.len());
    format!("{prefix}-{:03}", max_n + 1)
}

fn build_compact_roster(styled_assets: &Value) -> Value {
    let chars: Vec<Value> = styled_assets
        .get("character_sheets")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|c| {
            json!({
                "asset_id": c.get("asset_id").and_then(Value::as_str).unwrap_or(""),
                "name": c.get("name").and_then(Value::as_str).unwrap_or(""),
                "aliases": c.get("aliases").cloned().unwrap_or_else(|| json!([])),
                "is_object_speaker": c["is_object_speaker"],
                "role": c.get("role").and_then(Value::as_str).unwrap_or("")
            })
        })
        .collect();
    let scenes: Vec<Value> = styled_assets
        .get("scene_sheets")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|s| {
            json!({
                "asset_id": s.get("asset_id").and_then(Value::as_str).unwrap_or(""),
                "name": s.get("name").and_then(Value::as_str).unwrap_or("")
            })
        })
        .collect();
    let props: Vec<Value> = styled_assets
        .get("prop_sheets")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|p| {
            json!({
                "asset_id": p.get("asset_id").and_then(Value::as_str).unwrap_or(""),
                "name": p.get("name").and_then(Value::as_str).unwrap_or(""),
                "aliases": p.get("aliases").cloned().unwrap_or_else(|| json!([])),
                "owner_name": p.get("owner_name").and_then(Value::as_str).unwrap_or("")
            })
        })
        .collect();
    json!({ "characters": chars, "scenes": scenes, "props": props })
}

/// 对单个已落盘章节执行专职场记清点，增量合并进项目总资产库、音色表与章节简要账本。
pub async fn sync_single_chapter_archivist(
    client: &LLMClient,
    proj_dir: &Path,
    chapter_num: u32,
    chapter_title: &str,
    chapter_text: &str,
) -> AppResult<()> {
    if chapter_text.trim().is_empty() {
        return Ok(());
    }
    let bible = read_json_opt(&proj_dir.join("story_bible.json")).unwrap_or_else(|| json!({}));
    let greenlight = read_json_opt(&proj_dir.join("greenlight_card.json"));
    let profile = load_creation_profile(proj_dir, &bible);
    let assets_path = proj_dir.join("drama").join("styled_assets.json");
    let mut styled = normalize_styled_assets(read_json_opt(&assets_path), &bible, greenlight.as_ref());
    let v_style = styled
        .get("visual_style_anchor")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| default_visual_style(&profile))
        .to_string();

    let mut roster = build_compact_roster(&styled);
    let links = identity::links(&styled, chapter_text);
    if !links.is_empty() { roster["identity_links"] = json!(links); }
    let default_lang_tag = default_voice_tag_for_lang(&profile.content_language);
    let skills_block = archivist_skills(&client.workspace_root, proj_dir);
    let sys = if profile.adaptation_goal == Some(crate::novel::adaptation_goal::AdaptationGoal::Ad) {
        contract::product_prompt(&profile.content_language, &default_lang_tag, &skills_block)
    } else {
        format!(
        "你是影视剧组专职「单章场记与连续性资产督导（Chapter Archivist Agent）」。当前作品创作语种代码为 `{}`（角色默认配音语种参考：`{default_lang_tag}`）。{skills_block}\n以上造型规则仅供确需新增时参考。唯一交付物是单章出场账本，绝不能只交人物卡。\n\
请完整阅读本章正文，对照《已有资产花名册》，输出本章《增量资产变更单与出场账本》：\n\
【硬性铁律】：\n\
1. 识别别名防重：若本章人物是花名册已有角色的外号/本名，严禁重复建新角色，归入已有角色并在 `aliases` 补充；\n\
2. 非发声且无自主行动的物件只按道具规则处理，禁止放进角色表或分配音色。保留自主行动的无声角色。零遗漏角色与 8 维定妆硬门禁：本章新出场的有名人物、关键配角或开口器物角色（设 `is_object_speaker: true`）全部收入 `new_characters`；活人必须填全 `gender_age`（如“31岁女性”）、具体五官发型体型 `appearance`、2 处防变脸特征 `signature_anchors` 与基础分层常服 `wardrobe_default`（保留耳饰/发饰/常戴眼镜等固定特征，勿将剧情中需取出/转移的可变装备永久写死进基础常服）；标注 `language_or_dialect`（默认 `{default_lang_tag}`）与 20~42 字自然选角句 `voice_design_prompt`（性别必须与 `gender_age` 严格一致，禁否定词/棚录术语/外貌/引号台词）；\n\
3. 换装与状态变化克制铁律（默认留空 `[]`）：仅角色**真正换穿另一套截然不同的服装**（如礼服/夜行衣/甲胄）或大面积显著战损才写入 `character_outfit_updates`（严禁重复默认常服或把护腕白痕/袖口沾灰拆成换装）；仅已有场景发生搬空/布防/破坏/昼夜显著变化才写 `scene_state_updates`；仅核心道具发生**剧烈不可逆形态质变**（断刃/觉醒发光/彻底损毁）才写 `prop_state_updates`（严禁把沾灰/刮灰/翘起压回/展开/贴封条等普通动作写进状态变化）；\n\
4. 同一物件跨段被独立操作、转手且独特外观承担情节线索时须收入关键道具，不能仅作常服配件。说话、行动的器物角色只登记角色，随身或附着不改变身份，勿在 new_props 或 present_prop_names 重复登记。核心复用道具准入与防重铁律：`new_props` 每章限 **0～3 件**，**仅收录武器、标志性随身装备，以及后续多章反复出场的关键信物/核心机关**；严禁收录只出现一次的普通纸张文书（清单/同意书/令状/凭证/登记本/封条/蜡封）、一次性杂物或普通建筑构件；先核对花名册防重（同一物品换称呼如“剑士见习徽记”和“见习剑士别针”严禁重复建卡）；便携道具 `placement` 为 `\"portable\"` 且 `anchored_scene_name` 留空，仅大型固定布景设 `\"scene_fixture\"` 并填 `anchored_scene_name`；\n\
5. 提炼轻量剧情视觉锚点与器物持有状态（不泛滥建资产卡，全题材通用）：\n\
   - `dramatic_anchors`：若本章存在**不建资产卡但绝不能在镜头中删掉的剧情关键要素**（危及对象/无辜旁观者 `stakes_target`、视觉目标物 `visual_goal`、情绪或动作抉择点 `turning_point`、突发环境险情 `hazard`），简短记录；日常平缓文戏可留空 `[]`；\n\
   - `weapon_prop_states`：追踪本章出场武器与关键道具的多维可选状态（`owner` 原主、`holder` 当前持有者、`attachment` 佩戴/握持部位、`visibility` 可见性、`usage_state` 使用态、`physical_state` 开合/展开等形态、`condition` 完好/受损、`quantity` 数量、`form_scale` 形制尺寸、`state` 简短状态说明、`transferred_to` 易手目标，按需填写即可）；\n\
6. 用与本章正文一致的语言提炼 2～3 句话 `synopsis`（本章剧情简要）与 1 句话 `hook_note`（章末悬念钩子）。\n\
{}",
        profile.content_language, contract::FIELDS
        )
    };
    let user = contract::input(&roster, chapter_num, chapter_title, chapter_text);
    let mut delta = client
        .checked_json("fast", &format!("archivist_ch{chapter_num:03}"), &sys, &user, 4800, contract::prepare)
        .await?;

    if let Some(syn) = delta.get("synopsis").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
        let hk = delta.get("hook_note").and_then(Value::as_str).unwrap_or("");
        let _ = upsert_chapter_synopsis_record(proj_dir, chapter_num, syn, hk);
    }

    // 1. 先合并新增场景并解析母场景归属，便于后续器物角色与大件布景解析 `anchored_scene_id`
    let mut scene_arr = styled.get("scene_sheets").and_then(Value::as_array).cloned().unwrap_or_default();
    if let Some(new_scenes) = delta.get("new_scenes").and_then(Value::as_array) {
        for ns in new_scenes {
            let nm = ns.get("name").and_then(Value::as_str).unwrap_or("").trim();
            if !nm.is_empty() && !scene_arr.iter().any(|s| names_match(s.get("name").and_then(Value::as_str).unwrap_or(""), &[], nm)) {
                let sid = next_asset_id("scene", &scene_arr);
                let mut item = ns.clone();
                if let Some((pid, rel)) = resolve_parent_scene_link(&scene_arr, &sid, &item) {
                    item["parent_scene_id"] = json!(pid); item["parent_scene_relation"] = json!(rel);
                }
                scene_arr.push(build_scene_card(&sid, &item, &v_style));
            }
        }
    }
    sanitize_scene_parent_links(&mut scene_arr);

    // 2. 增量合并新增角色与换装
    let mut char_arr = styled.get("character_sheets").and_then(Value::as_array).cloned().unwrap_or_default();
    super::asset_identity::route_passive_props(&mut delta, &char_arr, styled["prop_sheets"].as_array().map(Vec::as_slice).unwrap_or_default());
    let mut new_voice_seeds = Vec::new();
    if let Some(new_chars) = delta.get("new_characters").and_then(Value::as_array) {
        for nc in new_chars {
            let nm = nc.get("name").and_then(Value::as_str).unwrap_or("").trim();
            if nm.is_empty() { continue; }
            let matched = char_arr.iter_mut().find(|existing| {
                let ex_nm = existing.get("name").and_then(Value::as_str).unwrap_or("");
                let ex_al: Vec<String> = existing.get("aliases").and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect()).unwrap_or_default();
                names_match(ex_nm, &ex_al, nm)
            });
            if matched.is_none() {
                let cid = next_asset_id("char", &char_arr);
                let mut item = nc.clone();
                if let Some(sid) = resolve_scene_anchor_id(&scene_arr, &item) { item["anchored_scene_id"] = json!(sid); }
                char_arr.push(build_character_card(&cid, &item, &v_style));
                new_voice_seeds.push((cid, nc.clone()));
            }
        }
    }
    if let Some(updates) = delta.get("character_outfit_updates").and_then(Value::as_array) {
        for up in updates {
            let target_nm = up.get("name").and_then(Value::as_str).unwrap_or("").trim();
            let v_name = up.get("variant_name").and_then(Value::as_str).unwrap_or("").trim();
            let v_prompt = up.get("outfit_prompt").and_then(Value::as_str).unwrap_or("").trim();
            if target_nm.is_empty() || v_name.is_empty() || v_prompt.is_empty() { continue; }
            if let Some(ch) = char_arr.iter_mut().find(|c| {
                let ex_nm = c.get("name").and_then(Value::as_str).unwrap_or("");
                let ex_al: Vec<String> = c.get("aliases").and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect()).unwrap_or_default();
                names_match(ex_nm, &ex_al, target_nm)
            }) {
                let wd = ch.get("wardrobe_default").and_then(Value::as_str).unwrap_or("");
                if outfit_duplicates_default(wd, v_prompt) { continue; }
                let mut vars = ch.get("outfit_variants").and_then(Value::as_array).cloned().unwrap_or_default();
                if !vars.iter().any(|v| v.get("variant_name").and_then(Value::as_str) == Some(v_name)) {
                    vars.push(json!({ "variant_name": v_name, "outfit_prompt": v_prompt }));
                    ch["outfit_variants"] = json!(vars);
                }
            }
        }
    }

    // 3. 增量合并核心复用道具（过滤一次性杂物、词序/同义去重并归入 aliases、每章上限控制）
    let mut prop_arr = styled.get("prop_sheets").and_then(Value::as_array).cloned().unwrap_or_default();
    crate::drama::asset_identity::reconcile_roster(&mut delta, &char_arr, &prop_arr);
    let mut added_props = 0usize;
    for np in delta.get("new_props").and_then(Value::as_array).into_iter().flatten() {
        if !should_admit_prop(np) { continue; }
        let is_weapon = np.get("is_weapon").and_then(Value::as_bool) == Some(true);
        let raw_nm = np.get("name").and_then(Value::as_str).unwrap_or("").trim();
        for sub_nm in raw_nm.split(['／', '/']).map(str::trim).filter(|s| !s.is_empty()) {
            if crate::drama::asset_identity::matching_character(&char_arr, np, sub_nm).is_some() { continue; }
            if let Some(ex) = prop_arr.iter_mut().find(|p| {
                let al: Vec<String> = p.get("aliases").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect()).unwrap_or_default();
                prop_names_match(p.get("name").and_then(Value::as_str).unwrap_or(""), &al, sub_nm)
            }) { record_prop_alias(ex, sub_nm); continue; }
            if !is_weapon && added_props >= MAX_NEW_PROPS_PER_CHAPTER { continue; }
            let pid = next_asset_id("prop", &prop_arr);
            let mut single = np.clone();
            single["name"] = json!(sub_nm);
            if let Some(sid) = resolve_scene_anchor_id(&scene_arr, &single) { single["anchored_scene_id"] = json!(sid); }
            prop_arr.push(build_prop_card(&pid, &single, &v_style));
            added_props += 1;
        }
    }

    merge_scene_and_prop_variants(&mut scene_arr, &mut prop_arr, &delta);
    styled["from_bible_seed"] = json!(false);
    styled["updated_at"] = json!(utc_now_iso());
    styled["character_sheets"] = json!(char_arr);
    styled["scene_sheets"] = json!(scene_arr);
    styled["prop_sheets"] = json!(prop_arr);
    atomic_write_json(&assets_path, &styled)?;

    // 4. 同步补齐新角色到 voice_casting.json（保留已有角色音色不变）
    let cast_path = proj_dir.join("drama").join("voice_casting.json");
    let mut voice_cast = normalize_voice_cast(read_json_opt(&cast_path), &bible, Some(&styled));
    if let Some(vc_chars) = voice_cast.get_mut("characters").and_then(Value::as_array_mut) {
        for (cid, seed) in &new_voice_seeds {
            if let Some(target) = vc_chars.iter_mut().find(|v| v.get("character_id").and_then(Value::as_str) == Some(cid)) {
                if let Some(ga) = seed.get("gender_age").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                    target["gender_age"] = json!(ga);
                }
                if let Some(lang) = seed.get("language_or_dialect").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                    target["dialect_tag"] = json!(lang);
                    target["language_or_dialect"] = json!(lang);
                }
                if let Some(vp) = seed.get("voice_design_prompt").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
                    target["voice_design_prompt"] = json!(vp.trim());
                }
                if let Some(line) = seed.get("audition_line").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                    target["voice_samples"]["primary_timbre"]["transcript"] = json!(line);
                }
            }
        }
    }
    atomic_write_json(&cast_path, &voice_cast)?;

    // 5. 记录单章出场资产 ID 水位线账本（若模型空返回全部字段，不标为已同步，防止漏扫整章）
    let p_chars = delta.get("present_character_names").and_then(Value::as_array).cloned().unwrap_or_default();
    let p_scenes = delta.get("present_scene_names").and_then(Value::as_array).cloned().unwrap_or_default();
    let p_props = delta.get("present_prop_names").and_then(Value::as_array).cloned().unwrap_or_default();
    let d_anchors = delta.get("dramatic_anchors").and_then(Value::as_array).cloned().unwrap_or_default();
    let wp_raw = delta.get("weapon_prop_states").cloned().unwrap_or_else(|| json!([]));
    let wp_states = crate::drama::asset_gear_policy::normalize_gear_states(&wp_raw);
    let has_any_signal = !p_chars.is_empty() || !p_scenes.is_empty() || !p_props.is_empty() || !new_voice_seeds.is_empty();
    let ledger_path = proj_dir.join("drama").join("archivist_ledger.json");
    let mut ledger = read_json_opt(&ledger_path).unwrap_or_else(|| json!({"schema_version": "nw-archivist/2.1", "synced_chapters": [], "chapter_appearances": {}}));
    let mut synced: Vec<u32> = ledger.get("synced_chapters").and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_u64).map(|v| v as u32).collect())
        .unwrap_or_default();
    if has_any_signal && !synced.contains(&chapter_num) {
        synced.push(chapter_num);
        synced.sort_unstable();
    }
    ledger["synced_chapters"] = json!(synced);
    ledger["updated_at"] = json!(utc_now_iso());
    ledger["chapter_appearances"][chapter_num.to_string()] = json!({
        "present_character_names": p_chars, "present_scene_names": p_scenes, "present_prop_names": p_props,
        "dramatic_anchors": d_anchors, "weapon_prop_states": wp_states
    });
    let notes = contract::notes(&delta);
    if !notes.is_empty() {
        ledger["chapter_appearances"][chapter_num.to_string()]["chapter_state_observations"] = json!(notes);
    }
    atomic_write_json(&ledger_path, &ledger)?;
    Ok(())
}

/// 逐章运行场记 Agent 补齐尚未入账的章节（或强制全量逐章重扫），支持任意百章/千章规模。
pub async fn sync_project_archivist(app: Option<&AppHandle>, workspace_root: &Path, slug: &str, force_rescan: bool) -> AppResult<ProjectDetail> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    let all_nums = list_chapter_numbers(&proj_dir);
    if all_nums.is_empty() { return Err(AppError::invalid("当前项目尚无已落盘章节，无需执行场记清点")); }
    let ledger_path = proj_dir.join("drama").join("archivist_ledger.json");
    let already_synced: Vec<u32> = if force_rescan { Vec::new() } else {
        read_json_opt(&ledger_path).and_then(|d| d.get("synced_chapters").and_then(Value::as_array).cloned())
            .map(|a| a.iter().filter_map(Value::as_u64).map(|v| v as u32).collect()).unwrap_or_default()
    };
    let todo: Vec<u32> = all_nums.into_iter().filter(|n| !already_synced.contains(n)).collect();
    if todo.is_empty() { return get_project_detail(workspace_root, slug); }
    let titles = collect_chapter_titles(&proj_dir);
    let client = LLMClient::new(workspace_root, Some(proj_dir.join("logs"))).with_progress(app, slug, "archivist", 15);
    if let Some(warn) = ensure_initial_styled_assets(&client, &proj_dir, &todo).await {
        crate::novel::llm_log::emit_runtime_log(app, Some(&proj_dir.join("logs")), slug, "archivist", "warn", &warn);
        let mut ledger = read_json_opt(&ledger_path).unwrap_or_else(|| json!({"schema_version": "nw-archivist/2.1", "synced_chapters": [], "chapter_appearances": {}}));
        ledger["initial_stylist_warning"] = json!(warn);
        let _ = atomic_write_json(&ledger_path, &ledger);
    }
    for (idx, ch_num) in todo.iter().enumerate() {
        let pct = 10 + (((idx + 1) * 85) / todo.len()) as u8;
        let t = titles.get(ch_num).cloned().unwrap_or_else(|| format!("第{ch_num}章"));
        emit_progress(app, slug, "archivist", &format!("🧭 专职场记 Agent 正在清点第 {ch_num} 章《{t}》（{}/{}）人物、换装与核心道具...", idx + 1, todo.len()), pct);
        let text = fs::read_to_string(proj_dir.join("chapters").join(format!("ch_{ch_num:03}.md"))).unwrap_or_default();
        sync_single_chapter_archivist(&client, &proj_dir, *ch_num, &t, &text).await?;
    }
    clear_role_change_notice(&proj_dir);
    emit_progress(app, slug, "idle", "专职场记已完成逐章人物、换装、核心道具与剧情简要入账！", 100);
    get_project_detail(workspace_root, slug)
}
