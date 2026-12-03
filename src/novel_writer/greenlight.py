"""
greenlight.py
写前双栖立项工作台（方案 2 · 双通道分流 + 零大纲确认断点）：
1. `diagnose_idea`: Decision 双轨风险探针（小说轨 × AI-Canvas短剧轨）+ 6 槽位取证 + Ep4-8 续航实测 + 首轮单题选择题；
2. `answer_question`: 回答 1~3 轮单题选择题，答完最后一题静默归档绿灯卡并零停顿直出正文；
3. `run_express_flow`: 主按钮·省心直出通道（支持从已诊断会话一键直出，或从一句话脑洞直接过 `IntentCompiler` → `Pilot Bible` → 正文）。
"""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any

from novel_writer.intent_compiler import compile_user_intent
from novel_writer.llm import LLMClient
from novel_writer.storage import atomic_write_json, atomic_write_text, read_json
from novel_writer.studio import compile_pilot_bible, write_pilot_chapters


def diagnose_idea(client: LLMClient, proj_dir: Path, raw_input: str) -> dict[str, Any]:
    atomic_write_text(proj_dir / "raw_input.txt", raw_input.strip() + "\n")

    dec_questions = {
        "empty_seed_prob": {
            "type": "noul",
            "instructions": "这份输入是否只是空泛的题材词/概念口号/世界观等级表，缺少可直接演出来的具体人物与第一场戏事件？（越高越缺料）",
        },
        "novel_world_tax_prob": {
            "type": "noul",
            "instructions": "【小说轨风险】若写成文字小说，这套设定是否距离日常生活太远、陌生概念/硬核机制过多，容易让读者产生阅读费劲感？（越高越费脑）",
        },
        "novel_spectacle_only_thin_plot_prob": {
            "type": "noul",
            "instructions": "【小说轨风险】这个点子是否偏重宏大猎奇场景/视觉设定，但缺乏细腻鲜活的人物关系、日常人情烟火与连续剧情抓手？",
        },
        "series_exhaustion_after_3ch_prob": {
            "type": "noul",
            "instructions": "【连载续航风险】写完开篇前3章后，这套设定是否缺乏‘能轻松不重样产出几十个新奇单元事件’的造戏机制？",
        },
        "drama_inner_monologue_heavy_prob": {
            "type": "noul",
            "instructions": "【短剧轨风险】这个故事的趣味/笑点是否较多依赖主角内心吐槽或慢节奏铺垫，直接拍短剧容易站桩对话缺动作冲击？",
        },
        "drama_asset_scatter_prob": {
            "type": "noul",
            "instructions": "【AI-Canvas画布风险】若做成90秒AI短剧，是否难以把80%戏份收敛在3~4个固定高复用主场景里？",
        },
        "drama_weak_3sec_visual_prob": {
            "type": "noul",
            "instructions": "【短剧轨风险】开篇前3秒是否缺乏一眼抓住观众眼球的新奇生物、强反差造型或生死视觉奇观？",
        },
    }
    dec_raw = client.decide("gl_dual_track_probes", raw_input, dec_questions)
    ans = dec_raw.get("answers", {})
    probes = {k: round(float((ans.get(k) or {}).get("noul", 0.5)), 3) for k in dec_questions}

    audit_sys = (
        "你是身兼【起点/番茄白金主编】与【红果/AI-Canvas短剧总制片人】的双栖立项总监。\n"
        "绝不讨好用户！请严格审查用户提交的《原始创意/设定》，并结合概率探针数据完成立项诊断 JSON：\n"
        "严格输出单个顶层 JSON Object（必须以 `{` 开头）：\n"
        "{\n"
        "  \"working_title\": str,\n"
        "  \"engine_dna\": \"SPECTACLE_THRILLER|CHARACTER_PROP_EPISODIC|MYSTERY_SUSPENSE|EMOTION_COUNTERATTACK|UNFORMED_RAW_IDEA\",\n"
        "  \"engine_dna_plain\": str,\n"
        "  \"slots\": {\n"
        "     \"protagonist_uniqueness\": {\"score\": int, \"evidence_or_gap\": str},\n"
        "     \"opening_3min_cut\": {\"score\": int, \"evidence_or_gap\": str},\n"
        "     \"hook_irony_picture\": {\"score\": int, \"evidence_or_gap\": str},\n"
        "     \"foil_and_banter\": {\"score\": int, \"evidence_or_gap\": str},\n"
        "     \"pilot_3ch_ammo\": {\"score\": int, \"evidence_or_gap\": str},\n"
        "     \"toyetic_cases\": {\"score\": int, \"evidence_or_gap\": str}\n"
        "  },\n"
        "  \"sustainability_stress_test\": {\n"
        "     \"engine_health\": str,\n"
        "     \"hypothetical_ep4_to_8\": list[str],\n"
        "     \"diagnosis\": str\n"
        "  },\n"
        "  \"dual_track_verdict\": {\n"
        "     \"novel_track\": {\"grade\": \"S|A|B|C\", \"strengths\": str, \"risks\": str},\n"
        "     \"drama_canvas_track\": {\"grade\": \"S|A|B|C\", \"strengths\": str, \"risks\": str, \"estimated_core_scenes_count\": int, \"estimated_core_cast_count\": int}\n"
        "  },\n"
        "  \"overall_readiness\": \"READY_1_CHECK\" | \"NEEDS_2_TO_3_CHOICES\",\n"
        "  \"editor_honest_summary\": str,\n"
        "  \"missing_gaps_ordered\": list[str]\n"
        "}"
    )
    audit_user = (
        f"【用户提交的原始创意/设定文本】：\n{raw_input}\n\n"
        f"【Decision 模型双轨风险探针实测值（0~1，越高风险越大）】：\n{json.dumps(probes, ensure_ascii=False, indent=2)}"
    )
    audit = client.call_json("reasoning", "gl_structural_audit", audit_sys, audit_user)
    slots = (audit.get("slots") or {}) if isinstance(audit, dict) else {}
    slot_score = sum(
        int((slots.get(k) or {}).get("score", 0))
        for k in (
            "protagonist_uniqueness",
            "opening_3min_cut",
            "hook_irony_picture",
            "foil_and_banter",
            "pilot_3ch_ammo",
            "toyetic_cases",
        )
    )
    max_rounds = (
        1
        if (slot_score >= 10 and probes["empty_seed_prob"] < 0.25)
        else min(3, max(2, len((audit.get("missing_gaps_ordered") if isinstance(audit, dict) else None) or [1, 2])))
    )

    session: dict[str, Any] = {
        "raw_input": raw_input,
        "probes": probes,
        "slot_score_12": slot_score,
        "audit": audit,
        "max_rounds": max_rounds,
        "current_round": 0,
        "qa_history": [],
        "pending_question": None,
        "status": "IN_CONSULTATION",
        "greenlight_card": None,
    }
    session["pending_question"] = _generate_next_question(client, session)
    session["current_round"] = 1
    atomic_write_json(proj_dir / "greenlight_session.json", session)
    return session


def _generate_next_question(client: LLMClient, session: dict[str, Any]) -> dict[str, Any]:
    next_r = int(session["current_round"]) + 1
    max_r = int(session["max_rounds"])
    audit = session["audit"]
    gaps = audit.get("missing_gaps_ordered") or []
    target_gap = gaps[min(next_r - 1, len(gaps) - 1)] if gaps else "双栖改编细节与前三章切分边界确认"

    q_sys = (
        "你是正在跟创作者一对一聊开书/开剧的金牌总编兼制片人。\n"
        "1. 一次只问 1 个最关键的问题；\n"
        "2. 提供 3 个极其具体、有画面感的落地方案（A / B / C），第一项为推荐项；\n"
        "3. 每个选项写明对 📖小说可读性 和 🎬AI短剧画布落地性 的利弊（`tradeoff_note`）。\n"
        "严格输出 JSON Object：\n"
        "{\n"
        "  \"round\": int,\n"
        "  \"total_planned_rounds\": int,\n"
        "  \"focus_gap\": str,\n"
        "  \"question_to_user\": str,\n"
        "  \"options\": [\n"
        "     {\"key\": \"A\", \"recommended\": true, \"title\": str, \"concrete_detail\": str, \"tradeoff_note\": str},\n"
        "     {\"key\": \"B\", \"recommended\": false, \"title\": str, \"concrete_detail\": str, \"tradeoff_note\": str},\n"
        "     {\"key\": \"C\", \"recommended\": false, \"title\": str, \"concrete_detail\": str, \"tradeoff_note\": str}\n"
        "  ]\n"
        "}"
    )
    q_user = (
        f"【原始创意】：\n{session['raw_input'][:2500]}\n\n"
        f"【立项诊断摘要】：\n{json.dumps({'slot_score_12': session['slot_score_12'], 'engine_dna': audit.get('engine_dna'), 'dual_track': audit.get('dual_track_verdict')}, ensure_ascii=False, indent=2)}\n\n"
        f"【前序拍板记录】：\n{json.dumps(session['qa_history'], ensure_ascii=False, indent=2)}\n\n"
        f"请生成第 {next_r}/{max_r} 轮单题选择题，聚焦解决缺口：「{target_gap}」。"
    )
    q_obj = client.call_json("fast", f"gl_gen_q_r{next_r}", q_sys, q_user)
    q_obj["round"] = next_r
    q_obj["total_planned_rounds"] = max_r
    return q_obj


def _compile_greenlight_card(client: LLMClient, proj_dir: Path, session: dict[str, Any]) -> dict[str, Any]:
    sys_prompt = (
        "你是双栖总制片人兼总编辑。请将【原始设定】与【拍板决策记录】融合编译成一份《立项绿灯签字卡》JSON Object：\n"
        "{\n"
        "  \"final_title\": str,\n"
        "  \"logline_irony\": str,\n"
        "  \"upgraded_grades\": {\"novel_grade\": \"S|A\", \"drama_canvas_grade\": \"S|A\"},\n"
        "  \"core_cast_locked\": [{\"name\": str, \"role\": str, \"plight_and_quirk\": str, \"visual_anchor\": str}],\n"
        "  \"reusable_canvas_scenes\": [{\"name\": str, \"visual_anchor\": str, \"reuse_frequency\": str}],\n"
        "  \"signature_props\": [{\"name\": str, \"visual_and_rule\": str}],\n"
        "  \"golden_3_chapters_plan\": [{\"chapter\": int, \"title\": str, \"opening_cut\": str, \"core_scene_and_payoff\": str, \"end_hook\": str}],\n"
        "  \"ep4_to_8_sustainability_ammo\": list[str],\n"
        "  \"novel_guardrails\": {\"ch1_first500_ban\": list[str], \"late_spoiler_ban\": list[str], \"show_dont_tell_rules\": list[str]},\n"
        "  \"drama_adaptation_notes\": str,\n"
        "  \"enriched_synopsis_for_writer\": str\n"
        "}"
    )
    user_p = (
        f"【原始输入】：\n{session['raw_input']}\n\n"
        f"【初始诊断】：\n{json.dumps(session['audit'], ensure_ascii=False, indent=2)}\n\n"
        f"【创作者拍板记录】：\n{json.dumps(session['qa_history'], ensure_ascii=False, indent=2)}"
    )
    card = client.call_json("reasoning", "gl_compile_greenlight_card", sys_prompt, user_p)
    atomic_write_json(proj_dir / "greenlight_card.json", card)

    md_lines = [
        f"# 🟢 立项绿灯签字卡：《{card.get('final_title')}》",
        "",
        f"> **一句话反差卖点**：{card.get('logline_irony')}",
        f"> **双轨评级**：📖 小说轨 **{card.get('upgraded_grades', {}).get('novel_grade')}** ｜ 🎬 AI-Canvas 短剧轨 **{card.get('upgraded_grades', {}).get('drama_canvas_grade')}**",
        "",
        "## 一、核心角色资产",
    ]
    for c in card.get("core_cast_locked") or []:
        md_lines.append(f"- **{c.get('name')}**（{c.get('role')}）：{c.get('plight_and_quirk')}｜*视觉锚点：{c.get('visual_anchor')}*")
    md_lines.extend(["", "## 二、黄金前三章作战图"])
    for ch in card.get("golden_3_chapters_plan") or []:
        md_lines.append(f"- **第 {ch.get('chapter')} 章《{ch.get('title')}》**：{ch.get('opening_cut')} → {ch.get('core_scene_and_payoff')} → 钩子：{ch.get('end_hook')}")
    atomic_write_text(proj_dir / "greenlight_card.md", "\n".join(md_lines) + "\n")
    return card


def answer_question(
    client: LLMClient,
    proj_dir: Path,
    choice_or_text: str,
    auto_write_chapters: int = 1,
) -> dict[str, Any]:
    session_path = proj_dir / "greenlight_session.json"
    session = read_json(session_path)
    cur_q = session.get("pending_question") or {}
    ans_clean = choice_or_text.strip()

    picked_opt = None
    for opt in cur_q.get("options") or []:
        if ans_clean.upper() == str(opt.get("key", "")).upper():
            picked_opt = opt
            break

    session["qa_history"].append(
        {
            "round": cur_q.get("round"),
            "question": cur_q.get("question_to_user"),
            "user_input": ans_clean,
            "resolved_detail": (
                f"[{picked_opt['key']}] {picked_opt['title']}：{picked_opt['concrete_detail']}"
                if picked_opt
                else f"[用户自定义拍板] {ans_clean}"
            ),
        }
    )

    if int(session["current_round"]) < int(session["max_rounds"]):
        session["pending_question"] = _generate_next_question(client, session)
        session["current_round"] = int(session["current_round"]) + 1
        atomic_write_json(session_path, session)
        return {"status": "IN_CONSULTATION", "session": session}

    session["pending_question"] = None
    session["status"] = "GREENLIT"
    card = _compile_greenlight_card(client, proj_dir, session)
    session["greenlight_card"] = card
    atomic_write_json(session_path, session)

    result: dict[str, Any] = {"status": "GREENLIT", "session": session, "greenlight_card": card}
    if auto_write_chapters > 0:
        combined = f"{session['raw_input']}\n\n---\n\n{(proj_dir / 'greenlight_card.md').read_text(encoding='utf-8')}".strip()
        atomic_write_text(proj_dir / "combined_brief.md", combined)
        bible = compile_pilot_bible(client, proj_dir, combined, num_chapters=auto_write_chapters)
        result["novel"] = write_pilot_chapters(client, proj_dir, bible, num_chapters=auto_write_chapters)
    return result


def run_express_flow(
    client: LLMClient,
    proj_dir: Path,
    raw_idea: str | None = None,
    num_chapters: int = 3,
    skip_diagnosis: bool = True,
) -> dict[str, Any]:
    """
    方案2【主按钮·省心直出通道】：
    - 若已有 `greenlight_session.json` 且未指定 `skip_diagnosis`，自动沿推荐选项零停顿归档底单并直出正文；
    - 否则（直接丢一句话脑洞或长梗概），走 `IntentCompiler`（Decision前置保原稿 + 0+5步双模编译 + Decision门控）→ `Pilot Bible` → 正文！
    """
    session_path = proj_dir / "greenlight_session.json"
    if not raw_idea and session_path.exists() and not skip_diagnosis:
        session = read_json(session_path)
        while session.get("status") != "GREENLIT":
            cur_q = session.get("pending_question") or {}
            rec_key = "A"
            for opt in cur_q.get("options") or []:
                if opt.get("recommended"):
                    rec_key = str(opt.get("key", "A"))
                    break
            res = answer_question(client, proj_dir, rec_key, auto_write_chapters=0)
            session = res["session"]
        combined = f"{session['raw_input']}\n\n---\n\n{(proj_dir / 'greenlight_card.md').read_text(encoding='utf-8')}".strip()
        bible = compile_pilot_bible(client, proj_dir, combined, num_chapters=num_chapters)
        novel = write_pilot_chapters(client, proj_dir, bible, num_chapters=num_chapters)
        return {"mode": "express_from_session", "novel": novel}

    if not raw_idea:
        raw_p = proj_dir / "raw_input.txt"
        if raw_p.exists():
            raw_idea = raw_p.read_text(encoding="utf-8").strip()
        else:
            raise ValueError("express 模式未找到 raw_input.txt，请通过 --idea 或 --idea-file 提供创意。")

    atomic_write_text(proj_dir / "raw_input.txt", raw_idea.strip() + "\n")
    ic_res = compile_user_intent(client, proj_dir, raw_idea, prior_context="", num_chapters=num_chapters, tag="pilot")
    bible = compile_pilot_bible(client, proj_dir, ic_res["final_execution_text"], num_chapters=num_chapters)
    novel = write_pilot_chapters(client, proj_dir, bible, num_chapters=num_chapters)
    return {"mode": "express_intent_compiled", "intent_compile": ic_res, "novel": novel}
