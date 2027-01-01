//! 保留未选择新模式的旧版项目与接口，两次模型请求及阶段状态不变。
use super::*;
use crate::drama::ip_story_draft::PreparedIpDraft;

#[allow(clippy::too_many_arguments)]
pub(super) async fn compose(
    app: Option<&AppHandle>,
    workspace_root: &Path,
    input: &LaunchIpStoryInput,
    client: &LLMClient,
    draft: &mut PreparedIpDraft,
    lang: &str,
    pacing: &str,
    target_chars: u32,
    ip_context: &str,
) -> AppResult<(Value, String)> {
    let story_type = draft.story_type;
    let (mode_label, mode_rule) = story_type_label(story_type);
    let proj_dir = draft.proj_dir.clone();
    let skills_block = build_active_skills_prompt_block(
        workspace_root,
        &proj_dir,
        &["premise", "writing"],
        &["commercial"],
    );
    let ad = story_type == "brand_creative";
    let plan_sys = if ad {
        product::first(lang, pacing, target_chars)
    } else {
        let anchor = "本集奇观或反转的硬现实/物理铺垫逻辑（拒绝机械降神）";
        format!(
        "你是一流短篇故事策划（目标语种：{lang}；目标成片节奏：{pacing}）。请围绕常驻 IP 与本集灵感，先定出克制、可信、好读的故事骨架（创作类型：{mode_label}；要求：{mode_rule}）。\n\
严格输出单个 JSON Object：{{\"series_title\": str, \"chapter_title\": str, \"logline\": str, \"causal_anchor\": str, \"character_spark\": str, \"social_hook_quote\": str}}。\n\
- `causal_anchor`：{anchor}；\n\
- `character_spark`：主角间本集具体的一处性格摩擦、冷吐槽或默契细节（让人物真正立住）。"
        )
    };
    let plan_limit = if ad { 3600 } else { 1200 };
    let plan = match client
        .call_json(
            "fast",
            "ip_story_plan",
            &plan_sys,
            ip_context,
            Some(plan_limit),
        )
        .await
    {
        Ok(v) => {
            if !draft.completed_phases.iter().any(|p| p == "plan") {
                draft.completed_phases.push("plan".into());
            }
            let _ = write_ip_run_state(
                &proj_dir,
                &draft.original_request_id,
                &draft.attempt_request_id,
                &draft.input_hash,
                "plan_completed",
                &draft.completed_phases,
                None,
                false,
            );
            v
        }
        Err(e) => {
            let amb = e.message.contains("可能已计费")
                || e.message.contains("超时")
                || e.message.contains("流中断");
            let _ = write_ip_run_state(
                &proj_dir,
                &draft.original_request_id,
                &draft.attempt_request_id,
                &draft.input_hash,
                "failed_plan",
                &draft.completed_phases,
                Some(&e.message),
                amb,
            );
            return Err(e);
        }
    };
    let ch_title = plan
        .get("chapter_title")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("第1集")
        .trim()
        .to_string();
    let logline = plan
        .get("logline")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let causal_anchor = plan
        .get("causal_anchor")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let character_spark = plan
        .get("character_spark")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();

    emit_progress(
        app,
        &input.slug,
        "ip_story",
        &format!("正在撰写《{ch_title}》纯故事正文..."),
        60,
    );
    let (prose_sys, prose_user) = if ad {
        product::second(lang, pacing, target_chars, &skills_block, ip_context, &plan)
    } else {
        let length_note = format!("长度严格控制在 {target_chars}±20% 字/词");
        let ending = "用一件克制的小动作或有余味的对话干脆落笔";
        let prose_sys = format!(
        "你是一流短篇故事作者（目标创作语种：{lang}；目标成片时长：{pacing}，动作密度须适配该时长）。请直接输出一篇纯粹、耐读、有人味的完整短篇故事正文（{length_note}；只输出故事正文，不要 JSON，不要重复输出标题，不要任何前言或解释）。\n\
【创作类型】：{mode_label}\n【核心要求】：{mode_rule}\n\
【故事纯净度铁律】：\n\
1. **纯故事叙事，零影视/剧本词**：严禁出现任何`【第一镜】`、`【闪回】`、`【尾声】`、`【彩蛋】`小标题或时间码；正文严禁出现「镜头」「特写」「广角」「上摇」「主观视角」「画面定格」「切到」等导演术语！\n\
2. **反设定打卡 & 反商品说明书**：角色口癖与外貌仅为背景参考，**全篇最多自然出现 1 句最契合当下情境的口癖**，严禁排着队一人念一句设定台词；严禁“第一件…第二件…第三件…”报流水账；物品/周边只写它在人手里的真实用法与情绪落点，严禁背诵商品全名、印字或扣环材质参数。\n\
3. **硬因果 + 活人物**：严格落实给定的因果铺垫与人物碰撞细节，让角色鲜活互动、自然推进，拒绝赶流程和机械降神。\n\
4. **去 AI 套话与廉价结尾**：严禁堆砌套路化 AI 形容词与广播剧旁白问句收尾，{ending}；严守合规红线（无硬广极限词）。{skills_block}",
        );
        let prose_user = format!(
        "{ip_context}\n\n【本集已定骨架】：\n- 标题：{ch_title}\n- 一句话梗概：{logline}\n- 硬因果铺垫：{causal_anchor}\n- 人物碰撞火花：{character_spark}\n\n请直接开始写正文："
        );
        (prose_sys, prose_user)
    };
    let raw_story = match client
        .call_text(
            "prose",
            "ip_micro_story",
            &prose_sys,
            &prose_user,
            Some(3600),
        )
        .await
    {
        Ok(s) => {
            if !draft.completed_phases.iter().any(|p| p == "prose") {
                draft.completed_phases.push("prose".into());
            }
            s
        }
        Err(e) => {
            let amb = e.message.contains("可能已计费")
                || e.message.contains("超时")
                || e.message.contains("流中断");
            let _ = write_ip_run_state(
                &proj_dir,
                &draft.original_request_id,
                &draft.attempt_request_id,
                &draft.input_hash,
                "failed_prose",
                &draft.completed_phases,
                Some(&e.message),
                amb,
            );
            return Err(e);
        }
    };
    Ok((plan, raw_story))
}
