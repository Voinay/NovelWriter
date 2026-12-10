//! 四大视频模型专属提示词方言（HappyWan / MiniMax H3 / Seedance 2.0 / Seedance 2.5）与一键多方言适配器。
//!
//! 关键不变量：
//! 1. 源稿统一保留 `@drama{id:name}` 与 `@drama{cid#voice/clip-cid-ref:name}`，保证 AI-Canvas / RenderLab 双向零损耗；
//! 2. 按目标模型输出各自底层训练分布最优的原生结构与标点（H3 英文 6 段 + `<d>[Chinese]`；HappyWan 中文四层 `「」/{}`；
//!    Seedance 2.0 ≤500字无时间码无 `【】`；Seedance 2.5 时间戳无 `【】` + 手机防悬浮窗）；
//! 3. `adapt_episode_prompt_dialects` 可对已定稿单集一键补齐全部 4 套原生方言并落盘 `block.prompt_variants`。

use serde_json::{json, Value};
use std::collections::HashSet;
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

fn build_common_cinema_rules(blk_sec: u32, aspect_ratio: &str, max_dlg_chars: u32) -> String {
    let framing_rule = if aspect_ratio.trim() == "9:16" {
        "【9:16 竖屏专属构图】：严禁把双人/人+物机械硬塞成横屏式“画左、画右”并排挤边！优先用前后景纵深、过肩（OTS）、上下高度差或正反打单人近景（CU/MCU），每镜至多 1 主焦点 + 1 次焦点；起身/转身/后退前先给中全景留头脚空间；窄室内慎用大环绕与长横摇。"
    } else {
        "【16:9 横屏构图】：明确主次景深层次、180° 轴线与视线落点，双人对戏标明间距与前景参照物，严禁同拍混写固定机位与推拉摇移。"
    };
    let shot_budget = if blk_sec <= 18 {
        format!(
            "单段 {blk_sec} 秒聚焦 1 个主场景，按戏剧权重拆成 **3~4 个非均分镜头**（禁止机械平分 5 拍 × 3s）；全段对白总字数控制在 ≤{max_dlg_chars} 字，最后一句台词须在结束前 1.5~2 秒说完，末尾留 1.5~2 秒给眼神/呼吸/环境声落定。"
        )
    } else {
        format!(
            "单段 {blk_sec} 秒最多衔接 2 个相邻空间，按戏剧权重拆成 4~7 个非均分镜头；每句对白后留停顿与反应余味。"
        )
    };
    format!(
        "【共性导演与多模态 `@drama` 职责铁律】：\n\
- 参考职责隔离：角色 `@drama{{char-xxx:名}}` 仅锁五官发型与服装（不继承设定图站姿与灰底背景）；场景 `@drama{{scene-xxx:名}}` 仅锁建筑布局与主光色调（机位按本段分镜走）；音色 `@drama{{char-xxx#voice/clip-char-xxx-ref:名}}` 仅提供角色音色，严禁复用参考音频原话或底噪；**绝不把 `@drama{{...}}` 放进台词引号内**；已有参考图的角色/场景不再大段复读静态外貌，把篇幅留给**起始状态 → 物理边界防穿模（如始终站在门外/柜台外）→ 可见动作因果 → 微表情四步发力（眼神骤定/手顿 → 情绪渗出 → 肢体动作 → 1s 落定）→ 结尾落幅状态**。\n\
- {framing_rule}\n\
- {shot_budget}\n\
- 活人 vs 器物严格分流：仅活人开口写嘴部清楚与口型同步，同框不说话活人标明嘴唇闭合防串口型；器物/家具角色（`is_object_speaker`）严禁写嘴部/口型/张嘴，必须写保持原物外观不长嘴、本体微震传声；同一时段禁混冲突运镜（如固定机位+推拉）。"
    )
}

/// 按目标模型生成专属底层方言指令（融合 `@drama` 占位与四大模型各自官方实测最优语法）。
pub fn build_dialect_prompt_directive(
    spec: VideoModelSpec,
    blk_sec: u32,
    aspect_ratio: &str,
    no_sub_no_bgm_lock: bool,
    dialogue_mode: &str,
) -> String {
    let slot_rule = format!(
        "目标视频模型为 **{}**（单段 {}~{}s，当前 {}s）：单块视觉参考 ≤{} 个 `@drama{{id:名}}`、音频参考 ≤{} 个 `@drama{{cid#voice/clip-cid-ref:名}}`、总参考 ≤{} 个；严禁首尾帧与多图参考混写；严禁以 `故事围绕……展开：` 等摘要句开头；严禁空洞品质词（电影级/4K/8K/极致画质）。",
        spec.display_name, spec.min_sec, spec.max_sec, blk_sec, spec.max_images, spec.max_audios, spec.max_total_refs
    );
    let max_dlg = if spec.id == "minimax_h3" { 25 } else { 32 };
    let common = build_common_cinema_rules(blk_sec, aspect_ratio, max_dlg);
    let silent = dialogue_mode == "silent_post_dub";

    let dialect_body = match spec.id {
        "minimax_h3" => {
            let music_line = if no_sub_no_bgm_lock { "non_diegetic_music: N/A" } else { "non_diegetic_music: subtle restrained underscore ducked under dialogue" };
            let dlg_rule = if silent {
                "Pure visual performance only (no `<d>` spoken tags); describe breathing, lip/expression cues and physical contact sounds."
            } else {
                "Spoken lines MUST keep verbatim Chinese inside `<d>[Chinese] 逐字台词</d>` introduced by fixed speaker tags `(S1)`/`(S2)`, e.g. `<Subject 1> (S1), speaking clearly with synced lips: <d>[Chinese] 余额四十七块八。</d>`; silent co-frame humans add `lips remain closed`; object speakers write `retains inanimate object form with no mouth, resonant vibration emits voice: <d>[Chinese] ... </d>` (never put `@drama` inside `<d>`)."
            };
            format!(
                "★ **MiniMax H3 原生 Full-reference 英文 6 段方言（严格输出以下 6 个英文段落标签，画面描述用简洁精准英文，中文台词 100% 保留原汉字写在 `<d>[Chinese] ...</d>` 内）**：\n\
1. `subject_definitions:` First bind every visual `@drama{{id:name}}` to `<Subject 1>`, `<Subject 2>`, etc. (e.g. `<Subject 1> is @drama{{char-001:陆拾}} ...; <Subject 2> is @drama{{scene-001:凶宅客厅}} ...`), plus brief opening physical start state & anti-clipping boundary.\n\
2. `summary:` One concrete visual sentence of what happens in this {blk_sec}s clip.\n\
3. `retention_analysis:` State narrow authority per asset: visual subjects `fully_preserved` (identity/costume only, pose/expression follow shot) or `partially_preserved` (room layout/lighting); every speaking voice `@drama{{cid#voice/clip-cid-ref:name}}: reference - voice timbre only, spoken words follow the Chinese script.`\n\
4. `detailed_description:` 3~4 weighted shots covering 00:00.000 to 00:{blk_sec:02}.000 using `[Shot 1] ... [Shot 2] At 00:04.000, ...` (last shot reserves 1.5-2s ending reaction/breath). {dlg_rule} Reuse `<Subject N>` consistently.\n\
5. `overall_soundscape:` Concrete physical SFX, room tone, and non-verbal breaths only (do NOT repeat dialogue text).\n\
6. `{music_line}` (must end with exact `non_diegetic_music: N/A` when BGM is locked; no subtitles, no watermark)."
            )
        }
        "seedance_2_0" => {
            let tail = if no_sub_no_bgm_lock { "无背景音乐，无字幕叠加，无水印。" } else { "台词间隙极克制氛围配乐，无字幕叠加，无水印。" };
            let dlg_rule = if silent {
                "本段纯画面演绎，不写同期台词标记，动作音效用 `<音效>` 标注。"
            } else {
                "同期对白严格写 `{角色用中文说：“逐字台词”}`（方言写明如 `{马桶圈用东北话说：“...”}`，台词内绝不塞 `@drama`），动作音效写 `<音效>`。"
            };
            format!(
                "★ **Seedance 2.0 原生方言（中文紧凑 ≤500 字 · 严禁时间码 · 严禁任何 `【】` 括号防乱码花字）**：\n\
- **绝对禁令**：正文严禁出现 `【` 或 `】`（2.0 会把 `【】` 识别为画面花字导致叠字乱码！），严禁写 `[00.0-03.0s]` 精确时间码（2.0 不识别时间码）。\n\
- 结构（总长 260~480 字）：\n\
  第一段：极简交代每个 `@drama{{...}}` 职责（图锁外观/空间、音色参考 `@drama{{cid#voice/...}}` 仅控声线）与本段起始站位、物理防穿模边界、主光影。\n\
  分镜段：用 `镜头1：`、`镜头2：`、`镜头3：`（3~4 镜）按因果顺接推进，**跨镜再次提到同一角色/道具/场景时复现同一 `@drama{{...}}` 标签**；{dlg_rule} 末镜写明结尾落幅与 1.5 秒呼吸留白。\n\
  尾句：{tail}"
            )
        }
        "seedance_2_5" => {
            let tail = if no_sub_no_bgm_lock { "无背景音乐，无字幕叠加，无水印。" } else { "台词间隙极克制氛围配乐，无字幕叠加，无水印。" };
            let dlg_rule = if silent {
                "本段纯画面演绎，动作与环境音效用 `<音效>` 标注。"
            } else {
                "同期对白写 `{角色用中文说：“逐字台词”}`（方言写明口音，单镜台词只写一次，台词内绝不塞 `@drama`），动作音效用 `<音效>`。"
            };
            format!(
                "★ **Seedance 2.5 原生方言（中文 320~620 字 · 时间戳分段 · 严禁任何 `【】` 括号防乱码花字）**：\n\
- **绝对禁令**：正文严禁出现 `【` 或 `】`（防触发画面花字叠字）；凡涉手机屏幕、消息或通知，必须写明“文字与通知仅在手机屏幕表面亮起，半空不出现悬浮弹窗”。\n\
- 结构：\n\
  第一段：点明 `@drama{{...}}` 各自职责（角色锁外观不锁站姿、场景锁布局、音色参考 `@drama{{cid#voice/...}}` 按本镜台词新演）+ 本段起始状态与主光影。\n\
  分镜段：按 `镜头 1 [0:00-0:04]：`、`镜头 2 [0:04-0:09]：`… 写出 3~4 个互不重叠、首尾紧接且末镜结束等于 `0:{blk_sec:02}` 的区间；单句短促利落，反应镜保留完整四步微表情弧线，跨镜再提主体复现 `@drama{{...}}`；{dlg_rule}\n\
  尾句：{tail}"
            )
        }
        _ => {
            let tail = if no_sub_no_bgm_lock { "无背景音乐，画面中不出现字幕，无水印。" } else { "仅在台词间隙低声铺垫克制配乐、人声开口压低，画面中不出现字幕，无水印。" };
            let dlg_rule = if silent {
                "本段纯画面演绎，仅用 `{环境/动作音效}` 标注物理声音与空间混响。"
            } else {
                "严格使用 HappyWan 声画标点：说话人动作后接 `说道：「逐字台词」`（带非语言语气写 `「<轻笑/叹息/吸气>逐字台词」`，`「」` 内严禁塞 `@drama`），环境与动作声写 `{具体物理音效与空间混响}`。"
            };
            format!(
                "★ **Alibaba HappyWan 原生四层自然指令方言（中文 350~680 字 · 原生声画标点 `「」`/`{{}}`）**：\n\
1. 参考与起始（2~3 句）：先逐一点名本段每个 `@drama{{...}}` 管什么、不管什么（角色锁五官服装不锁站姿、场景锁空间布局、音色 `@drama{{cid#voice/...}}` 仅提供音色不复用原录音），再写清画面成像质感、主光影、人物起始站位与防穿模物理边界。\n\
2. 分镜时序（3~4 个按戏剧权重非均分的时间区间，首尾紧接铺满 `0:00` 至 `0:{blk_sec:02}`）：每段写 `(0:00-0:04) 镜头1，景别与机位：……`，清晰交代动作因果、微表情与终点落幅；{dlg_rule}\n\
3. 声音与约束（末尾一段）：总结声场主次（人声清晰、环境底噪退薄与混响）、同框闭嘴/器物共鸣规则，固定落句：`{tail}`"
            )
        }
    };

    format!("{slot_rule}\n{common}\n\n{dialect_body}")
}

/// 按目标模型执行确定性方言清洗（防 Seedance `【】` 触发花字、防 2.0 伪时间码残留）。
pub fn sanitize_dialect_prompt(raw: &str, spec: VideoModelSpec) -> String {
    let mut s = raw.replace("\r\n", "\n").trim().to_string();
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
    let mut pack = read_json_opt(&pack_path).ok_or_else(|| AppError::not_found("找不到 drama_pack.json，请先编译剧本与分镜"))?;
    let bible = read_json_opt(&proj_dir.join("story_bible.json")).unwrap_or_else(|| json!({}));
    let styled = normalize_styled_assets(read_json_opt(&proj_dir.join("drama").join("styled_assets.json")), &bible, None);
    let mut voice_cast = normalize_voice_cast(read_json_opt(&proj_dir.join("drama").join("voice_casting.json")), &bible, Some(&styled));
    if hydrate_voice_cast_from_disk(&proj_dir, &mut voice_cast) {
        let _ = atomic_write_json(&proj_dir.join("drama").join("voice_casting.json"), &voice_cast);
    }
    let music_doc = read_json_opt(&proj_dir.join("drama").join("music_pack.json"));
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
    let dialogue_mode = ep_snapshot.get("dialogue_mode").and_then(Value::as_str).unwrap_or("audio_video_sync");
    let no_bgm = pack.pointer("/compile_config/noSubNoBgmLock").and_then(Value::as_bool).unwrap_or(true);
    let blk_sec = blocks_snap.first().and_then(|b| b.get("duration_sec")).and_then(Value::as_u64).unwrap_or(15) as u32;
    let client = LLMClient::new(workspace_root, Some(proj_dir.join("logs"))).with_progress(app, slug, "drama_shotlist", 60);

    let compact_blocks: Vec<Value> = blocks_snap.iter().enumerate().map(|(i, b)| json!({
        "block_index": b.get("block_index").and_then(Value::as_u64).unwrap_or((i + 1) as u64),
        "duration_sec": b.get("duration_sec").and_then(Value::as_u64).unwrap_or(blk_sec as u64),
        "beat_summary": b.get("beat_summary").or_else(|| b.get("summary")).and_then(Value::as_str).unwrap_or(""),
        "dialogue_lines": b.get("dialogue_lines").cloned().unwrap_or_else(|| json!([])),
        "referenced_assets": b.get("referenced_assets").cloned().unwrap_or_else(|| json!([])),
        "source_prompt": b.get("prompt").or_else(|| b.get("video_prompt_15s")).and_then(Value::as_str).unwrap_or(""),
    })).collect();

    let mut generated_map: Vec<(String, Vec<String>)> = Vec::new();
    for (di, raw_id) in wanted.iter().enumerate() {
        let spec = resolve_video_model_spec(raw_id);
        let already_all = !force_all && blocks_snap.iter().all(|b| {
            b.pointer(&format!("/prompt_variants/{}", spec.id)).and_then(Value::as_str).is_some_and(|s| !s.trim().is_empty())
        });
        if already_all { continue; }
        let pct = 15 + (((di + 1) * 75) / wanted.len().max(1)) as u8;
        emit_progress(app, slug, "drama_shotlist", &format!("正在为 EP{episode_num:03} 生成 {} 专属提示词 ({}/{})...", spec.display_name, di + 1, wanted.len()), pct);
        let directive = build_dialect_prompt_directive(spec, blk_sec, aspect_ratio, no_bgm, dialogue_mode);
        let obj_note = if obj_speakers.is_empty() { String::new() } else { format!("\n【器物发声角色（绝不长嘴，仅本体震动传声）】：{}", obj_speakers.join("、")) };
        let sys = format!(
            "你是专业 AI 视频提示词方言转换导演。请把已定稿的 {n} 个分镜块无损改写为 **{name}** 的原生最优方言。\n\
【绝对硬约束】：\n\
1. 严格保留全部 {n} 个块的顺序、剧情事实、逐字台词（`dialogue_lines` 一字不删改）以及每个块 `referenced_assets` 中的全部 `@drama{{...}}` 视觉与音色标签；\n\
2. 严禁删减或替换已给定的 `@drama{{...}}` ID（含 `scene-001__state-01`、`#voice/clip-...` 等），且严禁将 `@drama{{...}}` 塞入台词引号内；\n\
3. 严格按下方目标模型原生方言规范重写每个块的 `prompt`：\n{directive}{obj_note}\n\
严格输出单个 JSON Object：`{{\"blocks\": [{{\"block_index\": 1, \"prompt\": str}}]}}`，数组长度必须精确等于 {n}。",
            n = compact_blocks.len(), name = spec.display_name
        );
        let user = format!("【源分镜块列表（共 {} 块）】：\n{}", compact_blocks.len(), serde_json::to_string_pretty(&compact_blocks).unwrap_or_default());
        let res = client.call_json("reasoning", &format!("dialect_ep{episode_num:02}_{}", spec.id), &sys, &user, Some(16384)).await?;
        let out_arr = res.get("blocks").and_then(Value::as_array).ok_or_else(|| AppError::llm(format!("{} 提示词适配未返回 blocks 数组", spec.display_name)))?;
        if out_arr.len() != compact_blocks.len() {
            return Err(AppError::llm(format!("{} 提示词适配返回块数 ({}) 与源分镜 ({}) 不一致", spec.display_name, out_arr.len(), compact_blocks.len())));
        }
        let prompts: Vec<String> = out_arr.iter().map(|it| it.get("prompt").and_then(Value::as_str).unwrap_or("").trim().to_string()).collect();
        generated_map.push((spec.id.to_string(), prompts));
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
                        let spec = resolve_video_model_spec(did);
                        let mut tmp = blk.clone();
                        tmp["prompt"] = json!(prompts[idx]);
                        bind_block_voice_tokens(&mut tmp, &voice_cast, spec);
                        enforce_video_block_limits(&mut tmp, spec);
                        strip_object_speaker_mouths(&mut tmp, &obj_speakers);
                        let clean_p = tmp.get("prompt").and_then(Value::as_str).unwrap_or("").to_string();
                        if !clean_p.is_empty() {
                            blk["prompt_variants"][did] = json!(clean_p);
                            if *did == cur_dialect { blk["prompt"] = json!(clean_p); blk["prompt_dialect"] = json!(did); }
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
            sync_episode_derived_fields(ep, &styled, &voice_cast, music_doc.as_ref());
        }
    }
    pack["updated_at"] = json!(utc_now_iso());
    let normalized = normalize_drama_pack(Some(pack)).unwrap_or_else(|| json!({}));
    atomic_write_json(&pack_path, &normalized)?;
    emit_progress(app, slug, "idle", &format!("EP{episode_num:03} 四套视频模型专属提示词已生成！"), 100);
    get_project_detail(workspace_root, slug)
}
