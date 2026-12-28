"""
cli.py
Agent-First × 人类友好的统一命令行入口（`nw`）：
- 支持 `--json`（在非 TTY 管道环境下自动默认输出纯净 JSON，报错亦返回结构化 JSON）；
- 支持 `nw schema [command]` 运行时自省所有命令参数与返回契约；
- 支持 `--dry-run` 预校验所有写操作；
- 支持 `--fields` 控制读命令返回体积（如 `nw status` / `nw audit`）；
- 所有资源 ID（project slug）与导出路径均经过输入硬化与工作区边界校验。
"""

from __future__ import annotations

import argparse
import json
import os
import sys
from pathlib import Path
from typing import Any

from rich.console import Console
from rich.panel import Panel
from rich.table import Table

from novel_writer import __version__
from novel_writer.audiobook import (
    check_ffmpeg_available,
    compile_audiobook_script,
    list_project_audiobooks,
    load_audio_config,
    render_audiobook,
    scan_bgm_library,
    validate_fish_model,
)
from novel_writer.auditor import scan_readability, summarize_scan_for_eval
from novel_writer.exceptions import InputValidationError, NovelWriterError
from novel_writer.exporter import compile_production_pack, export_ai_canvas_bundle
from novel_writer.greenlight import answer_question, diagnose_idea, run_express_flow
from novel_writer.llm import LLMClient
from novel_writer.premise_studio import (
    build_combined_premise_brief,
    check_reference_familiarity,
    run_logic_red_team,
    run_premise_studio_session,
)
from novel_writer.rewriter import (
    list_chapter_revisions,
    quick_fix_chapter_bugs,
    restore_chapter_revision,
    rewrite_chapters,
)
from novel_writer.rolling import run_rolling_batch
from novel_writer.studio import compile_pilot_bible, write_pilot_chapters
from novel_writer.writing_rules import check_slot_quality_warnings, get_flavor_menu
from novel_writer.storage import (
    DEFAULT_PROJECTS_DIR,
    ROOT_DIR,
    collect_chapter_titles,
    import_prototype_run,
    init_project_dir,
    list_chapter_numbers,
    read_json,
    resolve_project_dir,
    validate_project_slug,
    validate_safe_output_path,
)

console = Console(stderr=False)

CLI_SCHEMA: dict[str, Any] = {
    "cli": "nw",
    "version": __version__,
    "global_flags": {
        "--json": {"type": "boolean", "description": "强制输出机器可读 JSON（非 TTY 环境默认开启）"},
        "--projects-dir": {"type": "string", "description": "自定义项目根目录（默认 ./projects）"},
    },
    "commands": {
        "schema": {
            "description": "输出 CLI 命令与参数的 JSON Schema 供 Agent 运行时自省",
            "args": {"command": {"type": "string", "required": False}},
        },
        "premise": {
            "description": "v3.1 普通人 2×2 设定工坊：爽感菜单 + 零幻觉对标自检 + 四象限防坍塌 3 档设定卡 + 红队 5 毒刺排雷直通开篇",
            "args": {
                "project": {"type": "slug", "required": True},
                "--idea": {"type": "string", "required": False},
                "--idea-file": {"type": "path", "required": False},
                "--flavors": {"type": "csv_strings", "required": False},
                "--check-ref": {"type": "string", "required": False},
                "--domain": {"type": "string", "default": "modern_folklore"},
                "--refresh": {"type": "boolean", "default": False},
                "--select-tier": {"type": "string", "required": False},
                "--mix-note": {"type": "string", "required": False},
                "--chapters": {"type": "integer", "default": 0},
                "--dry-run": {"type": "boolean", "required": False},
            },
        },
        "diagnose": {
            "description": "方案2 Step 1：运行小说×AI短剧双轨立项体检与 Ep4-8 续航实测，输出首轮单题选择题",
            "args": {
                "project": {"type": "slug", "required": True},
                "--idea": {"type": "string", "required": False},
                "--idea-file": {"type": "path", "required": False},
                "--dry-run": {"type": "boolean", "required": False},
            },
        },
        "answer": {
            "description": "方案2 副按钮：回答当前轮单题选择题（A/B/C 或自定义文字），答完最后一题零停顿直出正文",
            "args": {
                "project": {"type": "slug", "required": True},
                "--choice": {"type": "string", "required": True},
                "--chapters": {"type": "integer", "default": 1},
                "--dry-run": {"type": "boolean", "required": False},
            },
        },
        "express": {
            "description": "方案2 主按钮：省心一键直出（经过 IntentCompiler + Decision 双门控 → Pilot Bible → 第1~N章正文）",
            "args": {
                "project": {"type": "slug", "required": True},
                "--idea": {"type": "string", "required": False},
                "--idea-file": {"type": "path", "required": False},
                "--chapters": {"type": "integer", "default": 3},
                "--from-session": {"type": "boolean", "default": False},
                "--dry-run": {"type": "boolean", "required": False},
            },
        },
        "continue": {
            "description": "常规滚动续写（自动提取前文硬账本 + 已用包袱黑名单，支持可选 --steer 口语微调）",
            "args": {
                "project": {"type": "slug", "required": True},
                "--chapters": {"type": "integer", "default": 3},
                "--steer": {"type": "string", "required": False},
                "--start-chapter": {"type": "integer", "required": False},
                "--dry-run": {"type": "boolean", "required": False},
            },
        },
        "rewrite": {
            "description": "v3.1.1 推翻重写单章 / 连带重编重写 / 一键消穿帮 / 查看与恢复历史快照（自动备份原稿）",
            "args": {
                "project": {"type": "slug", "required": True},
                "--chapter": {"type": "integer", "default": 1},
                "--brief": {"type": "string", "default": ""},
                "--cascade": {"type": "boolean", "default": False},
                "--fix-bugs": {"type": "boolean", "default": False},
                "--list-history": {"type": "boolean", "default": False},
                "--restore": {"type": "string", "default": ""},
                "--dry-run": {"type": "boolean", "required": False},
            },
        },
        "pivot": {
            "description": "中途大改向/混搭续写（自动过 IntentCompiler 0+5步咬合转译，零吃书并轨新设定）",
            "args": {
                "project": {"type": "slug", "required": True},
                "--brief": {"type": "string", "required": True},
                "--chapters": {"type": "integer", "default": 3},
                "--start-chapter": {"type": "integer", "required": False},
                "--dry-run": {"type": "boolean", "required": False},
            },
        },
        "audit": {
            "description": "零 Token 确定性可读性机检（说明书旁白、AI八股、首章500字抢跑、密集比喻、英文夹杂）",
            "args": {
                "project": {"type": "slug", "required": True},
                "--chapter": {"type": "integer", "required": False},
                "--fields": {"type": "string", "required": False},
            },
        },
        "status": {
            "description": "查看小说项目当前章节数、总字数、最新账本与导出路径",
            "args": {
                "project": {"type": "slug", "required": True},
                "--fields": {"type": "string", "required": False},
            },
        },
        "import-run": {
            "description": "将 prototype/runs/<run_name> 无损导入标准 projects/<slug> 目录",
            "args": {
                "run_name": {"type": "slug", "required": True},
                "--as": {"type": "slug", "required": False},
            },
        },
        "drama": {
            "description": "编译全套 AI-Canvas 前期制片资产（字节/MiniMax角色音色、4:5定妆/四视图场景/#808080道具、15秒多切分镜、Suno/MiniMax双方向BGM与角色音色演唱曲）",
            "args": {
                "project": {"type": "slug", "required": True},
                "--chapters": {"type": "csv_ints", "required": False},
                "--offline": {"type": "boolean", "default": False},
                "--pre-render-audio": {"type": "boolean", "default": False},
                "--native-project": {"type": "boolean", "default": False},
                "--dry-run": {"type": "boolean", "default": False},
            },
        },
        "export": {
            "description": "导出 AI Canvas v4 归档、资产包和明文目录，可另建 SQLite 直开工程",
            "args": {
                "project": {"type": "slug", "required": True},
                "--out": {"type": "path", "required": False},
                "--pre-render-audio": {"type": "boolean", "default": False},
                "--native-project": {"type": "boolean", "default": False},
            },
        },
        "audiobook": {
            "description": "v0.4 纯 .mp3 多角色有声读物工坊（Fish Audio / 豆包 Seed-TTS 3.0 双主力 + 去重呼吸母带 + 本地零成本 BGM + 可选盲听 QA）",
            "args": {
                "project": {"type": "slug", "required": True},
                "--chapter": {"type": "integer", "default": 1},
                "--provider": {"type": "enum(doubao|fish)", "default": "doubao"},
                "--fish-model": {"type": "string", "default": "s3-pro-free"},
                "--proxy": {"type": "string", "required": False},
                "--bgm": {"type": "string", "default": "auto"},
                "--target-sec": {"type": "integer", "default": 50},
                "--qa": {"type": "boolean", "default": False},
                "--script-only": {"type": "boolean", "default": False},
                "--recompile-script": {"type": "boolean", "default": False},
                "--list": {"type": "boolean", "default": False},
                "--dry-run": {"type": "boolean", "default": False},
            },
        },
    },
}


def _should_json(args: argparse.Namespace) -> bool:
    return bool(getattr(args, "json", False)) or (not sys.stdout.isatty())


def _apply_fields(payload: dict[str, Any], fields_csv: str | None) -> dict[str, Any]:
    if not fields_csv:
        return payload
    wanted = {f.strip() for f in fields_csv.split(",") if f.strip()}
    if not wanted:
        return payload
    return {k: v for k, v in payload.items() if k in wanted or k == "ok"}


def _emit(payload: dict[str, Any], as_json: bool, human_fn: Any = None) -> None:
    if as_json:
        print(json.dumps(payload, ensure_ascii=False, indent=2))
    elif human_fn is not None:
        human_fn(payload)
    else:
        print(json.dumps(payload, ensure_ascii=False, indent=2))


def _load_idea_text(args: argparse.Namespace) -> str:
    if getattr(args, "idea_file", None):
        p = Path(args.idea_file).expanduser().resolve()
        if not p.exists():
            raise InputValidationError(f"找不到输入文件：{p}")
        return p.read_text(encoding="utf-8").strip()
    if getattr(args, "idea", None):
        return str(args.idea).strip()
    return ""


def _collect_slot_warnings(args: argparse.Namespace) -> list[str]:
    r_spec = getattr(args, "reasoning_model", "") or os.getenv("SLOT_REASONING", "") or os.getenv("SLOT_REASONING_MODEL", "")
    p_spec = getattr(args, "prose_model", "") or os.getenv("SLOT_PROSE", "") or os.getenv("SLOT_PROSE_MODEL", "")
    return check_slot_quality_warnings(r_spec, p_spec)


def _build_client(proj_dir: Path, args: argparse.Namespace, quiet: bool) -> LLMClient:
    overrides: dict[str, str] = {}
    if getattr(args, "prose_model", ""):
        overrides["prose"] = args.prose_model
    if getattr(args, "reasoning_model", ""):
        overrides["reasoning"] = args.reasoning_model
    if getattr(args, "fast_model", ""):
        overrides["fast"] = args.fast_model
    for w in _collect_slot_warnings(args):
        if not quiet:
            console.print(f"[yellow]⚠ 质量提示：{w}[/yellow]")
    return LLMClient(log_dir=proj_dir / "logs", slot_overrides=overrides, quiet=quiet)


def _cmd_schema(args: argparse.Namespace, as_json: bool) -> dict[str, Any]:
    if args.command:
        cmd_info = CLI_SCHEMA["commands"].get(args.command)
        if not cmd_info:
            raise InputValidationError(f"未知子命令 '{args.command}'", {"available": list(CLI_SCHEMA["commands"].keys())})
        return {"ok": True, "command": args.command, "schema": cmd_info}
    return {"ok": True, **CLI_SCHEMA}


def _cmd_status(args: argparse.Namespace, projects_root: Path) -> dict[str, Any]:
    proj_dir = resolve_project_dir(args.project, projects_root=projects_root, must_exist=True)
    nums = list_chapter_numbers(proj_dir)
    titles = collect_chapter_titles(proj_dir)
    bible = read_json(proj_dir / "story_bible.json") if (proj_dir / "story_bible.json").exists() else {}
    total_chars = 0
    chapters_meta = []
    for n in nums:
        p = proj_dir / "chapters" / f"ch_{n:03d}.md"
        c = len(p.read_text(encoding="utf-8").replace("\n", "").strip())
        total_chars += c
        ev_p = proj_dir / "chapters" / f"ch_{n:03d}_eval.json"
        dec = read_json(ev_p).get("decision", {}) if ev_p.exists() else {}
        chapters_meta.append({"chapter_num": n, "title": titles.get(n, f"第{n}章"), "char_count": c, "decision": dec})

    ledgers = [p.name for p in sorted((proj_dir / "state").glob("rolling_ledger_*.json"))] if (proj_dir / "state").exists() else []
    manuscripts = [str(p) for p in sorted((proj_dir / "manuscripts").glob("*.txt"))] if (proj_dir / "manuscripts").exists() else []
    payload = {
        "ok": True,
        "project": proj_dir.name,
        "project_dir": str(proj_dir),
        "series_title": bible.get("series_title", proj_dir.name) if isinstance(bible, dict) else proj_dir.name,
        "chapter_count": len(nums),
        "total_chars": total_chars,
        "chapters": chapters_meta,
        "ledgers": ledgers,
        "manuscripts": manuscripts,
        "has_greenlight_session": (proj_dir / "greenlight_session.json").exists(),
        "has_intent_compile": any(proj_dir.glob("intent_compile_*.json")),
    }
    return _apply_fields(payload, getattr(args, "fields", None))


def _cmd_audit(args: argparse.Namespace, projects_root: Path) -> dict[str, Any]:
    proj_dir = resolve_project_dir(args.project, projects_root=projects_root, must_exist=True)
    bible = read_json(proj_dir / "story_bible.json") if (proj_dir / "story_bible.json").exists() else {}
    nums = [args.chapter] if args.chapter else list_chapter_numbers(proj_dir)
    reports = []
    all_clean = True
    for n in nums:
        p = proj_dir / "chapters" / f"ch_{n:03d}.md"
        if not p.exists():
            raise InputValidationError(f"第 {n} 章文件不存在：{p}")
        txt = p.read_text(encoding="utf-8")
        scan = scan_readability(txt, bible=bible, is_chapter_1=(n == 1))
        summary = summarize_scan_for_eval(scan)
        passed = bool(summary.get("all_clean", False))
        if not passed:
            all_clean = False
        reports.append({"chapter_num": n, "clean": passed, **summary})

    payload = {"ok": True, "project": proj_dir.name, "all_clean": all_clean, "chapters": reports}
    return _apply_fields(payload, getattr(args, "fields", None))


def build_parser() -> argparse.ArgumentParser:
    common = argparse.ArgumentParser(add_help=False)
    common.add_argument("--json", action="store_true", default=argparse.SUPPRESS, help="输出机器可读 JSON（支持前置或后置）")
    common.add_argument("--projects-dir", default=argparse.SUPPRESS, help="自定义项目根目录（支持前置或后置）")

    parser = argparse.ArgumentParser(prog="nw", description="NovelWriter 生产级连载小说与 AI-Canvas 前置制片引擎 CLI")
    parser.add_argument("--json", action="store_true", default=False, help="输出机器可读 JSON（管道非 TTY 环境自动开启）")
    parser.add_argument("--projects-dir", default="", help="自定义项目根目录（默认 ./projects）")
    sub = parser.add_subparsers(dest="subcommand", required=True)

    p_schema = sub.add_parser("schema", parents=[common], help="输出 CLI JSON Schema")
    p_schema.add_argument("command", nargs="?", default="")

    p_prem = sub.add_parser("premise", parents=[common], help="v3.1 普通人 2×2 设定工坊（爽感菜单/零幻觉对标/3档设定卡/红队排雷）")
    p_prem.add_argument("project")
    p_prem.add_argument("--idea", default="")
    p_prem.add_argument("--idea-file", default="")
    p_prem.add_argument("--flavors", default="", help="逗号分隔爽感配方 ID，如 rule_bug_underdog,weird_shop_trade")
    p_prem.add_argument("--check-ref", default="", help="零幻觉检测对标作品名（冷门拒绝瞎编，大IP抽基因）")
    p_prem.add_argument("--domain", default="auto")
    p_prem.add_argument("--refresh", action="store_true", help="换一批设定卡（自动继承上次输入并排除已用种子）")
    p_prem.add_argument("--feedback", default="", help="换一批时的可选调整意见（例如“上一批太沉重，想要更轻喜”）")
    p_prem.add_argument("--select-tier", default="", help="拍板选中档位 A / B / C / ORIGINAL")
    p_prem.add_argument("--mix-note", default="", help="可选跨卡混搭或补充要求")
    p_prem.add_argument("--chapters", type=int, default=0, help="选卡后立即开写的章数（0 表示仅输出设定卡/排雷报告）")
    p_prem.add_argument("--dry-run", action="store_true")
    p_prem.add_argument("--prose-model", default="")
    p_prem.add_argument("--reasoning-model", default="")

    p_diag = sub.add_parser("diagnose", parents=[common], help="方案2 Step 1：双轨立项体检与首轮选择题")
    p_diag.add_argument("project")
    p_diag.add_argument("--idea", default="")
    p_diag.add_argument("--idea-file", default="")
    p_diag.add_argument("--dry-run", action="store_true")
    p_diag.add_argument("--reasoning-model", default="")

    p_ans = sub.add_parser("answer", parents=[common], help="方案2 副按钮：回答当前轮选择题，答完零停顿直出正文")
    p_ans.add_argument("project")
    p_ans.add_argument("--choice", required=True)
    p_ans.add_argument("--chapters", type=int, default=1)
    p_ans.add_argument("--dry-run", action="store_true")
    p_ans.add_argument("--prose-model", default="")
    p_ans.add_argument("--reasoning-model", default="")

    p_exp = sub.add_parser("express", parents=[common], help="方案2 主按钮：一句话脑洞或已诊断会话一键直出正文")
    p_exp.add_argument("project")
    p_exp.add_argument("--idea", default="")
    p_exp.add_argument("--idea-file", default="")
    p_exp.add_argument("--chapters", type=int, default=3)
    p_exp.add_argument("--from-session", action="store_true")
    p_exp.add_argument("--dry-run", action="store_true")
    p_exp.add_argument("--prose-model", default="")
    p_exp.add_argument("--reasoning-model", default="")

    p_cont = sub.add_parser("continue", parents=[common], help="常规滚动续写下一批章节（支持 --steer 口语微调）")
    p_cont.add_argument("project")
    p_cont.add_argument("--chapters", type=int, default=3)
    p_cont.add_argument("--steer", default="")
    p_cont.add_argument("--start-chapter", type=int, default=None)
    p_cont.add_argument("--dry-run", action="store_true")
    p_cont.add_argument("--prose-model", default="")

    p_piv = sub.add_parser("pivot", parents=[common], help="中途大改向/混搭续写（自动过 IntentCompiler 咬合转译）")
    p_piv.add_argument("project")
    p_piv.add_argument("--brief", required=True)
    p_piv.add_argument("--chapters", type=int, default=3)
    p_piv.add_argument("--start-chapter", type=int, default=None)
    p_piv.add_argument("--dry-run", action="store_true")
    p_piv.add_argument("--prose-model", default="")

    p_rw = sub.add_parser("rewrite", parents=[common], help="推翻重写单章或连带重编至末章（自动备份历史快照，支持恢复与一键消穿帮）")
    p_rw.add_argument("project")
    p_rw.add_argument("--chapter", type=int, default=1, help="起始重写章号（默认 1）")
    p_rw.add_argument("--brief", default="", help="可选重写导演要求（例如：删掉过场直接进冲突）")
    p_rw.add_argument("--cascade", action="store_true", help="从 --chapter 起连带重编细纲并重写至末章（--chapter 1 即整本重开）")
    p_rw.add_argument("--fix-bugs", action="store_true", help="仅针对 Flash 穿帮清单执行定点修复")
    p_rw.add_argument("--list-history", action="store_true", help="列出指定章节的历史备份快照")
    p_rw.add_argument("--restore", default="", help="恢复指定的历史快照文件名（如 ch_001_1733200000000.md）")
    p_rw.add_argument("--dry-run", action="store_true")
    p_rw.add_argument("--prose-model", default="")
    p_rw.add_argument("--reasoning-model", default="")

    p_aud = sub.add_parser("audit", parents=[common], help="零 Token 确定性可读性机检")
    p_aud.add_argument("project")
    p_aud.add_argument("--chapter", type=int, default=None)
    p_aud.add_argument("--fields", default="")

    p_st = sub.add_parser("status", parents=[common], help="查看项目状态与章节列表")
    p_st.add_argument("project")
    p_st.add_argument("--fields", default="")

    p_imp = sub.add_parser("import-run", parents=[common], help="无损导入 prototype/runs/<run_name> 到标准 projects/ 目录")
    p_imp.add_argument("run_name")
    p_imp.add_argument("--as", dest="as_slug", default="")

    p_drm = sub.add_parser("drama", parents=[common], help="编译全剧音色、三大造型资产、15秒多切分镜与双方向 Suno/MiniMax 配乐包")
    p_drm.add_argument("project")
    p_drm.add_argument("--chapters", default="", help="指定编译章号列表，如 1,2,3（默认全部已写章节）")
    p_drm.add_argument("--offline", action="store_true", help="使用零成本确定性规则快速编译，不调用 LLM")
    p_drm.add_argument("--pre-render-audio", action="store_true", help="若已配置 MINIMAX_API_KEY，提前渲染角色干声与 BGM MP3")
    p_drm.add_argument("--native-project", action="store_true", help="归档之外另建全新的 AI Canvas 本地工程")
    p_drm.add_argument("--dry-run", action="store_true")
    p_drm.add_argument("--reasoning-model", default="")
    p_drm.add_argument("--fast-model", default="")

    p_exp_b = sub.add_parser("export", parents=[common], help="导出 AI-Canvas 一键开拍母包（.aicanvas + .aicassets + 明文清单）")
    p_exp_b.add_argument("project")
    p_exp_b.add_argument("--out", default="", help="在工作区内指定空目录，独立快照不推进原工程同步历史")
    p_exp_b.add_argument("--pre-render-audio", action="store_true")
    p_exp_b.add_argument("--native-project", action="store_true", help="另建本地 SQLite 工程，直接打开 project.aicproj")

    p_ab = sub.add_parser("audiobook", parents=[common], help="v0.4 纯 .mp3 多角色有声读物工坊（Fish Audio / 豆包 3.0 双引擎直出）")
    p_ab.add_argument("project")
    p_ab.add_argument("--chapter", type=int, default=1, help="要生成有声读物的章节号（默认第 1 章）")
    p_ab.add_argument("--provider", choices=["doubao", "fish"], default="doubao", help="主 TTS 引擎：doubao（国内直连）或 fish（$0 免费档）")
    p_ab.add_argument("--fish-model", default="", help="Fish Audio 白名单模型（默认 s3-pro-free）")
    p_ab.add_argument("--proxy", default="", help="可选代理地址（如 http://127.0.0.1:7897，供 Fish Audio 使用）")
    p_ab.add_argument("--bgm", default="auto", help="本地 BGM 策略：auto（按情绪自动匹配）、none（纯人声）或指定文件路径")
    p_ab.add_argument("--mode", choices=["full", "teaser"], default="full", help="模式：full（完整原文一字不删，默认）或 teaser（60秒精编切片）")
    p_ab.add_argument("--target-sec", type=int, default=55, help="teaser 模式目标时长（秒，默认 55）")
    p_ab.add_argument("--qa", action="store_true", help="启用 1 轮 Gemini 多模态盲听质检与自动局部重录")
    p_ab.add_argument("--script-only", action="store_true", help="仅编译去重呼吸剧本与配音表，不合成音频")
    p_ab.add_argument("--recompile-script", action="store_true", help="忽略已有 script.json 强制重编剧本")
    p_ab.add_argument("--list", action="store_true", help="列出该项目下所有已生成的有声读物章节")
    p_ab.add_argument("--dry-run", action="store_true", help="预校验章节、ffmpeg、模型白名单与 BGM 库，零 API 消耗")
    p_ab.add_argument("--fast-model", default="")

    return parser


def _render_status_human(data: dict[str, Any]) -> None:
    tbl = Table(title=f"《{data.get('series_title', data.get('project'))}》（{data.get('project')}）")
    tbl.add_column("章号", justify="right")
    tbl.add_column("章节标题")
    tbl.add_column("字数", justify="right")
    tbl.add_column("丝滑代入", justify="right")
    tbl.add_column("幽默爽感", justify="right")
    tbl.add_column("流水感↓", justify="right")
    for ch in data.get("chapters") or []:
        dec = ch.get("decision") or {}
        tbl.add_row(
            str(ch["chapter_num"]),
            str(ch["title"]),
            str(ch["char_count"]),
            str(dec.get("effortless_immersion", "-")),
            str(dec.get("charm_humor_and_payoff", "-")),
            str(dec.get("synopsis_summary_feel", "-")),
        )
    console.print(tbl)
    console.print(f"总字数：[bold]{data.get('total_chars', 0)}[/bold] | 项目目录：{data.get('project_dir')}")


def main(argv: list[str] | None = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)
    as_json = _should_json(args)
    projects_root = Path(args.projects_dir).expanduser().resolve() if args.projects_dir else DEFAULT_PROJECTS_DIR

    try:
        cmd = args.subcommand
        if cmd == "schema":
            _emit(_cmd_schema(args, as_json), as_json=True)
            return 0

        if cmd == "status":
            use_json = as_json or bool(args.fields)
            _emit(_cmd_status(args, projects_root), use_json, _render_status_human)
            return 0

        if cmd == "audit":
            _emit(_cmd_audit(args, projects_root), as_json)
            return 0

        if cmd == "import-run":
            res = import_prototype_run(args.run_name, target_slug=args.as_slug or None, projects_root=projects_root)
            _emit({"ok": True, **res}, as_json)
            return 0

        if cmd == "drama":
            proj_dir = resolve_project_dir(args.project, projects_root=projects_root, must_exist=True)
            all_nums = list_chapter_numbers(proj_dir)
            if args.chapters.strip():
                try:
                    ch_nums = [int(x.strip()) for x in args.chapters.split(",") if x.strip()]
                except ValueError as exc:
                    raise InputValidationError(f"非法的 --chapters 参数 '{args.chapters}'，请使用逗号分隔整数如 1,2,3") from exc
                missing = [c for c in ch_nums if c not in all_nums]
                if missing:
                    raise InputValidationError(f"指定的章节不存在：{missing}", {"existing": all_nums})
            else:
                ch_nums = all_nums
            if args.dry_run:
                _emit(
                    {
                        "ok": True,
                        "dry_run": True,
                        "action": "drama",
                        "compiler_engine": "python_legacy_v1",
                        "legacy_engine_notice": "Python nw drama 为冻结旧版编译器（不含桌面端导演版/新协议能力），保持旧 JSON 输出兼容。",
                        "project": proj_dir.name,
                        "chapters": ch_nums,
                        "offline": bool(args.offline),
                        "pre_render_audio": bool(args.pre_render_audio),
                        "native_project": args.native_project,
                    },
                    as_json,
                )
                return 0
            client = None if args.offline else _build_client(proj_dir, args, quiet=as_json)
            compiled = compile_production_pack(
                client=client,
                proj_dir=proj_dir,
                chapter_nums=ch_nums,
                prerender_audio=bool(args.pre_render_audio),
            )
            exported = export_ai_canvas_bundle(proj_dir, native_project=args.native_project)
            _emit(
                {
                    "ok": True,
                    "compiler_engine": "python_legacy_v1",
                    "legacy_engine_notice": "Python nw drama 为冻结旧版编译器（不含桌面端导演版/新协议能力），保持旧 JSON 输出兼容。",
                    "project": proj_dir.name,
                    "episodes_compiled": len(compiled["drama_pack"]["episodes"]),
                    "characters_cast": len(compiled["voice_cast"]["characters"]),
                    "bgm_directions": [d["direction_name"] for d in compiled["music_pack"]["directions"]],
                    "aicanvas_archive": exported["aicanvas_archive"],
                    "aicassets_archive": exported["aicassets_archive"],
                    "native_project_path": exported["native_project_path"],
                    "aicanvas_format_version": exported["aicanvas_format_version"],
                    "export_dir": exported["export_dir"],
                },
                as_json,
            )
            return 0

        if cmd == "export":
            proj_dir = resolve_project_dir(args.project, projects_root=projects_root, must_exist=True)
            out_dir = validate_safe_output_path(args.out, base_root=ROOT_DIR) if args.out else None
            res = export_ai_canvas_bundle(proj_dir, out_dir=out_dir, prerender_audio=bool(args.pre_render_audio),
                                          native_project=args.native_project)
            _emit({"ok": True, **res}, as_json)
            return 0

        if cmd == "premise":
            slug = validate_project_slug(args.project)
            idea = _load_idea_text(args)
            flavor_ids = [x.strip() for x in args.flavors.split(",") if x.strip()]
            if args.dry_run:
                _emit(
                    {
                        "ok": True,
                        "dry_run": True,
                        "action": "premise",
                        "project": slug,
                        "flavor_menu": get_flavor_menu(),
                        "flavors": flavor_ids,
                        "check_ref": args.check_ref,
                        "select_tier": args.select_tier,
                        "chapters": args.chapters,
                        "warnings": _collect_slot_warnings(args),
                    },
                    as_json,
                )
                return 0
            proj_dir = init_project_dir(slug, projects_root=projects_root)
            client = _build_client(proj_dir, args, quiet=as_json)
            if args.check_ref and not idea and not flavor_ids and not args.select_tier:
                ref_res = check_reference_familiarity(client, args.check_ref)
                _emit({"ok": True, "project": slug, "reference_check": ref_res, "warnings": _collect_slot_warnings(args)}, as_json)
                return 0
            session_p = proj_dir / "premise_session.json"
            if args.select_tier and session_p.exists() and not args.refresh and not idea:
                session = read_json(session_p)
            else:
                if not idea and not flavor_ids and not (args.refresh and session_p.exists()):
                    raise InputValidationError("premise 命令请提供 --idea / --idea-file 或 --flavors（或对已有会话传 --refresh / --select-tier）。")
                session = run_premise_studio_session(
                    client,
                    proj_dir,
                    raw_input=idea,
                    domain_or_genre=args.domain,
                    flavor_ids=flavor_ids,
                    ref_title=args.check_ref,
                    refresh_cards=bool(args.refresh),
                    refresh_feedback=args.feedback,
                )
            out_payload: dict[str, Any] = {"ok": True, "project": slug, "premise_session": session, "warnings": _collect_slot_warnings(args)}
            if args.select_tier or (session.get("status") == "PRESERVE_READY" and args.chapters > 0):
                tier = args.select_tier or "ORIGINAL"
                cards = ((session.get("cards_pack") or {}).get("cards")) or []
                picked_card = next((c for c in cards if str(c.get("tier", "")).upper().startswith(tier.upper()[:1])), None)
                eff_flavors = list(session.get("flavor_ids") or flavor_ids)
                redteam = (
                    run_logic_red_team(client, slug, picked_card, str(session.get("raw_input") or ""), flavor_ids=eff_flavors)
                    if picked_card and tier.upper() != "ORIGINAL"
                    else None
                )
                out_payload["redteam"] = redteam
                if args.chapters > 0:
                    brief, dna = build_combined_premise_brief(session, tier, mix_note=args.mix_note, redteam=redteam)
                    bible = compile_pilot_bible(
                        client, proj_dir, brief, num_chapters=args.chapters, force=True, engine_dna=dna, flavor_ids=eff_flavors
                    )
                    out_payload["novel"] = write_pilot_chapters(client, proj_dir, bible, num_chapters=args.chapters)
            _emit(out_payload, as_json)
            return 0

        if cmd == "diagnose":
            slug = validate_project_slug(args.project)
            idea = _load_idea_text(args)
            if not idea:
                raise InputValidationError("diagnose 命令必须提供 --idea 或 --idea-file。")
            if args.dry_run:
                _emit({"ok": True, "dry_run": True, "action": "diagnose", "project": slug, "idea_chars": len(idea)}, as_json)
                return 0
            proj_dir = init_project_dir(slug, projects_root=projects_root)
            client = _build_client(proj_dir, args, quiet=as_json)
            session = diagnose_idea(client, proj_dir, idea)
            _emit({"ok": True, "project": slug, "session": session}, as_json)
            return 0

        if cmd == "answer":
            slug = validate_project_slug(args.project)
            proj_dir = resolve_project_dir(slug, projects_root=projects_root, must_exist=True)
            if args.dry_run:
                _emit(
                    {"ok": True, "dry_run": True, "action": "answer", "project": slug, "choice": args.choice, "chapters": args.chapters},
                    as_json,
                )
                return 0
            client = _build_client(proj_dir, args, quiet=as_json)
            res = answer_question(client, proj_dir, args.choice, auto_write_chapters=args.chapters)
            _emit({"ok": True, "project": slug, **res}, as_json)
            return 0

        if cmd == "express":
            slug = validate_project_slug(args.project)
            idea = _load_idea_text(args)
            if args.dry_run:
                _emit(
                    {
                        "ok": True,
                        "dry_run": True,
                        "action": "express",
                        "project": slug,
                        "chapters": args.chapters,
                        "idea_chars": len(idea),
                        "from_session": bool(args.from_session),
                    },
                    as_json,
                )
                return 0
            proj_dir = init_project_dir(slug, projects_root=projects_root)
            client = _build_client(proj_dir, args, quiet=as_json)
            res = run_express_flow(
                client,
                proj_dir,
                raw_idea=idea or None,
                num_chapters=args.chapters,
                skip_diagnosis=not args.from_session,
            )
            _emit({"ok": True, "project": slug, **res}, as_json)
            return 0

        if cmd == "rewrite":
            slug = validate_project_slug(args.project)
            proj_dir = resolve_project_dir(slug, projects_root=projects_root, must_exist=True)
            if args.list_history:
                revs = list_chapter_revisions(proj_dir, args.chapter)
                _emit({"ok": True, "project": slug, "chapter": args.chapter, "revisions": revs}, as_json)
                return 0
            if args.restore:
                res = restore_chapter_revision(proj_dir, args.chapter, args.restore)
                _emit({"ok": True, "project": slug, **res}, as_json)
                return 0
            if args.dry_run:
                _emit(
                    {
                        "ok": True,
                        "dry_run": True,
                        "action": "rewrite",
                        "project": slug,
                        "chapter": args.chapter,
                        "cascade": bool(args.cascade),
                        "fix_bugs": bool(args.fix_bugs),
                        "brief": args.brief,
                    },
                    as_json,
                )
                return 0
            client = _build_client(proj_dir, args, quiet=as_json)
            if args.fix_bugs:
                res = quick_fix_chapter_bugs(client, proj_dir, args.chapter)
            else:
                res = rewrite_chapters(client, proj_dir, args.chapter, brief=args.brief, cascade=bool(args.cascade))
            _emit({"ok": True, "project": slug, **res}, as_json)
            return 0

        if cmd in ("continue", "pivot"):
            slug = validate_project_slug(args.project)
            proj_dir = resolve_project_dir(slug, projects_root=projects_root, must_exist=True)
            brief = args.brief if cmd == "pivot" else args.steer
            if args.dry_run:
                existing = list_chapter_numbers(proj_dir)
                start_ch = args.start_chapter or ((existing[-1] + 1) if existing else 1)
                _emit(
                    {
                        "ok": True,
                        "dry_run": True,
                        "action": cmd,
                        "project": slug,
                        "start_chapter": start_ch,
                        "end_chapter": start_ch + args.chapters - 1,
                        "has_brief": bool(brief.strip()),
                    },
                    as_json,
                )
                return 0
            client = _build_client(proj_dir, args, quiet=as_json)
            res = run_rolling_batch(
                client,
                proj_dir,
                mode=cmd,
                num_new_chapters=args.chapters,
                user_brief=brief,
                start_chapter=args.start_chapter,
            )
            _emit({"ok": True, "project": slug, **res}, as_json)
            return 0

        if cmd == "audiobook":
            slug = validate_project_slug(args.project)
            proj_dir = resolve_project_dir(slug, projects_root=projects_root, must_exist=True)
            if args.list:
                items = list_project_audiobooks(proj_dir)
                _emit({"ok": True, "project": slug, "audiobooks": items}, as_json)
                return 0

            cfg = load_audio_config(ROOT_DIR)
            ch_file = proj_dir / "chapters" / f"ch_{args.chapter:03d}.md"
            if not ch_file.is_file():
                raise InputValidationError(f"第 {args.chapter} 章文件不存在：{ch_file}")
            fish_model = args.fish_model or cfg.fish_audio_model
            if args.provider == "fish":
                fish_model = validate_fish_model(fish_model, cfg.workspace_root)

            if args.dry_run:
                ff = check_ffmpeg_available()
                tracks = scan_bgm_library(cfg.bgm_library_dir, cfg.workspace_root)
                _emit(
                    {
                        "ok": True,
                        "dry_run": True,
                        "action": "audiobook",
                        "project": slug,
                        "chapter": args.chapter,
                        "provider": args.provider,
                        "fish_model": fish_model if args.provider == "fish" else None,
                        "proxy_configured": bool(args.proxy or cfg.fish_audio_proxy),
                        "provider_key_configured": bool(
                            cfg.fish_audio_api_key if args.provider == "fish" else cfg.volcengine_api_key
                        ),
                        "qa_enabled": bool(args.qa),
                        "qa_key_configured": bool(cfg.google_api_key),
                        "ffmpeg_available": ff["available"],
                        "bgm_option": args.bgm,
                        "local_bgm_tracks": len(tracks),
                    },
                    as_json,
                )
                return 0

            client = _build_client(proj_dir, args, quiet=as_json)
            proxy_val = args.proxy if args.proxy else None
            if args.script_only:
                res = compile_audiobook_script(
                    proj_dir=proj_dir,
                    chapter_num=args.chapter,
                    provider=args.provider,
                    target_duration_sec=args.target_sec,
                    mode=args.mode,
                    llm=client,
                    config=cfg,
                    proxy_override=proxy_val,
                )
                _emit({"ok": True, "project": slug, **res}, as_json)
                return 0

            receipt = render_audiobook(
                proj_dir=proj_dir,
                chapter_num=args.chapter,
                provider=args.provider,
                fish_model=fish_model if args.provider == "fish" else None,
                proxy_override=proxy_val,
                explicit_bgm=args.bgm,
                enable_qa=bool(args.qa),
                target_duration_sec=args.target_sec,
                mode=args.mode,
                recompile_script=bool(args.recompile_script),
                llm=client,
                config=cfg,
            )
            _emit({"ok": True, "project": slug, "audiobook": receipt}, as_json)
            return 0

        raise InputValidationError(f"不支持的子命令: {cmd}")
    except NovelWriterError as exc:
        if as_json:
            print(json.dumps(exc.to_dict(), ensure_ascii=False, indent=2))
        else:
            console.print(Panel(f"[bold red][{exc.code}][/bold red] {exc.message}", border_style="red"))
        return 2
    except Exception as exc:  # noqa: BLE001
        err_payload = {"ok": False, "error": {"code": "INTERNAL_ERROR", "message": str(exc)}}
        if as_json:
            print(json.dumps(err_payload, ensure_ascii=False, indent=2))
        else:
            console.print(Panel(f"[bold red]内部错误：[/bold red]{exc}", border_style="red"))
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
