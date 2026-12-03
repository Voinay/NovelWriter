"""
auditor.py
v3.2 确定性零负担可读性机检器 + 规则断言/合同/空间 Flash 穿帮审计 + 核心情节保护手术刀精修 + 曲线差异化 Decision 盲读门控。
静态词库与正则统一读取跨端共享 `shared/writing_rules/linter_rules.json`。
"""

from __future__ import annotations

import json
import math
import re
from typing import Any

from novel_writer.llm import LLMClient
from novel_writer.writing_rules import get_opening_curve, load_linter_rules_doc

_LINTER_DOC = load_linter_rules_doc()

AI_SLOP_PATTERNS: list[tuple[str, str]] = [
    (item["pattern"], item["label"]) for item in (_LINTER_DOC.get("zh_ai_slop_patterns") or [])
]
WIKI_LECTURE_PATTERNS: list[tuple[str, str]] = [
    (item["pattern"], item["label"]) for item in (_LINTER_DOC.get("zh_wiki_lecture_patterns") or [])
]
CAM_JARGON_RE = re.compile("|".join(_LINTER_DOC.get("cam_jargon_patterns") or [r"特写镜头"]))
NEGATION_PIVOT_FULL_RE = re.compile(_LINTER_DOC["negation_pivot_regex"])
ANNOUNCER_LINE_RE = re.compile(_LINTER_DOC["announcer_line_regex"])
ANNOUNCER_ACTION_STOP_CHARS: set[str] = set(
    _LINTER_DOC.get("announcer_action_stop_chars")
    or "了着过没不他她我你这那门手脚眼笑哭走跑站坐看听说动停开闭来去拿放掉落地空静声"
)
MIND_MOUTH_TIC_RE = re.compile(_LINTER_DOC["mind_mouth_tic_regex"])
ACTION_TIC_PATTERNS: dict[str, re.Pattern[str]] = {
    k: re.compile(v) for k, v in (_LINTER_DOC.get("action_tic_patterns") or {}).items()
}
SIMILE_WORD_RE = re.compile(
    r"像(?!是?[一二三四五六七八九十百千万两几半\d]+(?:个|只|条|道|座|台|具|张|把|根|颗|块|声|步|尺|寸|米|斤|岁|年|天|次|下|秒|分钟))"
    r"(?![往向朝在跟和与被把让给替对从由自要会能可真太更最那这什怎谁哪儿里外上下])|如同|仿佛|好似|宛如|好比"
)
ALLOWED_LATIN_ACRONYMS: set[str] = set(_LINTER_DOC.get("allowed_latin_acronyms") or []) | {"二维码"}
FALSE_POSITIVE_MARKERS = ("不构成bug", "不构成 bug", "不算漏引入", "应删除此条误报", "此条误报", "无需修改")


def normalize_cn_quotes(text: str) -> str:
    """将英文直双引号按奇偶配对规范化为标准中文弯引号“”。"""
    out: list[str] = []
    open_q = True
    for ch in text:
        if ch == '"':
            out.append("“" if open_q else "”")
            open_q = not open_q
        else:
            out.append(ch)
    return "".join(out)


def strip_chapter_heading(text: str) -> str:
    lines = text.strip().splitlines()
    while lines and re.match(
        r"^\s*(?:#+|\*\*)?\s*(?:第[一二三四五六七八九十百千0-9]+[章集回話话]|Chapter\s+[0-9IVXLC]+)\b",
        lines[0].strip(),
        flags=re.IGNORECASE,
    ):
        lines.pop(0)
        while lines and not lines[0].strip():
            lines.pop(0)
    return "\n".join(lines).strip()


def _extract_sentence(text: str, start_idx: int, end_idx: int) -> str:
    s = max(text.rfind("。", 0, start_idx), text.rfind("\n", 0, start_idx)) + 1
    e_cands = [idx for idx in (text.find("。", end_idx), text.find("\n", end_idx)) if idx != -1]
    e = min(e_cands) + 1 if e_cands else len(text)
    return text[s:e].strip()


def scan_readability(
    text: str,
    bible: dict[str, Any] | None = None,
    is_chapter_1: bool = False,
    target_words: int = 0,
) -> dict[str, Any]:
    """零 Token 确定性扫描：AI八股、否定转折、真报幕段（放行短动作句）、心里嘴上、微动作复读、镜头词、百科旁白、剧透词、比喻密度与软篇幅监控。"""
    bible = bible or {}
    clean_len = max(1, len(text.replace("\n", "").strip()))

    regex_hits: list[dict[str, Any]] = []
    for pat, label in AI_SLOP_PATTERNS:
        for m in re.finditer(pat, text):
            regex_hits.append(
                {
                    "match": m.group(0),
                    "label": label,
                    "start": m.start(),
                    "end": m.end(),
                    "sentence": _extract_sentence(text, m.start(), m.end()),
                }
            )

    neg_matches = list(NEGATION_PIVOT_FULL_RE.finditer(text))
    neg_excess = [_extract_sentence(text, m.start(), m.end()) for m in neg_matches[1:]] if len(neg_matches) > 1 else []
    cam_hits = [m.group(0) for m in CAM_JARGON_RE.finditer(text)]

    wiki_hits: list[dict[str, str]] = []
    for pat, desc in WIKI_LECTURE_PATTERNS:
        for m in re.finditer(pat, text):
            wiki_hits.append({"match": m.group(0), "reason": desc, "sentence": _extract_sentence(text, m.start(), m.end())})

    spoiler_hits = [
        str(sp).strip()
        for sp in (bible.get("forbidden_premature_spoilers") or [])
        if 2 <= len(str(sp).strip()) <= 10 and str(sp).strip() in text
    ]
    opening_premature: list[str] = []
    if is_chapter_1:
        head_slice = text[:560]
        opening_premature = [
            str(term).strip()
            for term in (bible.get("ch1_opening_forbidden_terms") or [])
            if 2 <= len(str(term).strip()) <= 10 and str(term).strip() in head_slice
        ]

    paragraphs = [p.strip() for p in text.splitlines() if p.strip() and p.strip() != "---"]
    dense_simile_paras: list[str] = []
    announcer_lines: list[str] = []
    total_similes = 0
    for p in paragraphs:
        cnt = len(SIMILE_WORD_RE.findall(p))
        total_similes += cnt
        if cnt >= 2:
            dense_simile_paras.append(p[:90] + ("…" if len(p) > 90 else ""))
        if ANNOUNCER_LINE_RE.match(p) and not any(ch in ANNOUNCER_ACTION_STOP_CHARS for ch in p[:-1]):
            announcer_lines.append(p)

    similes_per_1k = round(total_similes * 1000.0 / clean_len, 2)
    mind_mouth_count = len(MIND_MOUTH_TIC_RE.findall(text))
    action_tics = {k: len(pat.findall(text)) for k, pat in ACTION_TIC_PATTERNS.items()}
    action_tic_excess = {k: v for k, v in action_tics.items() if v > 1}

    stray_english = [
        w
        for w in re.findall(r"[A-Za-z]{2,}", text)
        if w not in ALLOWED_LATIN_ACRONYMS and w.upper() not in ALLOWED_LATIN_ACRONYMS
    ]

    sentences = [s.strip() for s in re.split(r"[。！？\n]+", text) if len(s.strip()) >= 4]
    lengths = [len(s) for s in sentences]
    mean_len = sum(lengths) / len(lengths) if lengths else 0.0
    std_len = math.sqrt(sum((x - mean_len) ** 2 for x in lengths) / len(lengths)) if lengths else 0.0

    report: dict[str, Any] = {
        "char_count": clean_len,
        "target_words": target_words,
        "paragraph_count": len(paragraphs),
        "regex_hits": regex_hits,
        "ai_slop_count": len(regex_hits),
        "negation_pivot_total": len(neg_matches),
        "negation_pivot_excess": neg_excess,
        "announcer_lines": announcer_lines,
        "announcer_line_count": len(announcer_lines),
        "mind_mouth_tic_count": mind_mouth_count,
        "action_tics": action_tics,
        "action_tic_excess": action_tic_excess,
        "cam_jargon_hits": cam_hits,
        "cam_jargon_count": len(cam_hits),
        "wiki_lecture_hits": wiki_hits,
        "wiki_lecture_count": len(wiki_hits),
        "spoiler_hits": spoiler_hits,
        "opening_premature_terms": opening_premature,
        "total_similes": total_similes,
        "similes_per_1k": similes_per_1k,
        "dense_simile_paras": dense_simile_paras,
        "dense_simile_para_count": len(dense_simile_paras),
        "stray_english_words": stray_english,
        "sentence_count": len(lengths),
        "sentence_len_mean": round(mean_len, 1),
        "sentence_len_std": round(std_len, 1),
        "rhythm_warning": std_len < 7.0 and len(lengths) >= 15,
    }
    report["error_weight"] = round(readability_error_weight(report), 2)
    length_ok = True
    if target_words > 0:
        length_ok = int(target_words * 0.65) <= clean_len <= int(target_words * 1.42)
    report["all_clean"] = (
        report["ai_slop_count"] == 0
        and len(neg_excess) == 0
        and report["announcer_line_count"] <= 1
        and mind_mouth_count <= 1
        and not action_tic_excess
        and report["cam_jargon_count"] == 0
        and report["wiki_lecture_count"] == 0
        and not spoiler_hits
        and not opening_premature
        and not stray_english
        and length_ok
    )
    return report


def readability_error_weight(scan: dict[str, Any]) -> float:
    if "error_weight" in scan and "ai_slop_count" not in scan:
        return float(scan.get("error_weight") or 0.0)
    tic_pen = sum((v - 1) * 1.5 for v in (scan.get("action_tic_excess") or {}).values())
    tw = int(scan.get("target_words") or 0)
    cc = int(scan.get("char_count") or 0)
    over_len_pen = max(0.0, (cc - tw * 1.38) / 400.0) if tw > 0 and cc > 0 else 0.0
    under_len_pen = max(0.0, (tw * 0.68 - cc) / 350.0) if tw > 0 and cc > 0 else 0.0
    return (
        scan.get("ai_slop_count", 0) * 1.2
        + len(scan.get("negation_pivot_excess") or []) * 1.0
        + max(0, scan.get("announcer_line_count", 0) - 1) * 1.2
        + max(0, scan.get("mind_mouth_tic_count", 0) - 1) * 1.2
        + tic_pen
        + scan.get("cam_jargon_count", 0) * 2.0
        + scan.get("wiki_lecture_count", 0) * 3.0
        + len(scan.get("spoiler_hits") or []) * 4.0
        + len(scan.get("opening_premature_terms") or []) * 3.0
        + scan.get("dense_simile_para_count", 0) * 1.2
        + len(scan.get("stray_english_words") or []) * 2.0
        + max(0.0, float(scan.get("similes_per_1k", 0.0)) - 4.2)
        + over_len_pen
        + under_len_pen
    )


def filter_self_contradictory_bugs(raw_bugs: list[Any]) -> list[dict[str, Any]]:
    cleaned: list[dict[str, Any]] = []
    for b in raw_bugs:
        if not isinstance(b, dict):
            continue
        sug = str(b.get("fix_suggestion") or "")
        if any(k in sug for k in FALSE_POSITIVE_MARKERS):
            continue
        cleaned.append(b)
    return cleaned


def audit_continuity_flash(
    client: LLMClient,
    step_tag: str,
    ch_num: int,
    ch_text: str,
    prior_summary: str,
    prior_tail: str,
    bible: dict[str, Any] | None = None,
) -> dict[str, Any]:
    """用廉价 `fast` 槽执行规则断言/物理空间/合同算术/跨章名词/撞梗复读审计，并带合法背景白名单与自相矛盾误报过滤。"""
    bible = bible or {}
    visible_chars = [
        {
            "name": c.get("name"),
            "role": c.get("role"),
            "background_anchor": c.get("hidden_agenda_or_flaw") or c.get("surface_persona"),
        }
        for c in (bible.get("characters") or [])
        if int(c.get("first_appear_ch", 1)) <= ch_num
    ]
    loops = [
        {"loop_id": lp.get("loop_id"), "clue": lp.get("clue_via_object_not_speech"), "backstory": lp.get("do_not_reveal_yet")}
        for lp in (bible.get("open_loops_plan") or [])
        if int(lp.get("plant_in_ch", 1)) <= ch_num
    ]
    assertions = [str(a).strip() for a in (bible.get("rule_assertions") or []) if str(a).strip()]
    anchor = str(bible.get("core_ability_and_upgrade_anchor") or bible.get("logline") or "")

    sys_p = (
        "你是极其较真的「连载逻辑、规则断言与物理空间校对员」。只挑出**真正客观存在的硬穿帮**，严禁吹毛求疵改文风或误杀合法伏笔：\n"
        "核查清单：\n"
        "1. **规则硬断言逐条核对**：正文是否违背下方 `rule_assertions` 与核心能力锚点（如规定“皮肤直接接触才发声、离手即静音”，却写成隔着背包/隔空一直发声）？（合理的新升级进展只要正文演出了探索过程，不算漂移。）\n"
        "2. **物理空间、合同违约与算术名词一致性（重中之重）**：\n"
        "   - 空间方位是否打架（A座位划的框瞬移到B排、门内够门外锁、平房凭空变楼下）？\n"
        "   - 合同条款、赔付条件与金额算术是否自相矛盾（如前文规定次日验收才结算/动一件扣两千，本章违约未验收却把整笔钱算作已到账进账）？\n"
        "   - 跨章核心名词、岗位、次数是否漂移（如前文说87次已读不回紧接着晒拒信、理货员变收银岗、物件归属前后打架）？\n"
        "3. **跨章撞梗与配角口癖复读**：是否把前文用过的核心台词/笑料/反杀套路或配角夸张动作（如连续几章都拍桌飞拖鞋）原样复读？\n"
        "4. **无来源上帝视角与姓名漏引入**：主角是否凭空说出未查证外部秘密或陌生人全名？（**关键豁免**：① 同场景他人喊出/自报/铭牌亮过姓名不算漏引入；② 人物亲历过往或旧怨在下方【合法背景与暗线白名单】里有设定，本章首次借台词/回忆自然吐露属于合法展开，严禁误判！）\n"
        "5. **过早遗书/长对白倒设定**：是否借一封完整遗书或长篇说教直接倒光全书终极危机与天选身份？\n\n"
        "注意：如果你自己判断某条不构成硬穿帮，**绝不要把它放进 bugs 数组**！\n"
        '严格输出 JSON Object：{"has_high_bugs": bool, "bugs": [{"severity": "high"|"low", "category": str, "quote_or_loc": str, "fix_suggestion": str}]}'
    )
    user_p = (
        f"【本书核心能力/规则锚点】：{anchor or '（无）'}\n"
        f"【规则硬断言（必须逐条严查）】：{json.dumps(assertions, ensure_ascii=False)}\n\n"
        f"【合法人物背景与暗线白名单（允许在本章首次自然揭露，勿误杀！）】：\n"
        f"{json.dumps({'characters': visible_chars, 'open_loops': loops}, ensure_ascii=False, indent=2)}\n\n"
        f"【前文各章硬事实承接卡】：\n{prior_summary or '（本章为第1章，无前文）'}\n\n"
        f"【上一章末尾节选】：\n{prior_tail[-1000:] if prior_tail else '（无）'}\n\n"
        f"【待校对的第 {ch_num} 章正文】：\n{ch_text}"
    )
    try:
        res = client.call_json("fast", step_tag, sys_p, user_p, max_tokens=1500)
        if isinstance(res, dict) and isinstance(res.get("bugs"), list):
            cleaned = filter_self_contradictory_bugs(res["bugs"])
            high_bugs = [b for b in cleaned if b.get("severity") == "high"]
            return {"has_high_bugs": bool(high_bugs), "high_bugs": high_bugs, "all_bugs": cleaned}
    except Exception:
        pass
    return {"has_high_bugs": False, "high_bugs": [], "all_bugs": []}


def surgical_polish_and_recheck_v31(
    client: LLMClient,
    step_tag: str,
    ch_num: int,
    text: str,
    scan: dict[str, Any],
    cont_audit: dict[str, Any],
    bible: dict[str, Any],
    prior_summary: str = "",
    prior_tail: str = "",
    cp: dict[str, Any] | None = None,
    target_words: int = 0,
) -> tuple[str, dict[str, Any], dict[str, Any]]:
    """带核心高潮保护锁 + 控长提醒 + 不早退静态收口的手术刀精修，并复查 Flash 确保 `high_bugs` 真下降（最多 2 轮）。"""
    is_chapter_1 = ch_num == 1
    old_high = (cont_audit or {}).get("high_bugs") or []
    cur_txt, cur_scan, cur_cont = text, scan, dict(cont_audit or {"has_high_bugs": False, "high_bugs": [], "all_bugs": []})
    if readability_error_weight(cur_scan) <= 1.0 and not old_high:
        return cur_txt, cur_scan, cur_cont

    cp = cp or {}
    protected_beats = {
        "must_preserve_core_setup": cp.get("scene_1_setup"),
        "must_preserve_payoff_and_climax": cp.get("asymmetric_payoff_and_cost"),
        "must_preserve_end_hook": cp.get("chapter_end_strong_hook"),
    }
    has_protected = any(v for v in protected_beats.values())

    for p_idx in range(2):
        high_bugs = cur_cont.get("high_bugs") or []
        need_static = readability_error_weight(cur_scan) > 1.5 or (p_idx == 0 and readability_error_weight(cur_scan) > 1.0)
        if not high_bugs and not need_static:
            break
        issues: dict[str, Any] = {}
        if high_bugs:
            issues["continuity_and_logic_bugs_MUST_FIX"] = high_bugs[:5]
        if need_static:
            if cur_scan.get("regex_hits"):
                issues["ai_slop"] = [h["sentence"] for h in cur_scan["regex_hits"][:6]]
            if cur_scan.get("negation_pivot_excess"):
                issues["negation_pivots_rewrite_directly"] = cur_scan["negation_pivot_excess"][:6]
            if cur_scan.get("announcer_line_count", 0) > 1:
                issues["announcer_single_lines_merge"] = cur_scan["announcer_lines"][:6]
            if cur_scan.get("mind_mouth_tic_count", 0) > 1:
                issues["mind_mouth_tic_max_1"] = cur_scan["mind_mouth_tic_count"]
            if cur_scan.get("action_tic_excess"):
                issues["repeated_micro_actions_diversify"] = cur_scan["action_tic_excess"]
            if cur_scan.get("wiki_lecture_hits"):
                issues["wiki_lectures"] = cur_scan["wiki_lecture_hits"][:6]
            if cur_scan.get("spoiler_hits"):
                issues["forbidden_spoilers"] = cur_scan["spoiler_hits"]
            if cur_scan.get("opening_premature_terms"):
                issues["ch1_opening_forbidden"] = cur_scan["opening_premature_terms"]
            if cur_scan.get("dense_simile_paras"):
                issues["dense_simile_paras"] = cur_scan["dense_simile_paras"][:6]
            if cur_scan.get("stray_english_words"):
                issues["stray_english_words"] = cur_scan["stray_english_words"]
            if target_words > 0 and cur_scan["char_count"] > int(target_words * 1.38):
                issues["trim_bloated_water"] = (
                    f"当前 {cur_scan['char_count']} 字偏长，请顺手删减重复内心解释与注水段落，精炼回 {target_words}~{int(target_words * 1.2)} 字"
                )
        if not issues:
            break

        fix_sys = (
            "你是顶流商业连载主编兼连续性校对总监。请对本章正文做精准局部手术刀精修：\n"
            "1. **最高优先级：彻底修干净 `continuity_and_logic_bugs_MUST_FIX` 里的规则断言、合同算术、物理空间、时间线与重复台词穿帮**；\n"
            "2. **【核心情节保护锁】绝不允许删毁或平庸化 `PROTECTED_STORY_BEATS` 里规定的核心社死爆点、趣味机制、核心情感台词与章末钩子！** 只能修正其中的逻辑/时空衔接漏洞；\n"
            "3. 顺手清零清单里的 AI 八股、百科旁白、多余否定转折与注水段，保留活人喜剧节奏与生动短句，统一中文弯引号“”，只输出纯正文不加标题。"
        )
        tag = step_tag if p_idx == 0 else f"{step_tag}_p2"
        prot_block = (
            f"【PROTECTED_STORY_BEATS（不可删毁的核心情节点）】：\n{json.dumps(protected_beats, ensure_ascii=False, indent=2)}\n\n"
            if has_protected
            else ""
        )
        cand = normalize_cn_quotes(
            strip_chapter_heading(
                client.call_text(
                    "prose",
                    tag,
                    fix_sys,
                    f"{prot_block}【待精修问题与穿帮清单】：\n{json.dumps(issues, ensure_ascii=False, indent=2)}\n\n【待精修原文】：\n{cur_txt}",
                    temperature=0.55,
                )
            )
        )
        cand_scan = scan_readability(cand, bible, is_chapter_1=is_chapter_1, target_words=target_words)
        min_chars = int(target_words * 0.55) if target_words > 0 else 1400
        if cand_scan["char_count"] < min_chars:
            break
        if high_bugs:
            new_cont = audit_continuity_flash(client, f"{tag}_re", ch_num, cand, prior_summary, prior_tail, bible=bible)
            new_cnt = len(new_cont.get("high_bugs") or [])
            if new_cnt < len(high_bugs) or (
                new_cnt == len(high_bugs) and readability_error_weight(cand_scan) < readability_error_weight(cur_scan)
            ):
                cur_txt, cur_scan, cur_cont = cand, cand_scan, new_cont
            if new_cnt == 0 and readability_error_weight(cur_scan) <= 1.5:
                break
        else:
            if readability_error_weight(cand_scan) < readability_error_weight(cur_scan):
                cur_txt, cur_scan = cand, cand_scan
            break
    return cur_txt, cur_scan, cur_cont


def surgical_polish_v31(
    client: LLMClient,
    step_tag: str,
    text: str,
    scan: dict[str, Any],
    cont_audit: dict[str, Any],
    bible: dict[str, Any],
    is_chapter_1: bool,
) -> tuple[str, dict[str, Any]]:
    """兼容旧签名的单章手术刀精修入口。"""
    cand, cand_scan, _ = surgical_polish_and_recheck_v31(
        client, step_tag, 1 if is_chapter_1 else 2, text, scan, cont_audit, bible
    )
    return cand, cand_scan


def fix_readability_if_needed(
    client: LLMClient,
    step_tag: str,
    text: str,
    scan: dict[str, Any],
    bible: dict[str, Any],
    is_chapter_1: bool,
) -> tuple[str, dict[str, Any]]:
    return surgical_polish_v31(client, step_tag, text, scan, {"high_bugs": []}, bible, is_chapter_1)


def evaluate_chapter_v31(
    client: LLMClient,
    step_tag: str,
    chapter_num: int,
    engine_label: str,
    chapter_text: str,
    opening_curve: str = "",
) -> dict[str, Any]:
    curve = get_opening_curve(opening_curve) if opening_curve else {}
    q1_inst = (
        f"（类型：{engine_label}）{curve['decision_q1']}"
        if curve.get("decision_q1")
        else f"【活人声音与丝滑代入感（类型：{engine_label}）】主角和配角是否像带着指纹的活人？现场呼吸是否自然好读、毫无AI播报腔与设定说明书感？"
    )
    q2_key = "decision_q2_ch1" if chapter_num == 1 else "decision_q2_later"
    q2_inst = (
        curve[q2_key]
        if curve.get(q2_key)
        else "【反制式惊喜感与破局说服力】场景发展是否有‘意料之外、情理之中’的职业野路子解法或连锁反差？前文铺垫是否扎实、不靠临时机械降神或回合制放技能？"
    )
    questions = {
        "living_voice_and_immersion": {
            "type": "score",
            "instructions": q1_inst,
            "criteria": [
                "像工具人或设定说明书，读着累且抽离",
                "能读懂但腔调偏平、笑点/张力不足或有明显AI生成腔",
                "人物鲜活有烟火气和独特说话味道，读起来顺滑轻松",
                "独一份的活人叙述声音，细节长在生活里，让人立刻喜欢上主角",
            ],
        },
        "unpredictability_and_logic": {
            "type": "score",
            "instructions": q2_inst,
            "criteria": [
                "极度制式速通（如一节课全掌握/回合制放技能/遗书倒设定），或关键逻辑/合同算术牵强穿帮",
                "中规中矩，走向基本在预料之中或依赖巧合/异能代劳",
                "节奏扎实、打破常规预期，解法自然长在主角行动与规则里，有说服力",
                "拍案叫绝！伏笔与机制在关键时刻炸出爆笑名场面或神转折，张力拉满",
            ],
        },
        "page_turner_hook_pull": {
            "type": "score",
            "instructions": "【信息吝啬与章末钩子拉力】信息是否克制地藏在物件/人物关系里（章末悬念克制在 1~2 个、不堆砌新问题抢余味），读完最后一行时是不是抓心挠肝想立刻点下一章？",
            "criteria": [
                "圆滑平淡或把底牌倒光了，看完毫无点下一章的欲望",
                "只有常规换地图预告，或结尾堆砌过多杂乱悬念抢走余味",
                "开篇抓人、中段有递进，章末留下极强好奇或克制冷钩",
                "上头停不下来！微钩与跨章暗线层层咬住，非立刻看下一章不可",
            ],
        },
        "formulaic_or_loredump_risk": {
            "type": "noul",
            "instructions": (
                "本章是否存在‘规则反复演示像教程、速通实验说明书感、结尾堆砌3个以上互不相关的新悬念、强行塞伪系统面板说明、"
                "遗书/长对白一次性倒世界观、动作/句式机械复读’的毛病？（越低越好！）"
            ),
        },
        "verdict": {
            "type": "choice",
            "instructions": f"作为极其挑剔的起点/番茄白金主编，第 {chapter_num} 章是否达到让人一口气读完并立刻追更的放行标准？",
            "criteria": {
                "pass": "活人感强、节奏贴合题材曲线、逻辑立得住、钩子够狠，立刻放行",
                "revise": "有明显短板（太温吞、速通没爆点、规则重复演示、逻辑跳步或结尾过载），需重写",
                "reject": "AI流水账或严重穿帮，打回",
            },
        },
    }
    try:
        res = client.decide(step_tag, chapter_text, questions)
    except Exception as exc:
        return {
            "degraded": True,
            "model": "degraded",
            "error": str(exc),
            "living_voice_and_immersion": None,
            "unpredictability_and_logic": None,
            "page_turner_hook_pull": None,
            "formulaic_or_loredump_risk": None,
            "verdict": "degraded_unverified",
            "composite": 0.0,
        }
    ans = res.get("answers") or {}
    voice = round(float((ans.get("living_voice_and_immersion") or {}).get("score", 0)), 3)
    unp = round(float((ans.get("unpredictability_and_logic") or {}).get("score", 0)), 3)
    hook = round(float((ans.get("page_turner_hook_pull") or {}).get("score", 0)), 3)
    risk = round(float((ans.get("formulaic_or_loredump_risk") or {}).get("noul", 0.5)), 3)
    verdict = str((ans.get("verdict") or {}).get("choice", "revise"))
    composite = round(voice * 1.4 + unp * 1.4 + hook * 1.4 - risk * 3.5, 3)
    return {
        "degraded": False,
        "model": f"{res.get('provider', 'decision')}:{res.get('model', 'model')}",
        "living_voice_and_immersion": voice,
        "unpredictability_and_logic": unp,
        "page_turner_hook_pull": hook,
        "formulaic_or_loredump_risk": risk,
        "effortless_immersion": voice,
        "charm_humor_and_payoff": hook,
        "synopsis_summary_feel": risk,
        "verdict": verdict,
        "composite": composite,
    }


def evaluate_blind_reader(
    client: LLMClient,
    step_tag: str,
    chapter_num: int,
    genre_and_tone: str,
    chapter_text: str,
) -> dict[str, Any]:
    return evaluate_chapter_v31(client, step_tag, chapter_num, genre_and_tone, chapter_text)


def summarize_scan_for_eval(scan: dict[str, Any]) -> dict[str, Any]:
    return {
        "char_count": scan["char_count"],
        "ai_slop_count": scan["ai_slop_count"],
        "negation_pivot_total": scan.get("negation_pivot_total", 0),
        "announcer_line_count": scan.get("announcer_line_count", 0),
        "mind_mouth_tic_count": scan.get("mind_mouth_tic_count", 0),
        "action_tic_excess": scan.get("action_tic_excess", {}),
        "cam_jargon_count": scan["cam_jargon_count"],
        "wiki_lecture_count": scan["wiki_lecture_count"],
        "spoiler_hits": scan["spoiler_hits"],
        "opening_premature_terms": scan["opening_premature_terms"],
        "stray_english_words": scan["stray_english_words"],
        "total_similes": scan["total_similes"],
        "similes_per_1k": scan["similes_per_1k"],
        "dense_simile_para_count": scan["dense_simile_para_count"],
        "sentence_len_std": scan["sentence_len_std"],
        "error_weight": round(readability_error_weight(scan), 2),
        "all_clean": bool(scan.get("all_clean", True)),
    }
