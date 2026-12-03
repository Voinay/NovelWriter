"""
rolling.py
v3.1 连载滚动续写（`continue`）× 中途大改向混搭（`pivot`）统一引擎：
1. 自动扫描近期章节提取【硬承接状态账本 + 已用包袱黑名单】（`fast` 槽）；
2. 单章防剧透隔离（仅传入 `first_appear_ch <= k` 角色、单章细纲、硬账本与上一章末尾 1600 字，绝不整包倾倒未来细纲）；
3. 规划 9 槽反制式细纲 → 主笔执笔 → 静态机检 + Flash 穿帮扫描 → 单次合并手术刀精修 → Decision 四维盲读门控。
"""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any

from novel_writer.auditor import (
    audit_continuity_flash,
    evaluate_chapter_v31,
    normalize_cn_quotes,
    scan_readability,
    strip_chapter_heading,
    summarize_scan_for_eval,
    surgical_polish_and_recheck_v31,
)
from novel_writer.intent_compiler import compile_user_intent
from novel_writer.llm import LLMClient
from novel_writer.storage import (
    atomic_write_json,
    atomic_write_text,
    clean_chapter_title,
    list_chapter_numbers,
    read_json,
    rebuild_manuscripts,
)
from novel_writer.studio import (
    backfill_legacy_bible_slots,
    build_lean_prose_sys,
    rank_candidate_v31,
    resolve_target_chapter_words,
)
from novel_writer.writing_rules import (
    get_engine_playbook,
    get_opening_curve,
    infer_engine_dna,
    infer_opening_curve,
    sanitize_bible_spoilers,
)


def extract_rolling_ledger(
    client: LLMClient,
    proj_dir: Path,
    prior_end_ch: int,
    force: bool = False,
) -> dict[str, Any]:
    ledger_path = proj_dir / "state" / f"rolling_ledger_after_ch{prior_end_ch:03d}.json"
    legacy_path = proj_dir / f"rolling_ledger_after_ch{prior_end_ch:03d}.json"
    if not force:
        if ledger_path.exists():
            return read_json(ledger_path)
        if legacy_path.exists():
            data = read_json(legacy_path)
            atomic_write_json(ledger_path, data)
            return data

    window_start = max(1, prior_end_ch - 5)
    ch_texts = []
    for i in range(window_start, prior_end_ch + 1):
        p = proj_dir / "chapters" / f"ch_{i:03d}.md"
        if p.exists():
            ch_texts.append(f"=== 第{i}章全文 ===\n{p.read_text(encoding='utf-8')}")
    joined = "\n\n".join(ch_texts)

    sys_prompt = (
        "你是极其严谨的连载小说档案管理员（Archivist）。请通读已写完的章节正文，提取精确的《连载承接账本》JSON Object：\n"
        "1. `exact_last_ending_moment`：最后一章结尾定格的具体时间、地点、在场人物动作与未解悬念（下一章第1段必须无缝接上！）；\n"
        "2. `hard_continuity_facts`：当前主角与配角的身体损耗、已介绍姓名清单、现金与债务数字、关键物品具体位置、限制规则；\n"
        "3. `character_voice_anchors`：每位已出场角色的说话癖好、口头禅与互动化学反应（防续写 OOC）；\n"
        "4. `used_gags_and_plots_blacklist`：前文已经用过的具体搞笑包袱、微动作或桥段清单（后续章节严禁炒冷饭重复使用！）。\n"
        "严格输出 JSON Object：\n"
        "{\n"
        '  "exact_last_ending_moment": str,\n'
        '  "hard_continuity_facts": list[str],\n'
        '  "character_voice_anchors": [{"name": str, "voice_and_habit": str}],\n'
        '  "used_gags_and_plots_blacklist": list[str]\n'
        "}"
    )
    ledger = client.call_json("fast", f"extract_ledger_ch{prior_end_ch}", sys_prompt, joined)
    atomic_write_json(ledger_path, ledger)
    return ledger


def _build_prior_context_for_compiler(old_bible: dict[str, Any], ledger: dict[str, Any]) -> str:
    compact = {
        "series_title": old_bible.get("series_title"),
        "engine_dna": old_bible.get("engine_dna"),
        "genre_and_tone": old_bible.get("genre_and_tone"),
        "show_dont_tell_rules": [r.get("rule_name") for r in (old_bible.get("show_dont_tell_playbook") or [])],
    }
    return (
        f"【原书基调与核心规则】：\n{json.dumps(compact, ensure_ascii=False, indent=2)}\n\n"
        f"【精确承接账本与禁重复包袱黑名单】：\n{json.dumps(ledger, ensure_ascii=False, indent=2)}"
    )


def plan_next_batch(
    client: LLMClient,
    proj_dir: Path,
    mode: str,
    ledger: dict[str, Any],
    start_ch: int,
    num_new_chapters: int,
    compiled_instruction: str = "",
    force: bool = False,
) -> dict[str, Any]:
    end_ch = start_ch + num_new_chapters - 1
    plan_file = proj_dir / f"batch_plan_ch{start_ch:02d}_to_{end_ch:02d}_{mode}.json"
    old_bible = read_json(proj_dir / "story_bible.json")
    dna = infer_engine_dna(old_bible)
    playbook = get_engine_playbook(dna)

    if not force and plan_file.exists():
        loaded = read_json(plan_file)
        if isinstance(loaded, dict) and loaded.get("chapters_plan"):
            return sanitize_bible_spoilers(loaded, end_ch)

    mode_header = (
        f"你是白金级连载网文总编剧（v3.1 反制式架构师 · {dna}）。请在忠实承接前文硬账本与结尾悬念的前提下，规划第 {start_ch} 至第 {end_ch} 章细纲：\n"
        if mode == "continue"
        else f"你是擅长【中途神转折改向 + 混搭无限流】的鬼才总编剧（{dna}）！请基于《总编剧戏剧执行单》规划第 {start_ch} 至第 {end_ch} 章改向混搭细纲：\n"
    )
    sys_prompt = (
        f"{mode_header}{playbook['anti_formula_rules']}\n\n"
        "严格输出单个顶层 JSON Object（必须以 `{` 开头）：\n"
        "{\n"
        '  "series_title": str,\n'
        f'  "engine_dna": "{dna}",\n'
        '  "genre_and_tone": str,\n'
        '  "narrative_voice_guide": str,\n'
        '  "forbidden_premature_spoilers": list[str],\n'
        '  "show_dont_tell_playbook": [{"rule_name": str, "forbid_wiki_tell": str, "must_act_out_as": str}],\n'
        '  "characters": [{"name": str, "first_appear_ch": int, "name_introduced_how": str, "role": str, "vivid_traits": str, "speech_style": str}],\n'
        '  "chapters_plan": [{\n'
        '     "chapter_num": int,\n'
        '     "title": str,\n'
        '     "opening_300_hook": str,\n'
        '     "obvious_cliche_blacklisted": str,\n'
        '     "chekhov_setups": [str],\n'
        '     "scene_1_setup": str,\n'
        '     "unexpected_complication": str,\n'
        '     "asymmetric_payoff_and_cost": str,\n'
        '     "information_withheld": str,\n'
        '     "chapter_end_strong_hook": str\n'
        "  }]\n"
        "}"
    )

    bible_summary = {
        "series_title": old_bible.get("series_title"),
        "engine_dna": dna,
        "genre_and_tone": old_bible.get("genre_and_tone"),
        "narrative_voice_guide": old_bible.get("narrative_voice_guide"),
        "logline": old_bible.get("logline"),
        "open_loops_plan": old_bible.get("open_loops_plan", []),
        "characters": old_bible.get("characters", []),
    }
    user_p = (
        f"【本轮指令 / 总编剧戏剧执行单】：\n{compiled_instruction or '（顺接上一章悬念自然推进，升级机制博弈与反差钩子）'}\n\n"
        f"【作品核心设定摘要】：\n{json.dumps(bible_summary, ensure_ascii=False, indent=2)}\n\n"
        f"【精确承接账本与禁重复包袱单】：\n{json.dumps(ledger, ensure_ascii=False, indent=2)}\n\n"
        f"请规划第 {start_ch}~{end_ch} 章 v3.1 细纲 JSON Object："
    )
    raw_plan = client.call_json("reasoning", f"plan_{mode}_ch{start_ch}_{end_ch}", sys_prompt, user_p, temperature=0.7, max_tokens=6000)
    if isinstance(raw_plan, list):
        batch_plan = {
            "series_title": old_bible.get("series_title", proj_dir.name),
            "engine_dna": dna,
            "genre_and_tone": old_bible.get("genre_and_tone", ""),
            "narrative_voice_guide": old_bible.get("narrative_voice_guide", ""),
            "forbidden_premature_spoilers": old_bible.get("forbidden_premature_spoilers", []),
            "show_dont_tell_playbook": old_bible.get("show_dont_tell_playbook", []),
            "characters": old_bible.get("characters", []),
            "chapters_plan": raw_plan,
        }
    else:
        batch_plan = raw_plan

    batch_plan = backfill_legacy_bible_slots(batch_plan, dna, len(batch_plan.get("chapters_plan") or []))
    batch_plan = sanitize_bible_spoilers(batch_plan, end_ch)
    atomic_write_json(plan_file, batch_plan)
    return batch_plan


def run_rolling_batch(
    client: LLMClient,
    proj_dir: Path,
    mode: str,
    num_new_chapters: int = 3,
    user_brief: str = "",
    start_chapter: int | None = None,
) -> dict[str, Any]:
    existing_nums = list_chapter_numbers(proj_dir)
    if not existing_nums:
        raise ValueError(f"项目 {proj_dir.name} 尚无已写章节，请先使用 express 或 premise 开写前 1~3 章。")

    start_ch = start_chapter or (existing_nums[-1] + 1)
    prior_end = start_ch - 1
    end_ch = start_ch + num_new_chapters - 1

    ledger = extract_rolling_ledger(client, proj_dir, prior_end_ch=prior_end)
    old_bible = read_json(proj_dir / "story_bible.json")

    ic_res = None
    compiled_instruction = user_brief.strip()
    if compiled_instruction:
        prior_ctx = _build_prior_context_for_compiler(old_bible, ledger)
        ic_res = compile_user_intent(
            client,
            proj_dir,
            compiled_instruction,
            prior_context=prior_ctx,
            num_chapters=num_new_chapters,
            tag=f"{mode}_ch{start_ch:02d}_{end_ch:02d}",
        )
        compiled_instruction = ic_res["final_execution_text"]

    batch_plan = plan_next_batch(
        client,
        proj_dir,
        mode=mode,
        ledger=ledger,
        start_ch=start_ch,
        num_new_chapters=num_new_chapters,
        compiled_instruction=compiled_instruction,
    )
    dna = infer_engine_dna(batch_plan)
    curve_id = infer_opening_curve(batch_plan, engine_dna=dna)
    playbook = get_engine_playbook(dna)
    curve = get_opening_curve(curve_id)
    target_words = resolve_target_chapter_words(proj_dir, default=2800)

    ch_dir = proj_dir / "chapters"
    prev_text = (ch_dir / f"ch_{prior_end:03d}.md").read_text(encoding="utf-8")

    prose_sys = build_lean_prose_sys(
        batch_plan,
        playbook,
        curve,
        target_words=target_words,
        extra_blacklist=json.dumps(ledger.get("used_gags_and_plots_blacklist") or [], ensure_ascii=False),
    )

    plans = (batch_plan.get("chapters_plan") or [])[:num_new_chapters]
    prior_summary_str = json.dumps(ledger, ensure_ascii=False, indent=2)
    written: list[dict[str, Any]] = []

    for idx, cp in enumerate(plans):
        k = start_ch + idx
        title = clean_chapter_title(str(cp.get("title", f"第{k}章")))
        cp["title"] = title
        cp["chapter_num"] = k
        ch_file = ch_dir / f"ch_{k:03d}.md"
        eval_file = ch_dir / f"ch_{k:03d}_eval.json"

        visible_chars = [c for c in (batch_plan.get("characters") or []) if int(c.get("first_appear_ch", 1)) <= k]
        next_cp = plans[idx + 1] if idx + 1 < len(plans) else None
        end_hk = cp.get("chapter_end_strong_hook") or cp.get("chapter_end_hook") or "章末悬念"
        bound_note = (
            f"【断章红线】写到「{end_hk}」立刻收刀！下一章才写《{next_cp.get('title')}》，严禁抢跑！"
            if next_cp
            else f"【本轮收尾强钩】精准停在「{end_hk}」！"
        )

        user_p = (
            f"【前文连载硬账本（严禁吃书！）】：\n{prior_summary_str}\n\n"
            f"【截至第 {k} 章已出场人物档案】：\n{json.dumps(visible_chars, ensure_ascii=False, indent=2)}\n\n"
            f"【只演不讲转化规则】：\n{json.dumps(batch_plan.get('show_dont_tell_playbook'), ensure_ascii=False, indent=2)}\n\n"
            f"【上一章（第 {k - 1} 章）结尾原文（严丝合缝顺接！）】：\n{prev_text[-1600:]}\n\n"
            f"【第 {k} 章《{title}》v3.1 实时场景细纲】：\n{json.dumps(cp, ensure_ascii=False, indent=2)}\n\n"
            f"{bound_note}\n"
            f"请直接撰写第 {k} 章纯小说正文（2,700 ~ 3,300 字，使用中文弯引号“”，不加标题）："
        )

        best_txt = ""
        best_scan: dict[str, Any] = {}
        best_cont: dict[str, Any] = {}
        best_dec: dict[str, Any] = {}

        for attempt in range(2):
            tag = f"{mode}_ch{k:02d}_r{attempt}"
            if attempt == 0:
                raw = client.call_text("prose", tag, prose_sys, user_p, max_tokens=6500)
            else:
                retry_p = (
                    f"{user_p}\n\n"
                    f"【主编盲读与连续性打回意见（上一版得分：{json.dumps(best_dec, ensure_ascii=False)}；"
                    f"残留问题：{json.dumps({'scan': summarize_scan_for_eval(best_scan), 'bugs': best_cont.get('high_bugs', [])}, ensure_ascii=False)}）】：\n"
                    "- 请彻底铺开实时戏剧动作与人物鲜活声音，清零穿帮硬伤与微动作复读！\n"
                    f"上一版草稿：\n{best_txt}"
                )
                raw = client.call_text("prose", tag, prose_sys, retry_p, max_tokens=6500)

            cand_txt = normalize_cn_quotes(strip_chapter_heading(raw))
            cand_scan = scan_readability(cand_txt, batch_plan, is_chapter_1=False, target_words=target_words)
            cand_cont = audit_continuity_flash(
                client, f"{mode}_flash_ch{k:02d}_r{attempt}", k, cand_txt, prior_summary_str, prev_text, bible=batch_plan
            )
            cand_txt, cand_scan, cand_cont = surgical_polish_and_recheck_v31(
                client,
                f"{mode}_fix_ch{k:02d}_r{attempt}",
                k,
                cand_txt,
                cand_scan,
                cand_cont,
                batch_plan,
                prior_summary_str,
                prev_text,
                cp=cp,
                target_words=target_words,
            )
            cand_dec = evaluate_chapter_v31(
                client, f"{mode}_eval_ch{k:02d}_r{attempt}", k, playbook["label"], cand_txt, opening_curve=curve_id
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
        prev_text = best_txt
        written.append({"chapter_num": k, "title": title, "chapter_path": str(ch_file), "eval": ev_out})

    label = "续写" if mode == "continue" else "中途改编混搭"
    manuscripts = rebuild_manuscripts(proj_dir, batch_start=start_ch, batch_end=end_ch, batch_label=label)
    return {
        "mode": mode,
        "series_title": batch_plan.get("series_title", proj_dir.name),
        "engine_dna": dna,
        "start_chapter": start_ch,
        "end_chapter": end_ch,
        "intent_compile_used": ic_res is not None,
        "chapters": written,
        "manuscripts": manuscripts,
    }
