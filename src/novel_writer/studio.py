"""
studio.py
v3.2 双维分流写书引擎（叙事引擎 × 开篇成长曲线 + 规则硬断言 + 蓝图物理审计与修后复审 + 精简主笔 + Flash 穿帮审计 + Decision 盲读门控）。
"""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any

from novel_writer.auditor import (
    audit_continuity_flash,
    evaluate_chapter_v31,
    normalize_cn_quotes,
    readability_error_weight,
    scan_readability,
    strip_chapter_heading,
    summarize_scan_for_eval,
    surgical_polish_and_recheck_v31,
)
from novel_writer.llm import LLMClient
from novel_writer.storage import atomic_write_json, atomic_write_text, clean_chapter_title, read_json, rebuild_manuscripts
from novel_writer.writing_rules import (
    build_tone_and_payoff_contract,
    get_engine_playbook,
    get_opening_curve,
    infer_engine_dna,
    infer_opening_curve,
    sanitize_bible_spoilers,
)

REQUIRED_CH_KEYS = {
    "chapter_num",
    "title",
    "scene_locations",
    "opening_300_hook",
    "obvious_cliche_blacklisted",
    "chekhov_setups",
    "scene_1_setup",
    "unexpected_complication",
    "asymmetric_payoff_and_cost",
    "information_withheld",
    "chapter_end_strong_hook",
}


def resolve_target_chapter_words(proj_dir: Path, default: int = 2800) -> int:
    proj_meta = proj_dir / "project.json"
    if proj_meta.is_file():
        try:
            data = read_json(proj_meta)
            cp_meta = data.get("creation_profile") if isinstance(data.get("creation_profile"), dict) else {}
            val = (
                data.get("targetChapterWords")
                or data.get("target_chapter_words")
                or cp_meta.get("targetChapterWords")
                or cp_meta.get("target_chapter_words")
            )
            if isinstance(val, (int, float)) and 1500 <= int(val) <= 6000:
                return int(val)
        except Exception:
            pass
    return default


def build_lean_prose_sys(
    bible: dict[str, Any],
    playbook: dict[str, str],
    curve: dict[str, str],
    target_words: int = 2800,
    extra_blacklist: str = "",
) -> str:
    """精简版 v3.2 主笔系统提示：创作做减法（仅保留 1 套声线 + 1 条曲线提示 + 简短规则硬断言 + 4 条底线）。"""
    assertions = [str(a).strip() for a in (bible.get("rule_assertions") or []) if str(a).strip()]
    assert_block = f"规则硬断言（严禁违背）：{'；'.join(assertions[:5])}\n" if assertions else ""
    extra_line = f"已用包袱严禁炒冷饭：{extra_blacklist}\n" if extra_blacklist else ""
    lo, hi = int(target_words * 0.9), int(target_words * 1.2)
    return (
        f"你是起点/番茄顶流白金大神，极度擅长【{bible.get('genre_and_tone')}】。\n"
        f"叙事声线：{bible.get('narrative_voice_guide')}\n\n"
        f"{playbook['anti_formula_rules']}\n"
        f"节奏呼吸：{playbook['prose_rhythm_rules']}\n"
        f"{curve.get('ch_focus_hint', '')}\n"
        f"{assert_block}{extra_line}\n"
        "【四条底线】：\n"
        f"1. 篇幅 **{lo} ~ {hi} 字**（忌注水超长）；严守本章 `scene_locations`（≤2 地点，主戏占 ≥65%）；\n"
        "2. 严守物理空间、合同算术与前文硬事实卡，新人物自然引入姓名，严禁跨章复读核心台词/笑料或配角口癖；\n"
        "3. 只演不讲：规则与情绪全靠具体动作与群像反应演出来，绝不写说明书或遗书倒设定，严守 `information_withheld`；\n"
        f"4. 禁 AI 八股套话、禁镜头词与散落英文、禁剧透词 `{bible.get('forbidden_premature_spoilers')}`、首章前500字禁抛 `{bible.get('ch1_opening_forbidden_terms')}`，使用中文弯引号“”，只输出纯正文不加标题。"
    )


def bible_schema_valid_v31(bible: Any, num_chapters: int) -> bool:
    if not isinstance(bible, dict):
        return False
    plans = bible.get("chapters_plan")
    if not isinstance(plans, list) or len(plans) < num_chapters:
        return False
    for cp in plans[:num_chapters]:
        if not isinstance(cp, dict) or not REQUIRED_CH_KEYS.issubset(cp.keys()):
            return False
    return True


def backfill_legacy_bible_slots(
    bible: dict[str, Any],
    engine_dna: str,
    num_chapters: int,
    opening_curve: str = "",
) -> dict[str, Any]:
    """为旧项目或离线 Mock 测试平滑补齐 v3.2 故事圣经字段，同时清洗防剧透词表。"""
    bible["engine_dna"] = bible.get("engine_dna") if bible.get("engine_dna") in (
        "COMEDY_MISUNDERSTANDING_GROWTH", "SLICE_COMEDY_RULE", "SPECTACLE_ACTION", "MYSTERY_RULE_HORROR", "EMOTION_COUNTERATTACK"
    ) else engine_dna
    curve_id = opening_curve or infer_opening_curve(bible, engine_dna=bible["engine_dna"])
    if bible.get("opening_curve") not in ("NOVICE_AWAKENING_GROWTH", "SLICE_COMEDY_DISCOVERY", "SLICE_MANAGEMENT", "VETERAN_DIRECT_ACTION"):
        bible["opening_curve"] = curve_id
    bible.setdefault("core_ability_and_upgrade_anchor", str(bible.get("logline") or ""))
    if not isinstance(bible.get("rule_assertions"), list):
        bible["rule_assertions"] = []
    bible.setdefault("open_loops_plan", [])
    for idx, ch in enumerate(bible.get("characters") or []):
        if isinstance(ch, dict):
            ch.setdefault("first_appear_ch", 1 if idx < 2 else min(num_chapters, idx))
            ch.setdefault("name_introduced_how", "通过现场对话称呼或工牌/契据自然引入姓名")
    for idx, cp in enumerate(bible.get("chapters_plan") or []):
        if not isinstance(cp, dict):
            continue
        cp.setdefault("chapter_num", idx + 1)
        cp.setdefault("title", f"第{idx + 1}章")
        cp.setdefault("scene_locations", ["主冲突现场"])
        s1 = str(cp.get("scene_1_detail") or cp.get("scene_1_setup") or "")
        s2 = str(cp.get("scene_2_detail") or "")
        payoff = str(cp.get("comedy_and_payoff_highlight") or "")
        end_hk = str(cp.get("chapter_end_hook") or cp.get("chapter_end_strong_hook") or "")
        cp.setdefault("opening_300_hook", s1 or "开场以主角日常窘境碰撞首个反常细节")
        cp.setdefault("obvious_cliche_blacklisted", "禁止回合制站桩解说与无脑反派嘲讽")
        cp.setdefault("chekhov_setups", [s1] if s1 else ["提前在日常动作中自然展示关键物件与规则边界"])
        cp.setdefault("scene_1_setup", s1)
        cp.setdefault("unexpected_complication", s2 or "第一反应常规应对失灵并引发新危机")
        cp.setdefault("asymmetric_payoff_and_cost", payoff or "靠主角职业经验错位破局并付出真实代价")
        cp.setdefault("information_withheld", "严禁通过遗书或长对白一次性倒完世界观底牌")
        cp.setdefault("chapter_end_strong_hook", end_hk or "章末落下一处具象物件异常强钩")
    return sanitize_bible_spoilers(bible, num_chapters)


def audit_and_repair_bible_blueprint(
    client: LLMClient,
    proj_dir: Path,
    bible: dict[str, Any],
    brief_text: str,
    tone_contract: str,
    dna: str,
    num_chapters: int,
    opening_curve: str = "",
) -> dict[str, Any]:
    """动笔前用 `fast` 槽体检蓝图物理因果/开篇曲线/跨章撞梗/钩子过载，修后强制复审并写入最新 `blueprint_audit.json`。"""
    curve_id = opening_curve or infer_opening_curve(bible, engine_dna=dna)
    curve = get_opening_curve(curve_id)
    sys_p = (
        "你是顶级连载总编兼「大纲逻辑审计员」。请快速核查这份故事圣经，挑出真正会导致穿帮、速通平淡或劝退读者的**高危蓝图缺陷**：\n"
        "1. 物理/空间因果悖论与觉醒倒置（如提前在未知座位划框套住未来落点、门内够门外锁、获得能力前先触发副作用、违约未验收却把整笔钱算作已到账）；\n"
        "2. 任意章安排 ≥ 3 个零散地点，或硬焊违和职业/无关题材器物，或非系统文硬塞伪系统面板；\n"
        "3. 跨章重复同一句核心台词/笑话/反杀模板/配角口癖，或人物背景/岗位名词前后打架；\n"
        "4. 违背本题材开篇曲线（如要求初阶1级笨拙觉醒却在第1章一节课速通掌握并熟练反杀、或写丢了有趣升级办法、或第3章全靠异能代劳而无主角自身抉择）；\n"
        "5. 规则演示过多像教程，或章末一口气堆砌 ≥ 3 个互不相关的新悬念，或遗书倒底牌。\n\n"
        '严格输出单个 JSON Object：{"has_high_issues": bool, "issues": [{"severity": "high"|"low", "chapter_nums": [int], "category": str, "detail": str, "fix_direction": str}]}'
    )
    user_p = (
        f"【计划章数】：前 {num_chapters} 章\n【开篇曲线要求】：\n{curve['bible_pacing_rule']}\n\n"
        f"{tone_contract}\n\n"
        f"【用户设定与选卡要点】：\n{brief_text[:2400]}\n\n"
        f"【待体检故事圣经】：\n{json.dumps(bible, ensure_ascii=False, indent=2)}"
    )
    audit: dict[str, Any] = {"has_high_issues": False, "high_issues": [], "all_issues": []}
    try:
        res = client.call_json("fast", "v31_blueprint_audit", sys_p, user_p, max_tokens=1800)
        if isinstance(res, dict) and isinstance(res.get("issues"), list):
            highs = [x for x in res["issues"] if isinstance(x, dict) and x.get("severity") == "high"]
            audit = {"has_high_issues": bool(highs), "high_issues": highs, "all_issues": res["issues"]}
    except Exception:
        pass
    if not audit["has_high_issues"]:
        atomic_write_json(proj_dir / "blueprint_audit.json", audit)
        return bible

    rep_sys = (
        f"你是顶级连载总编（蓝图自愈专家）。请针对下列高危缺陷对故事圣经做精准局部修复："
        f"必须完整保留全部 {num_chapters} 章 `chapters_plan`（绝不可截断少章！）、补全 3~5 条简短 `rule_assertions`、"
        "理顺物理空间与合同算术、消除跨章重复台词、严格服从开篇成长曲线，输出完整单个 JSON Object。"
    )
    rep_user = (
        f"【开篇曲线要求】：\n{curve['bible_pacing_rule']}\n\n{tone_contract}\n\n"
        f"【必须彻底修复的高危缺陷】：\n{json.dumps(audit['high_issues'], ensure_ascii=False, indent=2)}\n\n"
        f"【待修复故事圣经】：\n{json.dumps(bible, ensure_ascii=False, indent=2)}"
    )
    try:
        repaired = client.call_json("prose", "v31_blueprint_repair", rep_sys, rep_user, max_tokens=8000)
        if bible_schema_valid_v31(repaired, num_chapters):
            repaired_bible = backfill_legacy_bible_slots(repaired, dna, num_chapters, opening_curve=curve_id)
            re_audit = {"has_high_issues": False, "high_issues": [], "all_issues": [], "initial_high_fixed": audit["high_issues"]}
            try:
                res2 = client.call_json(
                    "fast",
                    "v31_blueprint_reaudit",
                    sys_p,
                    f"【计划章数】：前 {num_chapters} 章\n【开篇曲线要求】：\n{curve['bible_pacing_rule']}\n\n"
                    f"【修复后故事圣经】：\n{json.dumps(repaired_bible, ensure_ascii=False, indent=2)}",
                    max_tokens=1400,
                )
                if isinstance(res2, dict) and isinstance(res2.get("issues"), list):
                    highs2 = [x for x in res2["issues"] if isinstance(x, dict) and x.get("severity") == "high"]
                    re_audit = {
                        "has_high_issues": bool(highs2),
                        "high_issues": highs2,
                        "all_issues": res2["issues"],
                        "initial_high_fixed": audit["high_issues"],
                    }
            except Exception:
                pass
            atomic_write_json(proj_dir / "blueprint_audit.json", re_audit)
            return repaired_bible
    except Exception:
        pass
    atomic_write_json(proj_dir / "blueprint_audit.json", audit)
    return bible


def compile_pilot_bible(
    client: LLMClient,
    proj_dir: Path,
    brief_text: str,
    num_chapters: int = 3,
    force: bool = False,
    engine_dna: str = "",
    extra_constraint: str = "",
    flavor_ids: list[str] | None = None,
    opening_curve: str = "",
) -> dict[str, Any]:
    bible_path = proj_dir / "story_bible.json"
    dna = infer_engine_dna(engine_dna or brief_text, flavor_ids=flavor_ids)
    curve_id = opening_curve or infer_opening_curve(brief_text, flavor_ids=flavor_ids, engine_dna=dna)
    if not force and bible_path.exists():
        loaded = read_json(bible_path)
        if isinstance(loaded, dict) and loaded.get("chapters_plan"):
            return backfill_legacy_bible_slots(loaded, dna, len(loaded["chapters_plan"]), opening_curve=curve_id)

    playbook = get_engine_playbook(dna)
    curve = get_opening_curve(curve_id)
    tone_contract = build_tone_and_payoff_contract(flavor_ids, brief_text, opening_curve=curve_id)
    sys_prompt = (
        f"你是顶级商业连载总编剧（v3.2 双维精准分流架构师）。\n"
        f"叙事引擎：**{dna}（{playbook['label']}）**\n"
        f"开篇曲线：**{curve_id}（{curve['label']}）**\n\n"
        f"{playbook['anti_formula_rules']}\n\n"
        f"{curve['bible_pacing_rule']}\n\n"
        f"{tone_contract}\n\n"
        "【蓝图硬铁律（每个字段精炼 1~3 句，整份 JSON 控制在 4600 字内以防截断）】：\n"
        "1. 必须输出 `core_ability_and_upgrade_anchor`（2句话写死核心能力边界与升级/破局法）与 `rule_assertions`（3~5条极简原子硬断言，如触发距离/接触介质/合同结算条件，供下游逐条严查）；\n"
        "2. 每章 `scene_locations` 严控 1~2 个地点；严禁物理空间悖论（如提前在未知座位划框套住未来落点）与合同收款算术矛盾；\n"
        "3. 每章规则演练至多 1~2 处，章末悬念至多 1~2 个且有因果关联，不同章节采用不同结尾形态且绝不跨章复读同一句台词/笑料；\n"
        "4. `narrative_voice_guide` 严禁写死重复微动作举例；`forbidden_premature_spoilers` 与 `ch1_opening_forbidden_terms` 只填 2~8 字纯字面词且不含本批角色名；\n"
        "5. 每一章必须包含全部 11 个必需键。\n\n"
        "严格输出单个顶层 JSON Object（必须以 `{` 开头）：\n"
        "{\n"
        '  "series_title": str,\n'
        f'  "engine_dna": "{dna}",\n'
        f'  "opening_curve": "{curve_id}",\n'
        '  "genre_and_tone": str,\n'
        '  "core_ability_and_upgrade_anchor": str,\n'
        '  "rule_assertions": [str, str, str],\n'
        '  "narrative_voice_guide": str,\n'
        '  "logline": str,\n'
        '  "ch1_opening_forbidden_terms": [str],\n'
        '  "forbidden_premature_spoilers": [str],\n'
        '  "open_loops_plan": [{"loop_id": "L1", "question_in_reader_mind": str, "plant_in_ch": int, "clue_via_object_not_speech": str, "do_not_reveal_yet": str}],\n'
        '  "show_dont_tell_playbook": [{"rule_name": str, "forbid_wiki_tell": str, "must_act_out_as": str}],\n'
        '  "characters": [{"name": str, "first_appear_ch": int, "name_introduced_how": str, "role": str, "vivid_traits": str, "surface_persona": str, "hidden_agenda_or_flaw": str, "speech_style": str}],\n'
        '  "chapters_plan": [\n'
        "    {\n"
        '      "chapter_num": int,\n'
        '      "title": str,\n'
        '      "scene_locations": ["主冲突地点"],\n'
        '      "opening_300_hook": str,\n'
        '      "obvious_cliche_blacklisted": str,\n'
        '      "chekhov_setups": [str],\n'
        '      "scene_1_setup": str,\n'
        '      "unexpected_complication": str,\n'
        '      "asymmetric_payoff_and_cost": str,\n'
        '      "information_withheld": str,\n'
        '      "chapter_end_strong_hook": str\n'
        "    }\n"
        "  ]\n"
        "}"
    )
    user_p = f"【原始设定与逻辑排雷要求】：\n{brief_text}\n\n{extra_constraint}\n请严格按上述顶层 JSON Object 结构输出前 {num_chapters} 章《v3.2 故事圣经》："
    try:
        bible = client.call_json("reasoning", "uni_stage1_bible", sys_prompt, user_p, max_tokens=7800)
    except Exception:
        bible = None

    if not bible_schema_valid_v31(bible, num_chapters):
        if isinstance(bible, list) and bible and all(isinstance(x, dict) for x in bible):
            wrap_p = (
                f"以下是已经写好的 `chapters_plan` 分章数组，请保留创意并补齐全部必需键 `{sorted(REQUIRED_CH_KEYS)}` 与 `rule_assertions`，"
                f"严格封装为顶层 JSON Object：\n\n{json.dumps(bible, ensure_ascii=False)[:4000]}\n\n【原始设定】：\n{brief_text[:2500]}"
            )
            bible = client.call_json("prose", "uni_stage1_bible_wrap", sys_prompt, wrap_p, max_tokens=7800)
        if not bible_schema_valid_v31(bible, num_chapters):
            fix_p = (
                f"请严格按顶层 JSON Object（必须以 `{{` 开头，严禁以 `[` 开头！）精炼完整输出全部 {num_chapters} 章《v3.2 故事圣经》"
                f"（每章必须含全部必需键 `{sorted(REQUIRED_CH_KEYS)}`）：\n\n【原始设定】：\n{brief_text}\n\n{extra_constraint}"
            )
            bible = client.call_json("prose", "uni_stage1_bible_schema_fix", sys_prompt, fix_p, temperature=0.5, max_tokens=7800)

    if not isinstance(bible, dict) or not bible.get("chapters_plan"):
        raise RuntimeError(f"v3.2 Story Bible 未返回有效 chapters_plan: {type(bible)}")

    bible = backfill_legacy_bible_slots(bible, dna, num_chapters, opening_curve=curve_id)
    bible = audit_and_repair_bible_blueprint(
        client, proj_dir, bible, brief_text, tone_contract, dna, num_chapters, opening_curve=curve_id
    )
    atomic_write_json(bible_path, bible)
    return bible


def rank_candidate_v31(dec: dict[str, Any], scan: dict[str, Any], cont_audit: dict[str, Any]) -> tuple[int, int, float]:
    err_w = readability_error_weight(scan)
    high_cnt = len((cont_audit or {}).get("high_bugs") or [])
    zero_bugs = 1 if high_cnt == 0 else 0
    if dec.get("degraded"):
        return (1 if (zero_bugs and err_w <= 1.5) else 0, zero_bugs, round(8.0 - err_w * 0.4 - high_cnt * 2.5, 4))
    voice = float(dec.get("living_voice_and_immersion") or 0.0)
    unp = float(dec.get("unpredictability_and_logic") or 0.0)
    hook = float(dec.get("page_turner_hook_pull") or 0.0)
    risk = float(dec.get("formulaic_or_loredump_risk") if dec.get("formulaic_or_loredump_risk") is not None else 0.5)
    comp = float(dec.get("composite") or round(voice * 1.4 + unp * 1.4 + hook * 1.4 - risk * 3.5, 3))
    pass_gate = (
        1
        if (
            zero_bugs
            and err_w <= 1.5
            and dec.get("verdict") == "pass"
            and comp >= 9.0
            and voice >= 2.15
            and unp >= 2.15
            and hook >= 2.2
            and risk <= 0.12
        )
        else 0
    )
    return (pass_gate, zero_bugs, round(comp - err_w * 0.35 - high_cnt * 2.5, 4))


def _extract_mini_continuity(
    client: LLMClient,
    ch_num: int,
    ch_text: str,
    core_ability_anchor: str = "",
) -> dict[str, Any]:
    """去示例污染的 v3.2 场记卡：忠于正文，锚定原书核心机制、合同金额与配角已用口癖/夸张动作。"""
    anchor_line = f"【本书核心能力/规则锚点（正文若尚未全展请如实记当前已知边界）】：{core_ability_anchor}\n" if core_ability_anchor else ""
    sys_p = (
        f"你是极严谨的连载连续性场记。请严格只依据第 {ch_num} 章实际正文提炼结构化硬事实承接卡 JSON Object。\n"
        "严禁脑补或照抄正文里不存在的数值、百分比或系统面板！\n"
        f"{anchor_line}\n"
        f'{{"chapter_num": {ch_num}, '
        '"current_clock_and_day": "第N天+具体时段/时刻", '
        '"ability_known_so_far": "截至本章主角实际摸清的能力用法、限制与升级线索（忠于正文）", '
        '"contract_and_money_state": "关键合同条款、待验收/未到账金额、违约扣款与余额现状（无则空串）", '
        '"prop_owner_and_exact_location": [str], '
        '"known_character_names": [str], '
        '"spoken_key_lines_and_gags": ["已说过的核心台词/笑料及配角夸张动作口癖（下章严禁原样复用）"], '
        '"ending_exact_moment": str}'
    )
    try:
        res = client.call_json("fast", f"v31_cont_ch{ch_num:02d}", sys_p, ch_text, max_tokens=1200)
        return res if isinstance(res, dict) else {}
    except Exception:
        return {}


def write_pilot_chapters(
    client: LLMClient,
    proj_dir: Path,
    bible: dict[str, Any],
    num_chapters: int = 3,
) -> dict[str, Any]:
    ch_dir = proj_dir / "chapters"
    ch_dir.mkdir(parents=True, exist_ok=True)
    dna = infer_engine_dna(bible)
    curve_id = infer_opening_curve(bible, engine_dna=dna)
    bible = backfill_legacy_bible_slots(bible, dna, num_chapters, opening_curve=curve_id)
    playbook = get_engine_playbook(dna)
    curve = get_opening_curve(curve_id)
    target_words = resolve_target_chapter_words(proj_dir, default=2800)
    anchor = str(bible.get("core_ability_and_upgrade_anchor") or bible.get("logline") or "")
    chapters_plan = (bible.get("chapters_plan") or [])[:num_chapters]

    prose_sys = build_lean_prose_sys(bible, playbook, curve, target_words=target_words)

    prev_ch_text = ""
    cont_cards: list[dict[str, Any]] = []
    chapters_summary: list[dict[str, Any]] = []

    for idx, cp in enumerate(chapters_plan):
        k = int(cp.get("chapter_num", idx + 1))
        title = clean_chapter_title(str(cp.get("title", f"第{k}章")))
        cp["title"] = title
        ch_file = ch_dir / f"ch_{k:03d}.md"
        eval_file = ch_dir / f"ch_{k:03d}_eval.json"

        visible_chars = [c for c in (bible.get("characters") or []) if int(c.get("first_appear_ch", 1)) <= k]
        active_loops = [lp for lp in (bible.get("open_loops_plan") or []) if int(lp.get("plant_in_ch", 1)) <= k]
        next_cp = chapters_plan[idx + 1] if idx + 1 < len(chapters_plan) else None
        end_hook_str = cp.get("chapter_end_strong_hook") or cp.get("chapter_end_hook") or "章末悬念"
        bound_note = (
            f"【断章红线】写到「{end_hook_str}」瞬间立刻收刀！下一章才写《{next_cp.get('title')}》，严禁抢跑！"
            if next_cp
            else f"【收尾强钩】精准刹在「{end_hook_str}」的悬念瞬间！"
        )
        prior_summary = json.dumps(cont_cards, ensure_ascii=False, indent=2) if cont_cards else ""

        user_p = (
            (f"【本书核心能力与升级锚点】：{anchor}\n\n" if anchor else "")
            + f"【截至第 {k} 章已出场人物档案（注意 `name_introduced_how` 自然引入姓名！）】：\n{json.dumps(visible_chars, ensure_ascii=False, indent=2)}\n\n"
            f"【只演不讲转化手册】：\n{json.dumps(bible.get('show_dont_tell_playbook'), ensure_ascii=False, indent=2)}\n\n"
            f"【本章悄悄藏在物件里的跨章盲盒（绝不提前说破！）】：\n{json.dumps(active_loops, ensure_ascii=False, indent=2)}\n\n"
            + (f"【前文各章结构化硬事实累积卡（严禁吃书、合同算术打架或复读台词/口癖！）】：\n{prior_summary}\n\n" if prior_summary else "")
            + f"【上一章末尾衔接】：\n{prev_ch_text[-1500:] if prev_ch_text else '（全书第1章开篇：按 opening_300_hook 直接进戏！）'}\n\n"
            f"【第 {k} 章《{title}》细纲】：\n{json.dumps(cp, ensure_ascii=False, indent=2)}\n\n"
            f"{bound_note}\n"
            f"请撰写第 {k} 章纯小说正文（约 {target_words} 字，使用中文弯引号“”，不加标题）："
        )

        best_txt = ""
        best_scan: dict[str, Any] = {}
        best_cont: dict[str, Any] = {}
        best_dec: dict[str, Any] = {}

        for attempt in range(2):
            tag = f"uni_ch{k:02d}_r{attempt}"
            if attempt == 0:
                raw = client.call_text("prose", tag, prose_sys, user_p, max_tokens=6200)
            else:
                retry_p = (
                    f"{user_p}\n\n"
                    f"【主编盲读与连续性打回意见（上一版评分：{json.dumps(best_dec, ensure_ascii=False)}；"
                    f"必须清零的残留穿帮：{json.dumps({'scan': summarize_scan_for_eval(best_scan), 'bugs': best_cont.get('high_bugs', [])}, ensure_ascii=False)}）】：\n"
                    "- 最高准则：若残留穿帮指出细纲局部细节与前文规则断言/时间线/合同算术/道具位置冲突，以彻底清零穿帮和逻辑自洽为最高优先级；\n"
                    "- 请同步提升活人声音、喜剧/戏剧张力与章末克制钩子！"
                )
                raw = client.call_text("prose", tag, prose_sys, retry_p, max_tokens=6200)

            cand_txt = normalize_cn_quotes(strip_chapter_heading(raw))
            cand_scan = scan_readability(cand_txt, bible, is_chapter_1=(k == 1), target_words=target_words)
            cand_cont = audit_continuity_flash(
                client, f"uni_flash_audit_ch{k:02d}_r{attempt}", k, cand_txt, prior_summary, prev_ch_text, bible=bible
            )
            cand_txt, cand_scan, cand_cont = surgical_polish_and_recheck_v31(
                client,
                f"uni_fix_ch{k:02d}_r{attempt}",
                k,
                cand_txt,
                cand_scan,
                cand_cont,
                bible,
                prior_summary,
                prev_ch_text,
                cp=cp,
                target_words=target_words,
            )
            cand_dec = evaluate_chapter_v31(
                client, f"uni_eval_ch{k:02d}_r{attempt}", k, playbook["label"], cand_txt, opening_curve=curve_id
            )

            if not best_txt or rank_candidate_v31(cand_dec, cand_scan, cand_cont) >= rank_candidate_v31(best_dec, best_scan, best_cont):
                best_txt, best_scan, best_cont, best_dec = cand_txt, cand_scan, cand_cont, cand_dec
            if rank_candidate_v31(best_dec, best_scan, best_cont)[0] == 1:
                break

        ev_out = {
            "readability_scan": summarize_scan_for_eval(best_scan),
            "continuity_audit": best_cont,
            "decision": best_dec,
        }
        atomic_write_text(ch_file, best_txt + "\n")
        atomic_write_json(eval_file, ev_out)
        prev_ch_text = best_txt
        if k < num_chapters:
            cont_cards.append(_extract_mini_continuity(client, k, best_txt, core_ability_anchor=anchor))
        chapters_summary.append({"chapter_num": k, "title": title, "chapter_path": str(ch_file), "eval": ev_out})

    manuscripts = rebuild_manuscripts(proj_dir)
    return {
        "series_title": bible.get("series_title", proj_dir.name),
        "engine_dna": dna,
        "opening_curve": curve_id,
        "chapters": chapters_summary,
        "manuscripts": manuscripts,
    }
