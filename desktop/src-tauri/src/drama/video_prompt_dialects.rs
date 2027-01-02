//! 四大视频模型专属提示词方言（HappyWan / MiniMax H3 / Seedance 2.0 / Seedance 2.5）与一键多方言适配器。
//!
//! 关键不变量：
//! 1. 源稿统一保留 `@drama{id:name}` 与 `@drama{cid#voice/clip-cid-ref:name}`，保证 AI-Canvas / RenderLab 双向零损耗；
//! 2. 按目标模型选择提示词结构与标点（H3 英文 6 段 + `<d>[Chinese]`；HappyWan 中文四层 `「」/{}`；
//!    Seedance 2.0 按镜号无时间码；Seedance 2.5 整秒可用时间戳 + 手机防悬浮窗）；
//! 3. `adapt_episode_prompt_dialects` 可对已定稿单集一键补齐全部 4 套原生方言并落盘 `block.prompt_variants`。

use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use tauri::AppHandle;

use crate::drama::normalizer::{normalize_drama_pack, normalize_styled_assets, normalize_voice_cast};
use crate::drama::shotlist_postprocess::{bind_block_voice_tokens, hydrate_voice_cast_from_disk, sync_episode_derived_fields};
use crate::drama::video_prompt_adapter::{
    enforce_video_block_limits, resolve_video_model_spec, strip_object_speaker_mouths, VideoModelSpec,
};
use crate::novel::detail::{get_project_detail, ProjectDetail};
use crate::novel::llm::{emit_progress, LLMClient};
use crate::novel::storage::{atomic_write_json, read_json_opt, utc_now_iso};
use crate::response::{AppError, AppResult};
use crate::security::path_policy::resolve_project_dir;

/// 系统支持的全部 4 套原生视频提示词方言 ID。
pub const ALL_VIDEO_DIALECTS: &[&str] = &["happywan", "minimax_h3", "seedance_2_0", "seedance_2_5"];

fn build_common_cinema_rules(aspect: &str) -> String {
    let framing = match aspect {
        "9:16" => "9:16 竖屏专属构图".to_owned(),
        "16:9" => "16:9 横屏电影构图".to_owned(),
        _ => format!("{aspect} 构图"),
    };
    format!("{framing}。{}\n先看谁的选择或何种变化值得看，结合机位、光线与声场决定观众何时察觉。镜数、表演节奏和详略服从实际场景，单镜或多镜均可。已有摄影表和转场按原安排。无摄影表时按行动、视线或声音自然组织，不为时长加戏。画外声可跨镜，听者不代说。连续受力保留施力方、支点、方向和落点。切镜后保留持续接触与已发生的结果，接力沿用上游末态。叙述画面内能发生的变化，不复读设定或检查清单。素材标签放在台词之外。",super::director_payload::CLOCK)
}

/// 按目标模型生成专属底层方言指令（融合 `@drama` 占位与四大模型各自官方实测最优语法）。
pub fn build_dialect_prompt_directive(
    spec: VideoModelSpec,
    blk_sec: u32,
    aspect_ratio: &str,
    no_sub_no_bgm_lock: bool,
    dialogue_mode: &str,
) -> String {
    directive(spec, blk_sec, aspect_ratio, no_sub_no_bgm_lock, dialogue_mode, false)
}

/// 导演版在展开前交付声音槽位，镜数、切点与台词已锁，不重复套上自由分镜的时长和对白建议。
pub(super) fn locked_h3(spec: VideoModelSpec, seconds:u32, aspect:&str, lock:bool, mode:&str) -> String {
    directive(spec, seconds, aspect, lock, mode, true)
}

fn directive(spec:VideoModelSpec, blk_sec:u32, aspect_ratio:&str, no_sub_no_bgm_lock:bool, dialogue_mode:&str, locked:bool) -> String {
    let slot_rule = format!(
        "目标视频模型为 **{}**（单段请求 {}~{}s，项目单任务上限 {}s，各项独立计时）：单块视觉参考 ≤{} 个 `@drama{{id:名}}`、音频参考 ≤{} 个 `@drama{{cid#voice/clip-cid-ref:名}}`、总参考 ≤{} 个；严禁首尾帧与多图参考混写；严禁以 `故事围绕……展开：` 等摘要句开头；严禁空洞品质词（电影级/4K/8K/极致画质）。",
        spec.display_name, spec.min_sec, spec.max_sec, blk_sec, spec.max_images, spec.max_audios, spec.max_total_refs
    );
    let common = if locked {
        format!("画幅 {aspect_ratio}。人物图保留身份，动作按导演表演。场景参考随视角重构，接力图仅约束起始连续性。")
    } else { build_common_cinema_rules(aspect_ratio) };
    let silent = matches!(dialogue_mode, "silent_post_dub" | "silent_story");

    let dialect_body = match spec.id {
        "minimax_h3" => {
            let music_line = if no_sub_no_bgm_lock { "non_diegetic_music: N/A" } else { "non_diegetic_music: subtle restrained underscore ducked under dialogue" };
            let dlg_rule = if dialogue_mode == "silent_story" {
                "Action and location sound only. No speech, voice slots or spoken tags."
            } else if locked {
                "Use each assigned voice slot in its shot. Performance cues follow the selected viewpoint. A shot without slots carries only action and location sound."
            } else if silent {
                "Pure visual performance only (no `<d>` spoken tags); describe breathing, lip/expression cues and physical contact sounds."
            } else {
                "For supplied dialogue only, keep each original line verbatim in <d>[Chinese] 逐字台词</d> (use the actual language label) with a stable speaker tag (S1), (S2). Sync only clearly visible speaking lips. For an unseen mouth keep the voice over the chosen view. Never add a face to justify speech. Object speakers retain their form. Keep asset tags outside dialogue."
            };
            format!(
                "★ MiniMax H3 多参考六段。说明和画面用自然英文，资产标签与实际说话原文保留。各段独立起行。\n\
1. `subject_definitions:` One line. Assign each visual reference once using stable labels in order of first use, separated by semicolons, e.g. <Subject 1> (short visual cue) is @drama{{char-001:角色A}}. Do not assign physical file numbers.\n\
2. `summary:` For image references start with [reference generation], then one sentence on the change the viewer will notice.\n\
3. `retention_analysis:` Scope by subject and relevant shots, e.g. <Subject 1> (appears in [Shot 1]): partially_preserved - match identity, allow pose to change. Choose fully_preserved, partially_preserved, attribute_transfer or weak_reference according to actual use. Identify what transfers and what may change. Voice @drama{{cid#voice/clip-cid-ref:name}} means reference for timbre only. Do not infer an on-screen actor from an audio track.\n\
4. `detailed_description:` Put each shot on its own line. Direct attention with framing, camera movement or stillness. Place each critical clue where that viewpoint can see it. Use the defined <Subject N> at the point of action. Sustain physical continuity and agency across cuts. {dlg_rule}\n\
5. `overall_soundscape:` One concise line of concrete physical Foley and ambient sound.\n\
6. `{music_line}`"
            )
        }
        "seedance_2_0" => {
            let tail = if no_sub_no_bgm_lock { "无背景音乐，无字幕叠加，无水印。" } else { "台词间隙极克制氛围配乐，无字幕叠加，无水印。" };
            let dlg_rule = if silent {
                "本段纯画面演绎，不写同期台词标记，动作音效用 `<音效>` 标注。"
            } else {
                "同期对白严格写 `{角色用中文说：“逐字台词”}`（方言写明如 `{角色用方言说：“...”}`，台词内绝不塞 `@drama`），动作音效写 `<音效>`。"
            };
            format!(
                "★ **Seedance 2.0 原生方言（中文 · 无时间码 · 严禁出现 `【` 或 `】` 防乱码花字）**：\n\
- 规则：正文严禁出现 `【` 或 `】` 与精确时间码；极简绑定 `@drama{{...}}`（不复读服装）+ 1 句实拍光学锚点，随后用 实际镜号如 `镜头1：` 按时间顺接写出干净利落的纯正向动作与运镜，跨镜复现 `@drama{{...}}`；{dlg_rule}\n\
- 尾句：{tail}"
            )
        }
        "seedance_2_5" => {
            let tail = if no_sub_no_bgm_lock { "无背景音乐，无字幕叠加，无水印。" } else { "台词间隙极克制氛围配乐，无字幕叠加，无水印。" };
            let dlg_rule = if silent {
                "本段纯画面演绎，动作与环境音效用 `<音效>` 标注。"
            } else {
                "同期对白写 `{角色用中文说：“逐字台词”}`（台词内绝不塞 `@drama`），动作音效用 `<音效>`。"
            };
            format!(
                "★ **Seedance 2.5 原生方言（中文 · 镜号或整秒时间戳 · 无 `【】`）**：\n\
- 规则：正文严禁出现 `【` 或 `】`（手机信息仅在屏幕亮起、半空不出现悬浮弹窗）；开头 1 句极简绑定 `@drama{{...}}` 与电影光学定调（不复读服装），随后按实际镜头顺序写。只有边界均为整秒才可用时间戳，如 `镜头 1 [0:00-0:04]：`，有小数时只写镜号与动作先后，不把切点取整，跨镜复现 `@drama{{...}}`；{dlg_rule}\n\
- 尾句：{tail}"
            )
        }
        _ => {
            let tail = if no_sub_no_bgm_lock { "无背景音乐，画面中不出现字幕，无水印。" } else { "仅在台词间隙低声铺垫克制配乐、人声开口压低，画面中不出现字幕，无水印。" };
            let dlg_rule = if silent {
                "本段纯画面演绎，仅用 `{环境/动作音效}` 标注物理声音。"
            } else {
                "说话人动作后接 `说道：「逐字台词」`（`「」` 内绝不塞 `@drama`），环境与动作声写 `{具体物理音效}`。"
            };
            format!(
                "★ **Alibaba HappyWan 官方精简指令方言（中文 · 声画标点 `「」`/`{{}}`）**：\n\
1. 极简绑定与光学定调（2 句以内）：用 3~5 字短签绑定 `@drama{{...}}`（不复读服装），接 1 句正向实拍胶片光影定调；\n\
2. 时序分镜按实际镜号写主体、表演和视角。需对时且切点可用 0.1 秒精确表达时可附该镜时段，否则保留先后，不取整；{dlg_rule}\n\
3. 尾句：1 句极简声场总结 + `{tail}`"
            )
        }
    };

    format!("{slot_rule}\n{common}\n\n{dialect_body}")
}

/// 按目标模型执行确定性方言清洗（防 Seedance `【】` 触发花字、防 2.0 伪时间码残留）。
pub fn sanitize_dialect_prompt(raw: &str, spec: VideoModelSpec) -> String {
    let mut s = raw.replace("\r\n", "\n").trim().to_string();
    if spec.id == "minimax_h3" { s = super::h3_sections::normalize(&s); }
    while s.contains("。。") { s = s.replace("。。", "。"); }
    while s.contains("\n\n\n") { s = s.replace("\n\n\n", "\n\n"); }
    if matches!(spec.id, "seedance_2_0" | "seedance_2_5") {
        s = s.replace("【镜头与时间轴】", "分镜推进：").replace("【声音】", "声音：").replace('【', "").replace('】', "：");
        while s.contains("：：") { s = s.replace("：：", "："); }
    }
    if spec.id == "seedance_2_0" {
        if let Ok(re) = regex::Regex::new(r"\[\d{1,2}:\d{2}(?:\.\d)?\s*[-–—]\s*\d{1,2}:\d{2}(?:\.\d)?s?\]\s*|\[\d{2}\.\d-\d{2}\.\ds\]\s*") {
            s = re.replace_all(&s, "").to_string();
        }
    }
    s
}

/// 为已定稿单集一键补齐/适配多个视频模型原生方言，合并落盘至 `block.prompt_variants[dialect_id]`（零剧情漂移）。
pub async fn adapt_episode_prompt_dialects(
    app: Option<&AppHandle>,
    workspace_root: &Path,
    slug: &str,
    episode_num: u32,
    target_dialects: Option<Vec<String>>,
    force_all: bool,
) -> AppResult<ProjectDetail> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    let pack_path = proj_dir.join("drama").join("drama_pack.json");
    let pack = read_json_opt(&pack_path).ok_or_else(|| AppError::not_found("找不到 drama_pack.json，请先编译剧本与分镜"))?;
    let original_pack = pack.clone();
    let bible = read_json_opt(&proj_dir.join("story_bible.json")).unwrap_or_else(|| json!({}));
    let styled = normalize_styled_assets(read_json_opt(&proj_dir.join("drama").join("styled_assets.json")), &bible, None);
    let mut voice_cast = normalize_voice_cast(read_json_opt(&proj_dir.join("drama").join("voice_casting.json")), &bible, Some(&styled));
    hydrate_voice_cast_from_disk(&proj_dir, &mut voice_cast);
    let music_doc = crate::drama::story_score::for_use(&proj_dir);
    let Some(normalized) = adapt_snapshot(app, workspace_root, slug, episode_num, target_dialects, force_all,
        pack, &styled, &voice_cast, music_doc.as_ref()).await? else {
        return get_project_detail(workspace_root, slug);
    };
    if read_json_opt(&pack_path).as_ref() != Some(&original_pack) {
        return Err(AppError::invalid("适配过程中分镜已变化，请重新打开核对。未覆盖现稿。"));
    }
    atomic_write_json(&pack_path, &normalized)?;
    emit_progress(app, slug, "idle", &format!("EP{episode_num:03} 指定视频模型提示词已生成"), 100);
    get_project_detail(workspace_root, slug)
}

/// 对快照做同一套方言转写。调用方负责校验来源与发布，短片绝不借写小说的分镜文件。
#[allow(clippy::too_many_arguments)]
pub(crate) async fn adapt_snapshot(
    app: Option<&AppHandle>, workspace_root: &Path, slug: &str, episode_num: u32,
    target_dialects: Option<Vec<String>>, force_all: bool, mut pack: Value,
    styled: &Value, voice_cast: &Value, music_doc: Option<&Value>,
) -> AppResult<Option<Value>> {
    let proj_dir = resolve_project_dir(workspace_root, slug, true)?;
    let obj_speakers: Vec<String> = styled.get("character_sheets").and_then(Value::as_array)
        .map(|a| a.iter().filter(|c| c.get("is_object_speaker").and_then(Value::as_bool) == Some(true)).filter_map(|c| c.get("name").and_then(Value::as_str).map(String::from)).collect()).unwrap_or_default();

    let ep_snapshot = pack.get("episodes").and_then(Value::as_array)
        .and_then(|eps| eps.iter().find(|e| e.get("episode_num").and_then(Value::as_u64) == Some(episode_num as u64)))
        .cloned()
        .ok_or_else(|| AppError::not_found(format!("找不到 EP{episode_num:03}")))?;
    let blocks_snap = ep_snapshot.get("video_15s_blocks").and_then(Value::as_array).cloned().unwrap_or_default();
    if blocks_snap.is_empty() {
        return Err(AppError::invalid(format!("EP{episode_num:03} 当前没有分镜块可适配")));
    }

    let wanted: Vec<String> = target_dialects.filter(|v| !v.is_empty()).unwrap_or_else(|| ALL_VIDEO_DIALECTS.iter().map(|s| s.to_string()).collect());
    let aspect_ratio = ep_snapshot.get("aspect_ratio").and_then(Value::as_str).unwrap_or("9:16");
    let dialogue_mode = if ep_snapshot["adaptation_goal"]=="silent" {"silent_story"} else { ep_snapshot.get("dialogue_mode").and_then(Value::as_str).unwrap_or("audio_video_sync") };
    let no_bgm = pack.pointer("/compile_config/noSubNoBgmLock").and_then(Value::as_bool)
        .or_else(|| blocks_snap.first()?.get("no_sub_no_bgm_lock")?.as_bool()).unwrap_or(true);
    let locked = super::screenplay::is_supported_version(&ep_snapshot["director_version"]);
    let mut seen = HashSet::new();
    let mut targets = Vec::new();
    for id in wanted {
        let target = resolve_video_model_spec(&id).id.to_owned();
        if target == "minimax_h3" && !matches!(id.trim().to_ascii_lowercase().as_str(), "minimax_h3" | "minimax-h3" | "h3") {
            return Err(AppError::invalid(format!("未支持的视频提示词版本 {id}")));
        }
        if !seen.insert(target.clone()) || (locked && target == "minimax_h3") { continue; }
        let mut missing = super::director_payload::missing(&blocks_snap, &target, force_all);
        if !force_all {
            missing.retain(|&i| {
                let active = blocks_snap[i]["prompt_dialect"].as_str()
                    .or(ep_snapshot["target_video_model"].as_str()).unwrap_or("happywan");
                active != target || blocks_snap[i]["prompt"].as_str().is_none_or(|s| s.trim().is_empty())
            });
        }
        if !missing.is_empty() { targets.push((target, missing)); }
    }
    if targets.is_empty() {
        emit_progress(app, slug, "idle", "保留已锁导演主稿与现有提示词，无需调用模型", 100);
        return Ok(None);
    }
    let client = LLMClient::new(workspace_root, Some(proj_dir.join("logs"))).with_progress(app, slug, "drama_shotlist", 60);

    let mut generated_map: Vec<(String, HashMap<usize, String>)> = Vec::new();
    for (di, (raw_id, indices)) in targets.iter().enumerate() {
        let mut compact_blocks: Vec<Value> = indices.iter().map(|&i| super::director_payload::translation(&blocks_snap, i)).collect();
        let discovery = super::screenplay::briefing::discovery::translate(&ep_snapshot, &mut compact_blocks);
        let spec = resolve_video_model_spec(raw_id);
        let pct = 15 + (((di + 1) * 75) / targets.len()) as u8;
        emit_progress(app, slug, "drama_shotlist", &format!("正在为 EP{episode_num:03} 生成 {} 专属提示词 ({}/{})...", spec.display_name, di + 1, targets.len()), pct);
        let is_short_film = pack.pointer("/source/type").and_then(Value::as_str) == Some("short_film");
        let style_anchor = styled.get("visual_style_anchor").and_then(Value::as_str).map(str::trim).unwrap_or("");
        if is_short_film && !style_anchor.is_empty() {
            for blk in &mut compact_blocks {
                if let Some(obj) = blk.as_object_mut() {
                    obj.insert("visual_style".into(), json!(style_anchor));
                }
            }
        }
        let directive = build_dialect_prompt_directive(spec, spec.max_sec.min(15), aspect_ratio, no_bgm, dialogue_mode);
        let obj_note = if obj_speakers.is_empty() { String::new() } else { format!("\n【器物发声角色（绝不长嘴，仅本体震动传声）】：{}", obj_speakers.join("、")) };
        let sheet_note = if is_short_film && spec.id == "minimax_h3" {
            for block in &mut compact_blocks {
                super::film_h3_dialogue::Speakers::attach(block);
            }
            "\n【短片参考板与逐镜合同】：若任务含 `visual_style`，忠实融入画面风格且保持原媒介；多视角板/灰底仅作身份比例参考，在 retention_analysis 声明输出单一连续镜头、不复现分栏拼图或灰底。detailed_description 必须严格按 `camera_shots` 顺序输出 `[Shot 1]`..`[Shot M]`，每镜必须附带连续起止时码（如 `0–6s`）并覆盖总时长；每镜仅使用该镜 `camera_shots[i].visual_tags` 对应的 `<Subject N>`（空 `visual_tags` 镜头禁止出现 `<Subject N>`）；所有已定义 `<Subject N>` 须在对应镜头中使用；双态同一主体按时序演进，不生成复制体；对白逐字保留。每句按该镜 voices 顺序另起一句，原样复制 speaker_cue 的值并紧接 `<d>[语言] 原台词</d>`。听者反应、语气和画内外关系写在标记之前，发声编号与视觉编号各自独立。"
        } else {
            ""
        };
        let sys = format!(
            "你是专业 AI 视频提示词方言转换导演。请把已定稿的 {n} 个分镜块无损改写为 **{name}** 的原生最优方言。\n\
【绝对硬约束】：\n\
1. 严格保留全部 {n} 个块的顺序、剧情事实、逐字台词（`dialogue_lines` 一字不删改）以及每个块 `referenced_assets` 中的全部 `@drama{{...}}` 视觉与音色标签；\n\
2. 严禁删减或替换已给定的 `@drama{{...}}` ID（含 `scene-001__state-01`、`#voice/clip-...` 等），且严禁将 `@drama{{...}}` 塞入台词引号内；\n\
3. source_prompt 是已定稿的文字依据。逐镜对照 camera_shots，保留原对白分段、画内外、表演与顺序。声音槽位与原模型标签转为目标语言表达，导演内部字段不出现在成稿。按下方目标模型规范重写每个块的 `prompt`：\n{directive}{obj_note}{sheet_note}{discovery}\n\
逐项沿用原 block_index，允许不连续。严格输出单个 JSON Object：`{{\"blocks\": [{{\"block_index\": 1, \"prompt\": str}}]}}`，数组长度必须精确等于 {n}。",
            n = compact_blocks.len(), name = spec.display_name
        );
        let user = format!("【源分镜块列表（共 {} 块）】：\n{}", compact_blocks.len(), serde_json::to_string(&compact_blocks).unwrap_or_default());
        let res = if is_short_film {
            client.json_single_attempt("reasoning", &format!("dialect_ep{episode_num:02}_{}", spec.id),
                &sys, &user, Some(16384), crate::novel::llm::JsonPolicy::Checked(super::output_rows::prompts)).await?
        } else {
            client.checked_json("reasoning", &format!("dialect_ep{episode_num:02}_{}", spec.id),
                &sys, &user, 16384, super::output_rows::prompts).await?
        };
        let prompts: Vec<_> = super::output_rows::ordered(&res, &compact_blocks, spec.id == "minimax_h3", 1)
            .map_err(AppError::llm)?.into_iter().map(|(_,p)| sanitize_dialect_prompt(p,spec)).collect();
        if dialogue_mode=="silent_story" && spec.id=="minimax_h3" && prompts.iter().any(|p|super::h3_sections::has_spoken_line(p)){
            return Err(AppError::llm("无对白项目的 H3 转写包含发声台词，已保留原稿"));
        }
        generated_map.push((spec.id.to_string(), indices.iter().copied().zip(prompts).collect()));
    }

    if let Some(eps) = pack.get_mut("episodes").and_then(Value::as_array_mut) {
        if let Some(ep) = eps.iter_mut().find(|e| e.get("episode_num").and_then(Value::as_u64) == Some(episode_num as u64)) {
            let cur_dialect = ep.get("target_video_model").and_then(Value::as_str).unwrap_or("happywan").to_string();
            let mut avail: HashSet<String> = HashSet::new();
            if let Some(blks) = ep.get_mut("video_15s_blocks").and_then(Value::as_array_mut) {
                for (idx, blk) in blks.iter_mut().enumerate() {
                    if blk.get("prompt_variants").and_then(Value::as_object).is_none() {
                        blk["prompt_variants"] = json!({});
                    }
                    let cur_p = blk.get("prompt").and_then(Value::as_str).unwrap_or("").to_string();
                    let blk_d = blk.get("prompt_dialect").and_then(Value::as_str).unwrap_or(&cur_dialect).to_string();
                    if !cur_p.trim().is_empty() && blk.pointer(&format!("/prompt_variants/{blk_d}")).is_none() {
                        blk["prompt_variants"][&blk_d] = json!(cur_p);
                    }
                    for (did, prompts) in &generated_map {
                        let Some(prompt) = prompts.get(&idx) else { continue };
                        let spec = resolve_video_model_spec(did);
                        let mut tmp = blk.clone();
                        tmp["prompt"] = json!(prompt);
                        bind_block_voice_tokens(&mut tmp, voice_cast, spec);
                        enforce_video_block_limits(&mut tmp, spec);
                        strip_object_speaker_mouths(&mut tmp, &obj_speakers);
                        let clean_p = tmp.get("prompt").and_then(Value::as_str).unwrap_or("").to_string();
                        if locked {
                            super::director_payload::check_translation(blk, &clean_p)
                                .map_err(|why| AppError::llm(format!("{did} 第 {} 组 {why}，未覆盖任何版本", idx + 1)))?;
                        }
                        if !clean_p.is_empty() {
                            blk["prompt_variants"][did] = json!(clean_p);
                            if !locked && *did == cur_dialect { blk["prompt"] = json!(clean_p); blk["prompt_dialect"] = json!(did); }
                        }
                    }
                    if let Some(obj) = blk.get("prompt_variants").and_then(Value::as_object) {
                        for k in obj.keys() { avail.insert(k.clone()); }
                    }
                }
            }
            let mut ordered_avail: Vec<String> = ALL_VIDEO_DIALECTS.iter().filter(|d| avail.contains(**d)).map(|s| s.to_string()).collect();
            for k in avail { if !ordered_avail.contains(&k) { ordered_avail.push(k); } }
            ep["available_prompt_dialects"] = json!(ordered_avail);
            if locked {
                super::screenplay::refresh_variants(ep, &ep_snapshot);
            } else {
                sync_episode_derived_fields(ep, styled, voice_cast, music_doc);
            }
        }
    }
    pack["updated_at"] = json!(utc_now_iso());
    let normalized = if locked { pack } else {
        normalize_drama_pack(Some(pack)).ok_or_else(|| AppError::invalid("分镜包格式有误，已保留原稿"))?
    };
    Ok(Some(normalized))
}
