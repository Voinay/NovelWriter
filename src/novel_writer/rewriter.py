"""
rewriter.py
v3.2 章节推翻重写、连带重编（含下游状态同步刷新）、历史版本快照恢复与穿帮一键定点修复引擎（与 Rust 桌面端完全对齐）。
"""

from __future__ import annotations

import json
import time
from datetime import datetime, timezone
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
from novel_writer.llm import LLMClient
from novel_writer.rolling import extract_rolling_ledger, plan_next_batch
from novel_writer.storage import (
    atomic_write_json,
    atomic_write_text,
    clean_chapter_title,
    list_chapter_numbers,
    read_json,
    rebuild_manuscripts,
)
from novel_writer.studio import (
    _extract_mini_continuity,
    backfill_legacy_bible_slots,
    build_lean_prose_sys,
    compile_pilot_bible,
    rank_candidate_v31,
    resolve_target_chapter_words,
    write_pilot_chapters,
)
from novel_writer.writing_rules import (
    get_engine_playbook,
    get_opening_curve,
    infer_engine_dna,
    infer_opening_curve,
    sanitize_bible_spoilers,
)


def _clear_stale_downstream_state(proj_dir: Path, from_chapter: int) -> None:
    """重写后清理过期的摘要与滚动账本，防止续写读到旧版本幽灵状态。"""
    state_dir = proj_dir / "state"
    if not state_dir.is_dir():
        return
    if from_chapter <= 1:
        (state_dir / "chapter_summaries.json").unlink(missing_ok=True)
    for p in state_dir.glob("rolling_ledger_after_ch*.json"):
        p.unlink(missing_ok=True)
    for p in proj_dir.glob("rolling_ledger_after_ch*.json"):
        p.unlink(missing_ok=True)


def _sync_project_meta_after_rewrite(proj_dir: Path, series_title: str, chapter_count: int) -> None:
    meta_path = proj_dir / "project.json"
    if not meta_path.is_file():
        return
    try:
        meta = read_json(meta_path)
        if isinstance(meta, dict):
            if series_title.strip():
                meta["series_title"] = series_title.strip()
            meta["chapter_count"] = chapter_count
            meta["updated_at"] = datetime.now(timezone.utc).isoformat()
            atomic_write_json(meta_path, meta)
    except Exception:
        pass


def backup_chapter_snapshot(proj_dir: Path, ch_num: int) -> str | None:
    """将指定章节当前正文备份到 `chapters/history/`，每章最多保留最近 5 版。"""
    src = proj_dir / "chapters" / f"ch_{ch_num:03d}.md"
    if not src.is_file():
        return None
    text = src.read_text(encoding="utf-8")
    if not text.strip():
        return None
    hist_dir = proj_dir / "chapters" / "history"
    hist_dir.mkdir(parents=True, exist_ok=True)
    name = f"ch_{ch_num:03d}_{int(time.time() * 1000)}.md"
    atomic_write_text(hist_dir / name, text)
    prefix = f"ch_{ch_num:03d}_"
    existing = sorted(p.name for p in hist_dir.iterdir() if p.is_file() and p.name.startswith(prefix) and p.name.endswith(".md"))
    while len(existing) > 5:
        oldest = existing.pop(0)
        (hist_dir / oldest).unlink(missing_ok=True)
    return name


def list_chapter_revisions(proj_dir: Path, ch_num: int) -> list[dict[str, Any]]:
    hist_dir = proj_dir / "chapters" / "history"
    if not hist_dir.is_dir():
        return []
    prefix = f"ch_{ch_num:03d}_"
    out: list[dict[str, Any]] = []
    for p in hist_dir.iterdir():
        if not (p.is_file() and p.name.startswith(prefix) and p.name.endswith(".md")):
            continue
        ts_raw = p.name[len(prefix) : -3]
        ts = int(ts_raw) if ts_raw.isdigit() else 0
        txt = p.read_text(encoding="utf-8")
        out.append(
            {
                "file_name": p.name,
                "created_at_ts": ts,
                "char_count": len("".join(txt.split())),
                "preview": txt.strip()[:60],
            }
        )
    out.sort(key=lambda x: x["created_at_ts"], reverse=True)
    return out


def restore_chapter_revision(proj_dir: Path, ch_num: int, file_name: str) -> dict[str, Any]:
    prefix = f"ch_{ch_num:03d}_"
    if (
        not file_name.startswith(prefix)
        or not file_name.endswith(".md")
        or "/" in file_name
        or "\\" in file_name
        or ".." in file_name
    ):
        raise ValueError("非法的历史快照文件名")
    snap = proj_dir / "chapters" / "history" / file_name
    if not snap.is_file():
        raise FileNotFoundError(f"找不到历史快照：{file_name}")
    restored = snap.read_text(encoding="utf-8")
    backup_chapter_snapshot(proj_dir, ch_num)
    atomic_write_text(proj_dir / "chapters" / f"ch_{ch_num:03d}.md", restored)
    manuscripts = rebuild_manuscripts(proj_dir)
    return {"chapter_num": ch_num, "restored_from": file_name, "manuscripts": manuscripts}


def _rewrite_one_chapter(
    client: LLMClient,
    proj_dir: Path,
    bible: dict[str, Any],
    cp: dict[str, Any],
    ch_num: int,
    prior_tail: str,
    prior_summary: str,
    next_title: str | None,
    next_opening_anchor: str = "",
) -> tuple[str, dict[str, Any]]:
    dna = infer_engine_dna(bible)
    curve_id = infer_opening_curve(bible, engine_dna=dna)
    playbook = get_engine_playbook(dna)
    curve = get_opening_curve(curve_id)
    target_words = resolve_target_chapter_words(proj_dir, default=2800)
    anchor = str(bible.get("core_ability_and_upgrade_anchor") or bible.get("logline") or "")

    title = clean_chapter_title(str(cp.get("title", f"第{ch_num}章")))
    cp["title"] = title
    visible_chars = [c for c in (bible.get("characters") or []) if int(c.get("first_appear_ch", 1)) <= ch_num]
    active_loops = [lp for lp in (bible.get("open_loops_plan") or []) if int(lp.get("plant_in_ch", 1)) <= ch_num]
    end_hk = cp.get("chapter_end_strong_hook") or cp.get("chapter_end_hook") or "章末悬念"
    anchor_block = (
        f"\n【下一章既定开头（重写收尾务必自然对接，严禁矛盾）】：\n{next_opening_anchor}"
        if next_opening_anchor.strip()
        else ""
    )
    bound_note = (
        f"【断章红线】写到「{end_hk}」立刻收刀！下一章才写《{next_title}》，严禁抢跑！{anchor_block}"
        if next_title
        else f"【收尾强钩】精准刹在「{end_hk}」！{anchor_block}"
    )

    prose_sys = build_lean_prose_sys(bible, playbook, curve, target_words=target_words)
    user_p = (
        (f"【本书核心能力与升级锚点】：{anchor}\n\n" if anchor else "")
        + f"【截至第 {ch_num} 章已出场人物档案】：\n{json.dumps(visible_chars, ensure_ascii=False, indent=2)}\n\n"
        f"【只演不讲转化手册】：\n{json.dumps(bible.get('show_dont_tell_playbook'), ensure_ascii=False, indent=2)}\n\n"
        f"【跨章盲盒】：\n{json.dumps(active_loops, ensure_ascii=False, indent=2)}\n\n"
        + (f"【前文各章结构化硬事实累积卡】：\n{prior_summary}\n\n" if prior_summary else "")
        + f"【上一章末尾衔接】：\n{prior_tail[-1500:] if prior_tail else '（全书第1章开篇：按 opening_300_hook 直接进戏！）'}\n\n"
        f"【第 {ch_num} 章《{title}》细纲】：\n{json.dumps(cp, ensure_ascii=False, indent=2)}\n\n"
        f"{bound_note}\n请直接撰写第 {ch_num} 章全新纯正文（约 {target_words} 字，不加标题）："
    )

    best_txt, best_scan, best_cont, best_dec = "", {}, {}, {}
    for attempt in range(2):
        tag = f"rw_ch{ch_num:02d}_r{attempt}"
        if attempt == 0:
            raw = client.call_text("prose", tag, prose_sys, user_p, max_tokens=6200)
        else:
            retry_p = (
                f"{user_p}\n\n【主编盲读与穿帮打回反馈（上版评分：{json.dumps(best_dec, ensure_ascii=False)}；"
                f"必须清零的残留穿帮：{json.dumps(best_cont.get('high_bugs', []), ensure_ascii=False)}）】：\n"
                "最高准则：若残留穿帮指出细纲局部细节与前文规则断言/时间线/合同算术冲突，以彻底清零穿帮和逻辑自洽为最高优先级！"
            )
            raw = client.call_text("prose", tag, prose_sys, retry_p, max_tokens=6200)
        cand_txt = normalize_cn_quotes(strip_chapter_heading(raw))
        cand_scan = scan_readability(cand_txt, bible, is_chapter_1=(ch_num == 1), target_words=target_words)
        cand_cont = audit_continuity_flash(
            client, f"rw_flash_ch{ch_num:02d}_r{attempt}", ch_num, cand_txt, prior_summary, prior_tail, bible=bible
        )
        cand_txt, cand_scan, cand_cont = surgical_polish_and_recheck_v31(
            client,
            f"rw_fix_ch{ch_num:02d}_r{attempt}",
            ch_num,
            cand_txt,
            cand_scan,
            cand_cont,
            bible,
            prior_summary,
            prior_tail,
            cp=cp,
            target_words=target_words,
        )
        cand_dec = evaluate_chapter_v31(
            client, f"rw_eval_ch{ch_num:02d}_r{attempt}", ch_num, playbook["label"], cand_txt, opening_curve=curve_id
        )
        if not best_txt or rank_candidate_v31(cand_dec, cand_scan, cand_cont) >= rank_candidate_v31(best_dec, best_scan, best_cont):
            best_txt, best_scan, best_cont, best_dec = cand_txt, cand_scan, cand_cont, cand_dec
        if rank_candidate_v31(best_dec, best_scan, best_cont)[0] == 1:
            break

    ev_out = {
        "chapter_num": ch_num,
        "readability_scan": summarize_scan_for_eval(best_scan),
        "continuity_audit": best_cont,
        "decision": best_dec,
    }
    atomic_write_text(proj_dir / "chapters" / f"ch_{ch_num:03d}.md", best_txt + "\n")
    atomic_write_json(proj_dir / "chapters" / f"ch_{ch_num:03d}_eval.json", ev_out)
    return best_txt, ev_out


def rewrite_chapters(
    client: LLMClient,
    proj_dir: Path,
    from_chapter: int,
    brief: str = "",
    cascade: bool = False,
) -> dict[str, Any]:
    """推翻重写单章，或从 `from_chapter` 起连带重编重写至末章（自动备份原稿至 `chapters/history/` 并同步刷新下游状态）。"""
    existing = list_chapter_numbers(proj_dir)
    if not existing:
        raise ValueError("尚无已写章节可供重写")
    max_ch = existing[-1]
    if from_chapter < 1 or from_chapter > max_ch:
        raise ValueError(f"章节号必须在 1~{max_ch} 之间")

    end_ch = max_ch if cascade else from_chapter
    backups = {n: backup_chapter_snapshot(proj_dir, n) for n in range(from_chapter, end_ch + 1)}

    bible_path = proj_dir / "story_bible.json"
    bible = read_json(bible_path) if bible_path.is_file() else {}
    session_path = proj_dir / "premise_session.json"
    session = read_json(session_path) if session_path.is_file() else {}
    flavor_ids = list(session.get("flavor_ids") or [])

    if cascade and from_chapter == 1:
        hist_dir = proj_dir / "chapters" / "history"
        hist_dir.mkdir(parents=True, exist_ok=True)
        if bible:
            atomic_write_json(hist_dir / f"story_bible_{int(time.time() * 1000)}.json", bible)
        _clear_stale_downstream_state(proj_dir, from_chapter=1)
        raw_p = proj_dir / "raw_user_spark.txt"
        raw_in = proj_dir / "raw_input.txt"
        raw_spark = (
            raw_p.read_text(encoding="utf-8").strip()
            if raw_p.is_file()
            else (raw_in.read_text(encoding="utf-8").strip() if raw_in.is_file() else str(bible.get("logline") or ""))
        )
        combined = f"{raw_spark}\n\n【整本重写导演要求（务必彻底落实现实修正）】：\n{brief.strip()}" if brief.strip() else raw_spark
        # 整本重写时重新根据原创意 + 爽感配方识别 v3.2 引擎与曲线，避免沿用旧版误判的引擎
        new_bible = compile_pilot_bible(
            client, proj_dir, combined, num_chapters=max_ch, force=True, engine_dna="", flavor_ids=flavor_ids
        )
        # 保留用户在书架里改过的书名（若存在）
        old_title = str(bible.get("series_title") or "").strip()
        if old_title and not brief.strip():
            new_bible["series_title"] = old_title
            atomic_write_json(bible_path, new_bible)
        res = write_pilot_chapters(client, proj_dir, new_bible, num_chapters=max_ch)
        _sync_project_meta_after_rewrite(proj_dir, str(new_bible.get("series_title") or ""), max_ch)
        if max_ch >= 2:
            try:
                extract_rolling_ledger(client, proj_dir, prior_end_ch=max_ch, force=True)
            except Exception:
                pass
        res["backups"] = backups
        res["mode"] = "full_book_rewrite"
        return res

    base_ledger = ""
    prior_tail = ""
    if from_chapter > 1:
        ldg = extract_rolling_ledger(client, proj_dir, prior_end_ch=from_chapter - 1)
        base_ledger = json.dumps(ldg, ensure_ascii=False, indent=2)
        prev_file = proj_dir / "chapters" / f"ch_{from_chapter - 1:03d}.md"
        if prev_file.is_file():
            prior_tail = prev_file.read_text(encoding="utf-8")[-1500:]
        if cascade:
            batch = plan_next_batch(
                client,
                proj_dir,
                mode="pivot",
                ledger=ldg,
                start_ch=from_chapter,
                num_new_chapters=max_ch - from_chapter + 1,
                compiled_instruction=brief.strip(),
                force=True,
            )
            kept = [p for p in (bible.get("chapters_plan") or []) if int(p.get("chapter_num", 0)) < from_chapter]
            bible["chapters_plan"] = kept + list(batch.get("chapters_plan") or [])
            bible = backfill_legacy_bible_slots(bible, infer_engine_dna(bible), max_ch)
            bible = sanitize_bible_spoilers(bible, max_ch)
            atomic_write_json(bible_path, bible)

    _clear_stale_downstream_state(proj_dir, from_chapter=from_chapter)
    plans = list(bible.get("chapters_plan") or [])
    anchor = str(bible.get("core_ability_and_upgrade_anchor") or bible.get("logline") or "")
    mini_cards: list[dict[str, Any]] = []
    rewritten: list[dict[str, Any]] = []
    for ch_num in range(from_chapter, end_ch + 1):
        prior_summary = (
            base_ledger
            if not mini_cards
            else (
                f"{base_ledger}\n\n【近期各章结构化硬事实累积卡】：\n{json.dumps(mini_cards, ensure_ascii=False, indent=2)}"
                if base_ledger
                else json.dumps(mini_cards, ensure_ascii=False, indent=2)
            )
        )
        cp = next((dict(p) for p in plans if int(p.get("chapter_num", 0)) == ch_num), {"chapter_num": ch_num, "title": f"第{ch_num}章"})
        if brief.strip() and not cascade:
            cp["rewrite_director_brief"] = brief.strip()
        next_cp = next((p for p in plans if int(p.get("chapter_num", 0)) == ch_num + 1), None)
        next_title = str(next_cp.get("title")) if isinstance(next_cp, dict) and next_cp.get("title") else None
        next_anchor = ""
        if not cascade and ch_num < max_ch:
            nf = proj_dir / "chapters" / f"ch_{ch_num + 1:03d}.md"
            if nf.is_file():
                next_anchor = nf.read_text(encoding="utf-8").strip()[:550]
        txt, ev = _rewrite_one_chapter(client, proj_dir, bible, cp, ch_num, prior_tail, prior_summary, next_title, next_anchor)
        prior_tail = txt[-1500:]
        if ch_num < end_ch:
            mini_cards.append(_extract_mini_continuity(client, ch_num, txt, core_ability_anchor=anchor))
        rewritten.append({"chapter_num": ch_num, "title": cp["title"], "eval": ev})

    manuscripts = rebuild_manuscripts(proj_dir)
    _sync_project_meta_after_rewrite(proj_dir, str(bible.get("series_title") or ""), max_ch)
    return {
        "mode": "cascade_rewrite" if cascade else "single_chapter_rewrite",
        "from_chapter": from_chapter,
        "end_chapter": end_ch,
        "backups": backups,
        "chapters": rewritten,
        "manuscripts": manuscripts,
    }


def quick_fix_chapter_bugs(client: LLMClient, proj_dir: Path, ch_num: int) -> dict[str, Any]:
    """一键按 Flash 审计抓出的 `high_bugs` 清单对本章执行定点手术刀修复（自动备份原稿）。"""
    ch_path = proj_dir / "chapters" / f"ch_{ch_num:03d}.md"
    if not ch_path.is_file():
        raise FileNotFoundError(f"找不到第 {ch_num} 章正文")
    orig_txt = ch_path.read_text(encoding="utf-8")
    backup = backup_chapter_snapshot(proj_dir, ch_num)
    bible = read_json(proj_dir / "story_bible.json") if (proj_dir / "story_bible.json").is_file() else {}
    target_words = resolve_target_chapter_words(proj_dir, default=2800)
    dna = infer_engine_dna(bible)
    curve_id = infer_opening_curve(bible, engine_dna=dna)
    cp = next((p for p in (bible.get("chapters_plan") or []) if isinstance(p, dict) and int(p.get("chapter_num", 0)) == ch_num), {})

    prior_tail = ""
    prior_summary = ""
    if ch_num > 1:
        pf = proj_dir / "chapters" / f"ch_{ch_num - 1:03d}.md"
        if pf.is_file():
            prior_tail = pf.read_text(encoding="utf-8")[-1500:]
        ldg = extract_rolling_ledger(client, proj_dir, prior_end_ch=ch_num - 1)
        prior_summary = json.dumps(ldg, ensure_ascii=False, indent=2)

    scan0 = scan_readability(orig_txt, bible, is_chapter_1=(ch_num == 1), target_words=target_words)
    eval_path = proj_dir / "chapters" / f"ch_{ch_num:03d}_eval.json"
    cont0 = (read_json(eval_path).get("continuity_audit") if eval_path.is_file() else None) or {}
    if not cont0.get("has_high_bugs"):
        cont0 = audit_continuity_flash(client, f"qfix_audit_ch{ch_num:02d}", ch_num, orig_txt, prior_summary, prior_tail, bible=bible)
    fixed_txt, fixed_scan, fixed_cont = surgical_polish_and_recheck_v31(
        client,
        f"qfix_ch{ch_num:02d}",
        ch_num,
        orig_txt,
        scan0,
        cont0,
        bible,
        prior_summary,
        prior_tail,
        cp=cp,
        target_words=target_words,
    )
    playbook = get_engine_playbook(dna)
    dec = evaluate_chapter_v31(client, f"qfix_eval_ch{ch_num:02d}", ch_num, playbook["label"], fixed_txt, opening_curve=curve_id)
    ev_out = {
        "chapter_num": ch_num,
        "readability_scan": summarize_scan_for_eval(fixed_scan),
        "continuity_audit": fixed_cont,
        "decision": dec,
    }
    atomic_write_text(ch_path, fixed_txt + "\n")
    atomic_write_json(eval_path, ev_out)
    manuscripts = rebuild_manuscripts(proj_dir)
    return {"chapter_num": ch_num, "backup": backup, "eval": ev_out, "manuscripts": manuscripts}
