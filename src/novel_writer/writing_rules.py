"""
writing_rules.py
跨端共享规则加载器（Python / Rust 共用 `shared/writing_rules/*.json`）：
- 加载爽感配方菜单、防模式坍塌跨界种子池、v3.2 五大叙事引擎 × 四类开篇成长曲线心法与静态去 AI 味词库；
- 提供防剧透词表自动清洗（仅保留 2~10 字字面词，剔除本批已出场角色名）；
- 提供 `SLOT_REASONING` / `SLOT_PROSE` 误配轻量（Flash/Mini/Lite）模型时的温和质量提示。
"""

from __future__ import annotations

import json
import re
from functools import lru_cache
from typing import Any

from novel_writer.storage import ROOT_DIR

RULES_DIR = ROOT_DIR / "shared" / "writing_rules"
SENTENCE_PUNCT_RE = re.compile(r"[，。！？；：、,.!?;:\n\r（）()【】\[\]“”\"']")
NEGATED_CLAUSE_RE = re.compile(r"(?:严禁|禁止|不要|别写|拒绝|切忌)[^，。；！？\n（）()]{0,18}")


def _strip_negated_clauses(text: str) -> str:
    return NEGATED_CLAUSE_RE.sub("", text or "")


@lru_cache(maxsize=1)
def load_seed_bank_doc() -> dict[str, Any]:
    return json.loads((RULES_DIR / "seed_bank.json").read_text(encoding="utf-8"))


@lru_cache(maxsize=1)
def load_engine_playbooks_doc() -> dict[str, Any]:
    return json.loads((RULES_DIR / "engine_playbooks.json").read_text(encoding="utf-8"))


@lru_cache(maxsize=1)
def load_linter_rules_doc() -> dict[str, Any]:
    return json.loads((RULES_DIR / "linter_rules.json").read_text(encoding="utf-8"))


def get_flavor_menu() -> list[dict[str, str]]:
    return list(load_seed_bank_doc().get("flavor_menu") or [])


def resolve_seed_domain(genre_or_domain: str, raw_text: str = "") -> tuple[str, dict[str, list[str]]]:
    doc = load_seed_bank_doc()
    domains = doc.get("domains") or {}
    key = (genre_or_domain or "").strip()
    text_low = (raw_text or "").lower()
    combined = f"{key.lower()} {text_low}"

    def _by_text(s: str) -> str | None:
        if any(w in s for w in ("修仙", "玄幻", "仙侠", "宗门", "炼丹", "筑基", "xianxia", "xuanhuan")):
            return "xianxia"
        if any(w in s for w in ("科幻", "机甲", "星际", "末世", "废土", "深空", "西幻", "魔法", "巨龙", "蒸汽", "scifi", "fantasy")):
            return "scifi_fantasy"
        if any(w in s for w in ("校园", "大学", "高中", "校花", "同班", "室友", "助学金", "宿舍", "现代异能", "都市异能", "警花", "有关部门")):
            return "modern_urban_campus"
        if any(w in s for w in ("怪谈", "悬疑", "刑侦", "horror", "mystery")):
            return "mystery_rule"
        if any(w in s for w in ("豪门", "宅斗", "权谋", "商战", "年代")):
            return "urban_counterattack"
        if any(w in s for w in ("民俗", "志怪", "纸扎", "器物", "古董", "渔具", "凶宅")):
            return "modern_folklore"
        return None

    text_hit = _by_text(text_low)
    if text_hit and (key in ("", "auto", "urban_folklore", "modern_folklore", "superpower_action")):
        return text_hit, domains[text_hit]
    if key in domains:
        return key, domains[key]
    mapped = (doc.get("genre_to_domain") or {}).get(key)
    if mapped and mapped in domains and key != "auto":
        return mapped, domains[mapped]
    comb_hit = _by_text(combined)
    if comb_hit and comb_hit in domains:
        return comb_hit, domains[comb_hit]
    if "异能" in combined:
        return "modern_urban_campus", domains["modern_urban_campus"]
    return "modern_folklore", domains["modern_folklore"]


def build_tone_and_payoff_contract(
    flavor_ids: list[str] | None,
    raw_text: str,
    opening_curve: str = "",
) -> str:
    """根据爽感配方、原文关键词与开篇曲线，生成精炼的防虐主与场景收敛合同。"""
    fset = set(flavor_ids or [])
    txt = _strip_negated_clauses(raw_text or "")
    light_or_payoff = bool(
        fset & {"misunderstanding_comedy", "info_gap_counterattack", "hidden_master_reveal", "rule_bug_underdog", "broke_duo_adventure"}
    ) or any(w in txt for w in ("轻喜", "迪化", "搞笑", "扮猪吃老虎", "恶霸", "打脸", "逆袭", "校花", "爽"))
    lines = [
        "【叙事与场景预算合同】：",
        "1. 单章场景收敛：每章最多 1～2 个场景地点，主冲突现场占 ≥ 65% 篇幅，严禁走马灯切场；",
        "2. 身份本土化与单一觉醒因果：严禁硬焊违和兼职/无关题材器物，严禁获得能力前先触发副作用；",
        "3. 信息与钩子克制：每章规则演示至多 1～2 处（忌反复测试像教程），章末悬念至多 1～2 个且有因果关联，除非用户要求系统文否则禁塞伪系统面板；",
    ]
    if light_or_payoff:
        if opening_curve == "NOVICE_AWAKENING_GROWTH":
            lines.append(
                "4. 轻喜成长与禁虐主：严禁永久致残/删亲人遗留语音等虐主苦情代价；第 1 章专心演透失控社死与盲人摸象（严禁一节课速通或强行第 1 章熟练反杀），第 2 章必须完整兑现有趣升级法与首次歪打正着反杀/迪化名场面！"
            )
        else:
            lines.append(
                "4. 轻喜爽感与禁虐主：严禁永久致残、面部瘫痪或删亲人遗留语音等虐主苦情代价（代价须战术型、可逆或带反差喜剧感）；第 1～2 章必须完整兑现至少 1 次痛快的当众反杀/迪化或实在翻盘，严禁拖到第 4 章！"
            )
    return "\n".join(lines)


def infer_engine_dna(
    bible_or_hint: dict[str, Any] | str | None,
    genre_id: str = "",
    flavor_ids: list[str] | None = None,
) -> str:
    doc = load_engine_playbooks_doc()
    engines = doc.get("engines") or {}
    fset = set(flavor_ids or [])
    if isinstance(bible_or_hint, dict):
        explicit = str(bible_or_hint.get("engine_dna") or "").strip()
        if explicit in engines:
            return explicit
        hint_text = f"{bible_or_hint.get('genre_and_tone', '')} {bible_or_hint.get('logline', '')}"
    else:
        explicit = str(bible_or_hint or "").strip()
        if explicit in engines:
            return explicit
        hint_text = explicit

    hint_text = _strip_negated_clauses(hint_text)
    is_slice_biz = any(w in hint_text for w in ("市井", "开店", "经营", "渔具", "试睡", "凶宅", "掌柜", "铺子", "货栈"))
    is_comedy_mis = (
        "misunderstanding_comedy" in fset
        or any(w in hint_text for w in ("迪化", "错位", "扮猪吃老虎", "真话", "说真话"))
        or (any(w in hint_text for w in ("轻喜", "搞笑", "社死")) and any(w in hint_text for w in ("校园", "异能", "觉醒", "升级", "校花", "超能力")))
    )
    if is_comedy_mis and not is_slice_biz and "COMEDY_MISUNDERSTANDING_GROWTH" in engines:
        return "COMEDY_MISUNDERSTANDING_GROWTH"
    if is_slice_biz and "SLICE_COMEDY_RULE" in engines:
        return "SLICE_COMEDY_RULE"

    mapped = (doc.get("genre_to_default_engine") or {}).get(genre_id)
    if mapped in engines:
        return mapped
    if any(w in hint_text for w in ("怪谈", "诡秘", "刑侦", "推演", "惊悚", "悬疑")):
        return "MYSTERY_RULE_HORROR"
    if any(w in hint_text for w in ("轻喜", "日常", "搞笑")):
        return "SLICE_COMEDY_RULE"
    if any(w in hint_text for w in ("豪门", "宅斗", "权谋", "逆袭", "复仇", "职场")):
        return "EMOTION_COUNTERATTACK"
    return "SPECTACLE_ACTION"


def infer_opening_curve(
    bible_or_hint: dict[str, Any] | str | None,
    flavor_ids: list[str] | None = None,
    engine_dna: str = "",
) -> str:
    doc = load_engine_playbooks_doc()
    curves = doc.get("opening_curves") or {}
    if isinstance(bible_or_hint, dict):
        explicit = str(bible_or_hint.get("opening_curve") or "").strip()
        if explicit in curves:
            return explicit
        txt = f"{bible_or_hint.get('genre_and_tone', '')} {bible_or_hint.get('logline', '')} {bible_or_hint.get('core_ability_and_upgrade_anchor', '')}"
        dna = engine_dna or str(bible_or_hint.get("engine_dna") or "")
    else:
        txt = str(bible_or_hint or "")
        dna = engine_dna

    txt = _strip_negated_clauses(txt)
    fset = set(flavor_ids or [])
    if dna in ("MYSTERY_RULE_HORROR", "SPECTACLE_ACTION", "EMOTION_COUNTERATTACK"):
        return "VETERAN_DIRECT_ACTION"
    if any(w in txt for w in ("开店", "渔具", "铺子", "掌柜", "经营", "继承", "货栈", "摊子")):
        return "SLICE_MANAGEMENT"
    if dna == "COMEDY_MISUNDERSTANDING_GROWTH" or (
        ("misunderstanding_comedy" in fset or any(w in txt for w in ("轻喜", "搞笑", "迪化", "扮猪吃老虎", "校园")))
        and any(w in txt for w in ("觉醒", "初阶", "1级", "一级", "升级", "异能", "超能力", "菜鸟", "新手", "变强", "真话"))
    ):
        return "NOVICE_AWAKENING_GROWTH"
    if dna == "SLICE_COMEDY_RULE" or any(w in txt for w in ("试睡", "凶宅", "老家具", "轻喜", "吐槽")):
        return "SLICE_COMEDY_DISCOVERY"
    return "VETERAN_DIRECT_ACTION"


def get_engine_playbook(engine_dna: str) -> dict[str, str]:
    engines = load_engine_playbooks_doc().get("engines") or {}
    return dict(engines.get(engine_dna) or engines["SPECTACLE_ACTION"])


def get_opening_curve(curve_id: str) -> dict[str, str]:
    curves = load_engine_playbooks_doc().get("opening_curves") or {}
    return dict(curves.get(curve_id) or curves["VETERAN_DIRECT_ACTION"])


def sanitize_spoiler_term_list(raw_terms: Any, active_char_names: set[str]) -> list[str]:
    if not isinstance(raw_terms, list):
        return []
    cleaned: list[str] = []
    for item in raw_terms:
        t = str(item or "").strip()
        if not (2 <= len(t) <= 10):
            continue
        if SENTENCE_PUNCT_RE.search(t):
            continue
        if any(nm and (t == nm or nm in t or t in nm) for nm in active_char_names):
            continue
        if t not in cleaned:
            cleaned.append(t)
    return cleaned


def sanitize_bible_spoilers(bible: dict[str, Any], max_chapter_in_batch: int) -> dict[str, Any]:
    """清洗剧透词与首章禁抛词：仅留 2~10 字纯字面词，剔除 `first_appear_ch <= max_chapter_in_batch` 的角色名。"""
    if not isinstance(bible, dict):
        return bible
    active_names: set[str] = set()
    ch1_names: set[str] = set()
    for ch in bible.get("characters") or []:
        if not isinstance(ch, dict):
            continue
        nm = str(ch.get("name") or "").strip()
        try:
            first_ch = int(ch.get("first_appear_ch", 1))
        except (TypeError, ValueError):
            first_ch = 1
        names_here = [nm] + [str(a).strip() for a in (ch.get("aliases") or []) if str(a).strip()]
        if first_ch <= max_chapter_in_batch:
            active_names.update(n for n in names_here if len(n) >= 2)
        if first_ch <= 1:
            ch1_names.update(n for n in names_here if len(n) >= 2)

    bible["forbidden_premature_spoilers"] = sanitize_spoiler_term_list(
        bible.get("forbidden_premature_spoilers"), active_names
    )
    bible["ch1_opening_forbidden_terms"] = sanitize_spoiler_term_list(
        bible.get("ch1_opening_forbidden_terms"), ch1_names
    )
    return bible


def check_slot_quality_warnings(reasoning_spec: str, prose_spec: str) -> list[str]:
    keywords = {k.lower() for k in (load_linter_rules_doc().get("light_model_keywords") or [])}
    warnings: list[str] = []
    for slot_label, spec in (("总编推理槽 (REASONING)", reasoning_spec), ("小说主笔槽 (PROSE)", prose_spec)):
        primary = (spec or "").split(",")[0].strip().lower()
        model_part = primary.split(":", 1)[1] if ":" in primary else primary
        tokens = {tok for tok in re.split(r"[^a-z0-9]+", model_part) if tok}
        if tokens and (tokens & keywords):
            warnings.append(
                f"{slot_label} 当前首选模型为轻量模型 `{primary}`，会显著拉低反制式反转与活人文笔上限；建议仅将 Flash/Lite 用于高速提取槽 (FAST)，主笔与总编使用旗舰模型。"
            )
    return warnings
