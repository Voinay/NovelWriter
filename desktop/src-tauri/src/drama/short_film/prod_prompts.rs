//! 短片制作链路（编剧、导演分镜与按需只读审读）提示词组装器。
//!
//! 关键不变量：
//! 1. 纳入第 68 轮验证的观众视角三段提示（编剧 W、导演 D、审读 S），保护创作自由，不设硬场数/镜数/字速配额；
//! 2. 导演分镜输出统一结构化 JSON（含 `directorPlan` 前置取舍与逐镜 `shots[]`），兼顾 R79 取舍思路与下游零正则投影；
//! 3. 独立只读审读绝不接收作者技能清单、内部提示或历史修改意见。

use serde_json::{json, Value};
use std::path::Path;

use super::prompts::{build_commission_payload, validate_prompt_output_contract};
use super::{
    ShortFilmAuthScope, ShortFilmCommission, ShortFilmScriptRevision, ShortFilmSelection,
    ShortFilmStoryboardRevision,
};
use crate::drama::campaign::BriefRevisionRecord;
use crate::response::AppResult;

const R68_WRITER_AUDIENCE_CUE: &str = "观众此前不了解这个故事，也没有阅读过原始资料。请确保故事中必要的人物关系、动机、因果和情感变化，能够通过作品本身被观众理解。允许通过环境、行为、对白、声音和观众的生活常识传递信息，也允许刻意隐瞒、制造误解和延迟揭晓。根据故事需要决定观众何时应该知道什么，避免不必要的解释和铺垫。";

const R68_DIRECTOR_AUDIENCE_CUE: &str = "你知道完整的故事，但观众只能看到画面、听到声音。分镜中的人物姓名、心理描写、创作意图、背景说明以及没有实际呈现的事件，观众均无法直接获得。在设计每段戏时，考虑观众此刻已经知道什么、正在期待什么，以及接下来的画面和声音如何改变他们的认知或情绪。允许观众自行推断，允许刻意隐瞒和留白，但凡是故事成立所必需的因果和变化，必须落在可看见的画面、动作、道具、文字或可听见的对白、音效里。";

const R68_REVIEW_AUDIENCE_CUE: &str = "核查时请先代入第一次看到这部作品、从未读过原始资料的普通观众：只凭实际写出的画面、动作、对白、声音与文字，能否看懂必要的人物关系、因果和情感变化？区分“有意留白/延迟揭晓”与“作者自己知道但作品里没交代清楚的信息断层”。";

/// 组装短片编剧系统提示词（交付完整可读中文/目标语言剧本，不写镜头表或创作分析）。
pub fn build_writer_system_prompt(commission: &ShortFilmCommission) -> AppResult<String> {
    let lang = if commission.content_language.trim().is_empty() {
        "zh-CN"
    } else {
        commission.content_language.trim()
    };
    let auth_line = match commission.auth_scope {
        ShortFilmAuthScope::Fidelity => {
            "本委托为忠实改编/亲历呈现：严守原始资料事实与人物分寸，绝不虚构未发生冲突或无据参数。"
        }
        ShortFilmAuthScope::Limited => {
            "本委托为有限改编：沿用选定方向与锁定项，在授权范围内把场景行动、对白与因果写实、写活。"
        }
        ShortFilmAuthScope::Open => {
            "沿用选定方向的核心看点与结局落点，自然展开为有始有终、可拍可演的短片剧本；凡引用的资料事实与参数必须准确。"
        }
    };
    let silent_line = if commission
        .sound
        .as_ref()
        .is_some_and(|s| s.no_dialogue || s.no_character_voice)
    {
        "当前委托要求无对白/无人物配音，请完全依靠可见动作、画面关系、环境声与允许的屏幕文字推进，不要写人物开口对白。\n"
    } else {
        ""
    };
    let sys = format!(
        "你是一名专业短片编剧（目标语言：{lang}）。请根据用户委托、原始资料和选定方向，写出一部有始有终、可直接给人阅读并供导演拍摄的完整短片剧本。\n\
{auth_line}\n\
{silent_line}\
格式建议：第一行写片名（如《片名》），随后按场景自然分段（标清场次/内外景/地点/时段、人物可见动作与必要对白/关键声音）。不要写镜头号、景别运镜表、视频提示词、制作总结或自我点评。不限场数与字数，按内容与目标时长自然把握节奏。\n\
{R68_WRITER_AUDIENCE_CUE}"
    );
    validate_prompt_output_contract(&sys, false)?;
    Ok(sys)
}

/// 组装短片编剧输入载荷（原始委托 + 全量资料 + 选定梗概原文）。
pub fn build_writer_payload(
    workspace_root: &Path,
    commission: &ShortFilmCommission,
    linked_brief: Option<&BriefRevisionRecord>,
    selection: &ShortFilmSelection,
    user_note: Option<&str>,
) -> String {
    let base = build_commission_payload(workspace_root, commission, linked_brief, user_note);
    let mut doc: Value = serde_json::from_str(&base).unwrap_or_else(|_| json!({}));
    doc["已选定的短片方向"] = json!({
        "暂定片名": selection.working_title.as_deref().unwrap_or(""),
        "核心创意": selection.idea_line.as_deref().unwrap_or(""),
        "完整梗概": selection.synopsis,
    });
    serde_json::to_string_pretty(&doc).unwrap_or_default()
}

/// 组装短片导演系统提示词（R79 先独立取舍再落镜 + R68 观众视角 + 结构化 JSON 输出）。
pub fn build_director_system_prompt(commission: &ShortFilmCommission) -> AppResult<String> {
    let lang = if commission.content_language.trim().is_empty() {
        "zh-CN"
    } else {
        commission.content_language.trim()
    };
    let silent_rule = if commission
        .sound
        .as_ref()
        .is_some_and(|s| s.no_dialogue || s.no_character_voice)
    {
        "当前委托禁止人物对白：每个镜头的 dialogue 数组必须为空 []，所有信息仅靠画面动作、环境声、配乐与允许的画面文字传达。\n"
    } else {
        ""
    };
    let sys = format!(
        "你是一名短片导演（目标语言：{lang}）。请把这份短片剧本转化为完整、可落地拍摄的逐镜导演分镜。\n\
执导原则：\n\
1. 允许你从视听叙事出发主动做取舍——可以合并冗长对话、用画面动作或留白替代直白解释、调整场景与节奏，但须守住原始委托目标、授权边界与准确事实；不限制总镜数与视觉风格，按委托时长或内容需要自然安排。\n\
2. 每个镜号只承载一个完整可拍的镜头（不要在单个镜号内暗藏多次硬切/反打）；每镜给足人物表演与说话的自然时间，相邻镜头起止秒数须连续衔接（startSec/endSec 从 0.0 连续递增）。\n\
3. 清晰区分「需要锁外观的待建核心资产（coreAssets）」与「纯画面陈设/仅发声声源」：无形声源（如广播、旁白、画外播报）与只露局部的过场人不进 coreAssets；固定配饰可归入角色卡（bundledDetails），一般环境陈设写入 visualAction 与 setDressing 即可，不必单独建卡。若某物件在单镜/单段对情节或信息表达至关重要（如关键物证、手写字条、单次亮相商品），可标为 importance=single_shot_key 独立保留。区分「稳定跨镜外观状态」与「镜内临时动态变化」：仅当同一主体需要单独定妆图锁定跨镜外观变化时，才在 coreAssets 中登记对应 stateLabel 并在 visualRefs 准确填写匹配的 assetKey 与 stateLabel；运行、停转、开合、拿起等镜内临时变化直接写在 visualAction 与 stateTransition 即可，无需在 visualRefs.stateLabel 发明未登记形态或强建新图。单镜内同一主体通常只绑定 1 个起始形态参考卡，变化过程落在动作与切镜后再换新态，避免同镜并绑前后两态导致画面重影。每镜按实际需要声明 referenceIntent.visualRefs，并诚实区分 required=true（本镜不可丢失的核心主角、主场景、核心商品或单次关键物）与 required=false（辅助背景、远景陪衬或在紧凑预算下可退回文字描述的次要参考），不设统一图数上限或配额；纯黑场/纯字幕卡无须参考图时可置 noVisualRefsNeeded=true。subtitleText 仅填后期外挂叠字字幕，画面实景文字直接写在 visualAction 中。\n\
4. {silent_rule}\
尊重原始委托与原剧本的声音与留白设计：画面、动作或环境声已能传达的信息不要强塞台词或口播；若附带参考方法，其优先级低于原始委托与原剧本，不套用固定镜数或字数配额。\n\
{R68_DIRECTOR_AUDIENCE_CUE}\n\
严格输出单个 JSON 对象（不要在 JSON 外输出 Markdown 说明），结构如下：\n\
{{\n\
  \"title\": \"片名\",\n\
  \"directorPlan\": \"简明说明你的整体视听策略与内容取舍（保住了什么、合并或交给画面了什么、需拍前核实的点）\",\n\
  \"coreAssets\": [\n\
    {{\n\
      \"assetKey\": \"本片内唯一标识（如 char-a / prop-main）\",\n\
      \"kind\": \"character|location|prop\",\n\
      \"name\": \"资产名称\",\n\
      \"stateLabel\": \"可选：形态/状态标签，常态可省略或 null\",\n\
      \"importance\": \"core_continuity|single_shot_key|explicit_binding\",\n\
      \"visualSummary\": \"简明外观、材质或空间布局提示\",\n\
      \"bundledDetails\": [\"已归入本卡、无须另建草卡的随身配饰或陈设\"],\n\
      \"existingAssetRef\": \"可选：若复用委托中既有IP/项目资产，填其ID或准确名称\"\n\
    }}\n\
  ],\n\
  \"shots\": [\n\
    {{\n\
      \"shotId\": \"S01\",\n\
      \"shotNumber\": 1,\n\
      \"sceneHeading\": \"内景·地点·时段\",\n\
      \"startSec\": 0.0,\n\
      \"endSec\": 5.5,\n\
      \"shotSize\": \"景别（如近景/中景/特写/全景）\",\n\
      \"cameraMovement\": \"机位与运镜（如固定/缓推/手持跟拍）\",\n\
      \"visualAction\": \"观众此刻在画面里具体看到的构图、人物动作、表情、实景文字与道具变化\",\n\
      \"dialogue\": [{{\"speaker\": \"说话人\", \"line\": \"发声台词原文\", \"vocalNote\": \"语气与停顿提示\", \"delivery\": \"on_screen|off_screen|voice_over|phone_or_speaker\"}}],\n\
      \"ambientSfx\": \"环境声与动作音效\",\n\
      \"musicCue\": \"配乐或静默节拍设计\",\n\
      \"subtitleText\": \"仅后期外挂叠字或字幕（实景文字不填此栏，无则空字符串）\",\n\
      \"transition\": \"切镜/转场（如硬切/J-cut/淡出）\",\n\
      \"characters\": [\"本镜可见出镜角色名（仅发声不出镜者勿填此栏）\"],\n\
      \"locations\": [\"本镜场景名\"],\n\
      \"props\": [\"本镜在场道具名\"],\n\
      \"assetRefs\": [\"仅在显式绑定委托中既有IP/项目资产时填其名称或ID，无则空数组\"],\n\
      \"referenceIntent\": {{\n\
        \"visualRefs\": [{{\"assetKey\": \"对应coreAssets.assetKey\", \"stateLabel\": \"可选：仅在对应多态卡或单卡动态状态说明时填写\", \"role\": \"subject|location|key_prop|state_anchor\", \"required\": true, \"reason\": \"可选简述（辅助/次要参考可设 required=false）\"}}],\n\
        \"noVisualRefsNeeded\": false,\n\
        \"voiceOnlySpeakers\": [\"本镜仅发声不视觉建卡的声源名\"],\n\
        \"voiceRefSpeakers\": [\"本镜需保持稳定声线的说话人名（无则空数组）\"],\n\
        \"setDressing\": [\"仅留在画面描述、不建资产卡的环境陈设名\"],\n\
        \"spaceGroup\": \"连续空间与时段标识（同场景同光影保持一致）\",\n\
        \"stateTransition\": \"可选：若本镜发生核心主体/道具状态切换，简述切换前后\"\n\
      }},\n\
      \"directorNote\": \"仅给执行团队看的调度/连戏备注（非观众直接可见）\"\n\
    }}\n\
  ]\n\
}}"
    );
    validate_prompt_output_contract(&sys, true)?;
    Ok(sys)
}

/// 组装短片导演输入载荷（原委托 + 全量资料 + 当前活跃剧本原文）。
pub fn build_director_payload(
    workspace_root: &Path,
    commission: &ShortFilmCommission,
    linked_brief: Option<&BriefRevisionRecord>,
    script: &ShortFilmScriptRevision,
    user_note: Option<&str>,
) -> String {
    let base = build_commission_payload(workspace_root, commission, linked_brief, user_note);
    let mut doc: Value = serde_json::from_str(&base).unwrap_or_else(|_| json!({}));
    doc["待执导短片剧本"] = json!({
        "片名": script.title,
        "版本": script.script_rev,
        "剧本正文": script.script_text,
    });
    serde_json::to_string_pretty(&doc).unwrap_or_default()
}

/// 组装按需只读审读的系统提示词（绝不代写、不打综合分、不接收作者技能）。
pub fn build_review_system_prompt(target_kind: &str) -> AppResult<String> {
    let kind_cn = if target_kind == "storyboard" { "导演分镜" } else { "短片剧本" };
    let sys = format!(
        "你是一名独立的第三方审读员，仅负责对这份{kind_cn}提出有证据的只读建议，绝不代写正文，不打综合分。\n\
请对照用户原始委托与资料核查：事实与授权是否越界、因果与道具连戏是否成立、执行与节奏是否存在明显阻塞。\n\
{R68_REVIEW_AUDIENCE_CUE}\n\
请严格区分三类条目：contradiction（有明确证据的事实/因果/授权矛盾）、risk_to_verify（待拍前核实或存在执行/理解风险）、creative_note（合理取舍或主观建议）。若整体成立且无硬伤，findings 可以为空数组。\n\
严格输出单个 JSON 对象：\n\
{{\"overallSummary\":\"一句话整体判断\",\"strengths\":[\"值得保留的亮点\"],\"findings\":[{{\"severity\":\"contradiction|risk_to_verify|creative_note\",\"location\":\"场次或镜号\",\"summary\":\"问题概述\",\"evidence\":\"原文或资料证据\",\"suggestion\":\"供创作者参考的可选方向\"}}]}}"
    );
    validate_prompt_output_contract(&sys, true)?;
    Ok(sys)
}

/// 组装按需只读审读的用户载荷（仅含原委托、原资料与待审成品；绝不含作者技能或内部备注）。
pub fn build_review_payload(
    workspace_root: &Path,
    commission: &ShortFilmCommission,
    linked_brief: Option<&BriefRevisionRecord>,
    script: Option<&ShortFilmScriptRevision>,
    storyboard: Option<&ShortFilmStoryboardRevision>,
) -> String {
    let base = build_commission_payload(workspace_root, commission, linked_brief, None);
    let mut doc: Value = serde_json::from_str(&base).unwrap_or_else(|_| json!({}));
    if let Some(sb) = storyboard {
        // 仅送观众可见/可听的镜头内容，剥离 directorNote 以防止把场记说明当观众已知！
        let clean_shots: Vec<Value> = sb
            .shots
            .iter()
            .map(|s| {
                json!({
                    "shotId": s.shot_id,
                    "shotNumber": s.shot_number,
                    "sceneHeading": s.scene_heading,
                    "startSec": s.start_sec,
                    "endSec": s.end_sec,
                    "shotSize": s.shot_size,
                    "cameraMovement": s.camera_movement,
                    "visualAction": s.visual_action,
                    "dialogue": s.dialogue,
                    "ambientSfx": s.ambient_sfx,
                    "musicCue": s.music_cue,
                    "subtitleText": s.subtitle_text,
                    "transition": s.transition,
                })
            })
            .collect();
        doc["待审导演分镜"] = json!({
            "片名": sb.title,
            "总时长秒": sb.total_duration_sec,
            "镜头表": clean_shots,
        });
    } else if let Some(sc) = script {
        doc["待审短片剧本"] = json!({
            "片名": sc.title,
            "剧本正文": sc.script_text,
        });
    }
    serde_json::to_string_pretty(&doc).unwrap_or_default()
}
