"""
intent_compiler.py
生产级「总编剧意图转译中枢（Showrunner Intent Compiler）」：
打通【开书一句话脑洞】、【常规续写随口交代】、【中途大改向混搭】三大入口。
"""

from __future__ import annotations

import json
import re
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from typing import Any

from novel_writer.llm import LLMClient
from novel_writer.storage import atomic_write_json, atomic_write_text

COMPILER_SYSTEM_PROMPT = (
    "你是顶级商业连载小说与剧集总编剧（Showrunner Intent Compiler）。\n"
    "普通作者或用户给你的往往是几十个字的大白话灵感、随口微调或跨界混搭短句。你的职责绝不是做‘华丽辞藻扩写’，"
    "而是用极其扎实的市井烟火气与戏剧工程学，把用户的口语想法编译成下游写手拿来就能直接演的《总编剧戏剧执行单》（700~1100字）！\n\n"
    "【绝对红线】：\n"
    "- 全程使用地道纯净的简体中文，严禁夹杂英文单词！\n"
    "- 严禁堆砌‘宿命对决、暗流涌动、风云变幻、神秘莫测、惊心动魄’等空洞网文套话！\n"
    "- 严禁发明拗口生造境界名词或写世界观设定百科说明书！\n"
    "- 严禁写镜头调度词（如‘镜头拉远、特写、切画面’）！\n\n"
    "【必须严格执行的 0+5 步咬合推演法】：\n"
    "0. **口语切口与真实意图消歧（Intent & Slang Grounding）**：\n"
    "   - 先精准吃透用户口语里的行业切口、民间俗语与多义词（如红白民俗语境下‘主家’指花钱请班子的雇主东家而非顶头上司），确保 100% 忠于用户真实想看的故事模式，绝不曲解跑偏！\n"
    "1. **开局窘境锚定 / 前文战力与账本圆融**：\n"
    "   - 若为新书开荒：给主角锚定一个一秒共情的穷困/惜命现实窘境、随身保命土装备与前3秒极具反差喜感的进场画面；\n"
    "   - 若有前文账本：精准对齐前文人物、负债/寿命数字与结尾悬念；若反派升级，必须补齐‘强敌此刻为何不直接秒杀主角’的硬逻辑锁。\n"
    "2. **核心怪本事 × 具体场景日常物件的化学反应**：\n"
    "   - 推演当主角的特殊能力放进具体场景里，周围哪些接地气的日常物件会变成他的‘毒舌情报源’或‘倒霉闯祸源’，设计 2~3 个让人笑出声的具体错位细节。\n"
    "3. **新搭档/对头道具 × 主角能力硬规则的【相克笑点 + 土法兼容 + 相生爽点】**：\n"
    "   - 设计性格鲜明、自带市井生计目的的常驻搭档或功能性配角：第一面怎么因为道具/习惯误伤主角闹出大乌龙？用什么接地气的生活用品做土法物理改造来兼容？高潮时怎么把怪本事拼成一套不重复老招式的破局绝活？\n"
    "4. **抽象标签 → 具象器物、方言腔调与三环反转场面**：\n"
    "   - 把抽象概念全部落地为具体器物细节、不同角色/物件的特色方言口吻、以及给本批章节铺好节奏的三场递进式反转。\n"
    "5. **能力硬边界（防后续吃书） + 单元连载发动机钩子**：\n"
    "   - 守死前文配角限制或给金手指戴上清晰物理边界，并在末尾自然抛出下一单更离谱的新委托钩子。\n\n"
    "请直接输出结构清晰、烟火气拉满的《总编剧戏剧执行单》纯中文文本。"
)


def decision_pre_route(client: LLMClient, tag: str, raw_input: str, has_prior_ledger: bool) -> dict[str, Any]:
    t0 = time.time()
    mode_hint = "连载续写/中途改向指令" if has_prior_ledger else "新书开篇立项输入"
    questions = {
        "input_concreteness": {
            "type": "score",
            "instructions": f"评估这份【{mode_hint}】的具象完整度：是否已包含可直接写成多章小说的具体道具、配角互动、规则乌龙实例与分场冲突？",
            "criteria": [
                "简短口语灵感或抽象方向词，缺乏具体物件与分场细节",
                "有初步人设或单点金手指，但缺少具体搭档、事件递进与规则边界",
                "已有较清楚的人物与事件脉络，仅局部细节需补齐",
                "已是细节极其丰满、自带多个鲜活名场面与完整人物关系的成熟长梗概",
            ],
        },
        "over_tamper_risk": {
            "type": "noul",
            "instructions": "如果对这份输入做大幅戏剧扩充，是否有‘破坏作者原本已经写得很完整的精彩细节与独特味道’的风险？",
        },
        "route": {
            "type": "choice",
            "instructions": "作为总编剧调度中枢，应采取哪种处理路由？",
            "criteria": {
                "full_compile": "属于简短口语脑洞或混搭想法，必须启动【0+5步戏剧咬合编译】扩充为完整执行单",
                "light_align": "已有一定场面，做轻量防吃书对齐与细节补强即可",
                "preserve_original": "已是高质量完整长梗概，原味保留核心桥段不乱改",
            },
        },
    }
    try:
        res = client.decide(f"ic_preroute_{tag}", raw_input, questions)
        ans = res.get("answers", {})
        conc = round(float((ans.get("input_concreteness") or {}).get("score", 0)), 3)
        tamper = round(float((ans.get("over_tamper_risk") or {}).get("noul", 0.5)), 3)
        route = str((ans.get("route") or {}).get("choice", "full_compile"))
    except Exception:
        n_chars = len(raw_input.strip())
        conc = 2.5 if n_chars > 700 else 1.2
        tamper = 0.6 if n_chars > 700 else 0.2
        route = "preserve_original" if n_chars > 700 else "full_compile"
    if conc >= 2.4 and tamper >= 0.55:
        route = "preserve_original"
    return {
        "elapsed_sec": round(time.time() - t0, 3),
        "input_concreteness": conc,
        "over_tamper_risk": tamper,
        "route": route,
    }


def _clean_stray_english_and_cam(text: str) -> str:
    replacements = {
        "bare hand": "光着手",
        "bare ": "光着",
        "slapstick": "肢体喜剧",
        "crying": "掉眼泪",
        "underwater": "水底闷响",
        "镜头拉远，": "",
        "镜头拉远": "",
        "镜头切到": "",
    }
    out = text
    for k, v in replacements.items():
        out = re.sub(re.escape(k), v, out, flags=re.IGNORECASE)
    return out.strip()


def _generate_candidate(
    base_client: LLMClient,
    slot_name: str,
    tag: str,
    raw_input: str,
    prior_context: str,
    num_chapters: int,
    temp: float,
) -> str:
    scope_note = (
        f"本次目标是为【新书开篇黄金前 {num_chapters} 章】打造扎实、好笑、节奏松弛不赶趟的执行单（合起来讲透第一个完整单元即可，严禁塞太多支线变成流水账）。"
        if not prior_context
        else f"本次目标是在严格承接前文硬账本、绝不重复已用包袱的前提下，规划接下来 {num_chapters} 章的连载执行单。"
    )
    user_p = (
        f"【任务范围】：{scope_note}\n\n"
        f"【前文故事总纲与承接账本（新书则为空）】：\n{prior_context or '（无前文，此为新书开篇立项）'}\n\n"
        f"【用户原话输入】：\n{raw_input}\n\n"
        "请按 0+5 步咬合推演法直接输出纯中文《总编剧戏剧执行单》："
    )
    return _clean_stray_english_and_cam(base_client.call_text(slot_name, tag, COMPILER_SYSTEM_PROMPT, user_p, temperature=temp))


def _score_candidate(
    client: LLMClient,
    tag: str,
    raw_input: str,
    prior_context: str,
    candidate_text: str,
) -> dict[str, Any]:
    ctx = (
        f"【用户原话】：\n{raw_input}\n\n"
        f"【前文硬约束】：\n{prior_context[:1500] if prior_context else '新书无前文'}\n\n"
        f"================\n"
        f"【待审校执行单】：\n{candidate_text}"
    )
    questions = {
        "rule_chemistry": {
            "type": "score",
            "instructions": "【设定咬合与反差喜剧化学反应】怪本事、人物弱点、搭档道具之间是否形成了精妙好笑的相克乌龙与相生破局闭环？",
            "criteria": [
                "生硬拼贴，缺乏化学反应",
                "中规中矩，套路化顺承",
                "有具体好玩的道具碰撞与反差包袱",
                "大师级咬合！人设窘境、怪本事边界与市井道具擦出极强喜剧火花",
            ],
        },
        "concrete_props": {
            "type": "score",
            "instructions": "【具象器物与烟火气细节密度】是否落到了下游写手一秒能写活的具体生活物品、角色特色口吻与清晰递进场面？",
            "criteria": [
                "空泛口号与抽象概括",
                "仅有粗略大纲方向",
                "有鲜活物件、口吻与具体冲突",
                "烟火气拉满，物件细节、方言吐槽与反转节拍跃然纸上",
            ],
        },
        "intent_misread_risk": {
            "type": "noul",
            "instructions": "这份执行单是否曲解了用户原话里的核心概念、行业切口或想看的喜剧基调？（越低越好！）",
        },
        "hollow_slop_risk": {
            "type": "noul",
            "instructions": "这份执行单是否堆砌了空洞宏大网文套话或枯燥设定说明书？（越低越好！）",
        },
        "continuity_hole_risk": {
            "type": "noul",
            "instructions": "这份执行单是否存在严重逻辑硬伤、吃书或塞得过满导致流水账的风险？（越低越好！）",
        },
    }
    res = client.decide(f"ic_score_{tag}", ctx, questions)
    ans = res.get("answers", {})
    chem = round(float((ans.get("rule_chemistry") or {}).get("score", 0)), 3)
    conc = round(float((ans.get("concrete_props") or {}).get("score", 0)), 3)
    misread = round(float((ans.get("intent_misread_risk") or {}).get("noul", 0.5)), 3)
    slop = round(float((ans.get("hollow_slop_risk") or {}).get("noul", 0.5)), 3)
    hole = round(float((ans.get("continuity_hole_risk") or {}).get("noul", 0.5)), 3)
    composite = round(chem * 1.5 + conc * 1.5 - misread * 3.5 - slop * 3.0 - hole * 2.5, 3)
    return {
        "rule_chemistry": chem,
        "concrete_props": conc,
        "intent_misread_risk": misread,
        "hollow_slop_risk": slop,
        "continuity_hole_risk": hole,
        "composite": composite,
    }


def _pairwise_pick(
    client: LLMClient,
    tag: str,
    raw_input: str,
    prior_context: str,
    cand_a: str,
    cand_b: str,
) -> float:
    q = {
        "winner": {
            "type": "choice",
            "instructions": (
                "站在顶尖商业轻喜剧网文主编角度：在100%忠于【用户原话本意】的前提下，"
                "哪一份《戏剧执行单》人设更讨喜、日常道具反差更好笑、事件节奏更聚焦不杂乱，能让写手写出零负担爆款正文？"
            ),
            "criteria": {
                "X": "方案 X 明显更鲜活、咬合更妙、节奏更稳",
                "Y": "方案 Y 明显更鲜活、咬合更妙、节奏更稳",
            },
        }
    }
    hdr = f"【用户原话】：{raw_input}\n【前文约束】：{prior_context[:1000] if prior_context else '新书无前文'}\n\n"
    r1 = client.decide(f"ic_pw_{tag}_1", f"{hdr}【方案 X】\n{cand_a}\n\n====\n\n【方案 Y】\n{cand_b}", q)
    r2 = client.decide(f"ic_pw_{tag}_2", f"{hdr}【方案 X】\n{cand_b}\n\n====\n\n【方案 Y】\n{cand_a}", q)
    w1 = r1.get("answers", {}).get("winner") or {}
    w2 = r2.get("answers", {}).get("winner") or {}
    p1 = w1.get("probabilities") or w1.get("distribution") or {}
    p2 = w2.get("probabilities") or w2.get("distribution") or {}
    return round((float(p1.get("X", 0.5)) + float(p2.get("Y", 0.5))) / 2.0, 3)


def compile_user_intent(
    client: LLMClient,
    proj_dir: Path,
    raw_input: str,
    prior_context: str = "",
    num_chapters: int = 3,
    tag: str = "pilot",
    force: bool = False,
) -> dict[str, Any]:
    report_path = proj_dir / f"intent_compile_{tag}.json"
    sheet_path = proj_dir / f"compiled_execution_sheet_{tag}.md"
    if not force and report_path.exists() and sheet_path.exists():
        return json.loads(report_path.read_text(encoding="utf-8"))

    pre = decision_pre_route(client, tag, raw_input, bool(prior_context.strip()))
    if pre["route"] == "preserve_original":
        out = {
            "raw_input": raw_input,
            "pre_route": pre,
            "mode_used": "preserve_original",
            "compiled_sheet": raw_input,
            "final_execution_text": raw_input,
        }
        atomic_write_text(sheet_path, raw_input)
        atomic_write_json(report_path, out)
        return out

    with ThreadPoolExecutor(max_workers=2) as pool:
        f_primary = pool.submit(
            _generate_candidate, client, "reasoning", f"ic_reasoning_{tag}", raw_input, prior_context, num_chapters, 0.75
        )
        f_alt = pool.submit(
            _generate_candidate, client, "fast", f"ic_fast_{tag}", raw_input, prior_context, num_chapters, 0.85
        )
        cand_max = f_primary.result()
        try:
            cand_flash = f_alt.result()
        except Exception:
            cand_flash = cand_max

    try:
        s_max = _score_candidate(client, f"max_{tag}", raw_input, prior_context, cand_max)
        s_flash = _score_candidate(client, f"flash_{tag}", raw_input, prior_context, cand_flash)
        win_prob_max = _pairwise_pick(client, tag, raw_input, prior_context, cand_max, cand_flash)
    except Exception:
        s_max = {"intent_misread_risk": 0.0, "hollow_slop_risk": 0.0, "continuity_hole_risk": 0.0, "composite": 0.0, "degraded": True}
        s_flash = dict(s_max)
        win_prob_max = 1.0

    if win_prob_max >= 0.5:
        winner_name, winner_text, winner_score = "slot:reasoning", cand_max, s_max
    else:
        winner_name, winner_text, winner_score = "slot:fast", cand_flash, s_flash

    if (
        winner_score["intent_misread_risk"] > 0.18
        or winner_score["hollow_slop_risk"] > 0.18
        or winner_score["continuity_hole_risk"] > 0.20
    ):
        fix_sys = (
            "你是总编剧审校官。请在不丢失鲜活道具与喜剧包袱的前提下，精修这份《戏剧执行单》：\n"
            "1. 确保100%忠于用户原话本意，消除任何概念偏离；\n"
            "2. 砍掉多余杂乱支线，确保本批章节聚焦讲透核心单元；\n"
            "3. 彻底清零任何空洞套话、英文词或镜头词。"
        )
        repaired = _clean_stray_english_and_cam(
            client.call_text(
                "prose",
                f"ic_repair_{tag}",
                fix_sys,
                f"【用户原话】：{raw_input}\n\n【待精修执行单】：\n{winner_text}",
                temperature=0.6,
            )
        )
        rep_score = _score_candidate(client, f"repaired_{tag}", raw_input, prior_context, repaired)
        if rep_score["composite"] >= winner_score["composite"]:
            winner_text, winner_score = repaired, rep_score
            winner_name += "+repaired"

    combined_for_downstream = (
        f"【作者原始核心输入（最高优先级本意）】：\n{raw_input}\n\n"
        f"========================================\n"
        f"【总编剧 0+5 步具象咬合执行单（供规划接下来的 {num_chapters} 章具体人物、道具与现场笑点使用）】：\n"
        f"{winner_text}"
    )
    out = {
        "raw_input": raw_input,
        "pre_route": pre,
        "mode_used": pre["route"],
        "cand_max_score": s_max,
        "cand_flash_score": s_flash,
        "pairwise_win_prob_max": win_prob_max,
        "selected_winner": winner_name,
        "selected_score": winner_score,
        "compiled_sheet": winner_text,
        "final_execution_text": combined_for_downstream,
    }
    atomic_write_text(sheet_path, winner_text)
    atomic_write_json(report_path, out)
    return out
