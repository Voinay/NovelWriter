"""
storage.py
本地文件权威存储层（File-First Atomic Store）+ Agent-DX 输入硬化与项目目录管理。
"""

from __future__ import annotations

import json
import re
import shutil
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

from novel_writer.exceptions import InputValidationError, ProjectNotFoundError

ROOT_DIR = Path(__file__).resolve().parents[2]
DEFAULT_PROJECTS_DIR = ROOT_DIR / "projects"
PROTOTYPE_RUNS_DIR = ROOT_DIR / "prototype" / "runs"

CN_NUMS = {
    1: "一", 2: "二", 3: "三", 4: "四", 5: "五",
    6: "六", 7: "七", 8: "八", 9: "九", 10: "十",
    11: "十一", 12: "十二", 13: "十三", 14: "十四", 15: "十五",
    16: "十六", 17: "十七", 18: "十八", 19: "十九", 20: "二十",
}

_UNSAFE_ID_RE = re.compile(r"(\.\.|[/\\]|%[0-9a-fA-F]{2}|[\x00-\x1f\x7f]|[?#])")
_VALID_SLUG_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9_-]{0,63}$")


def validate_project_slug(slug: str) -> str:
    """Agent-DX Input Hardening: 拒绝路径穿越、控制字符、URL编码段与查询参数注入。"""
    s = (slug or "").strip()
    if not s:
        raise InputValidationError("项目标识 (project slug) 不能为空。")
    if _UNSAFE_ID_RE.search(s) or not _VALID_SLUG_RE.match(s):
        raise InputValidationError(
            f"非法的项目标识 '{s}'：仅允许字母、数字、下划线与连字符（1~64字符，禁止 '../'、'/'、'%'、'?' 等特殊符号）。",
            {"slug": s},
        )
    return s


def validate_safe_output_path(path_str: str, base_root: Path | None = None) -> Path:
    """确保导出路径不包含控制字符，且解析为明确路径。"""
    if not path_str or any(ord(c) < 32 for c in path_str):
        raise InputValidationError("输出路径包含非法控制字符或为空。")
    p = Path(path_str).expanduser().resolve()
    if base_root is not None:
        root_resolved = base_root.resolve()
        if p != root_resolved and root_resolved not in p.parents:
            raise InputValidationError(
                f"安全沙箱拦截：输出路径 '{p}' 超出允许的工作区根目录 '{root_resolved}'。",
                {"target": str(p), "workspace_root": str(root_resolved)},
            )
    return p


def atomic_write_text(path: Path, content: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_suffix(path.suffix + ".tmp")
    tmp.write_text(content, encoding="utf-8")
    tmp.replace(path)


def atomic_write_json(path: Path, data: Any) -> None:
    atomic_write_text(path, json.dumps(data, ensure_ascii=False, indent=2) + "\n")


def read_json(path: Path) -> Any:
    return json.loads(path.read_text(encoding="utf-8"))


def utc_now_iso() -> str:
    return datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def resolve_project_dir(slug: str, projects_root: Path | None = None, must_exist: bool = False) -> Path:
    clean_slug = validate_project_slug(slug)
    root = (projects_root or DEFAULT_PROJECTS_DIR).resolve()
    proj_dir = (root / clean_slug).resolve()
    if root not in proj_dir.parents:
        raise InputValidationError("项目路径越界。", {"slug": slug})
    if must_exist and not proj_dir.exists():
        raise ProjectNotFoundError(clean_slug, str(proj_dir))
    return proj_dir


def init_project_dir(slug: str, projects_root: Path | None = None) -> Path:
    proj_dir = resolve_project_dir(slug, projects_root=projects_root, must_exist=False)
    for sub in ("chapters", "manuscripts", "state", "logs", "exports"):
        (proj_dir / sub).mkdir(parents=True, exist_ok=True)
    meta_path = proj_dir / "project.json"
    if not meta_path.exists():
        atomic_write_json(
            meta_path,
            {
                "slug": validate_project_slug(slug),
                "created_at": utc_now_iso(),
                "updated_at": utc_now_iso(),
                "schema_version": "2.0",
            },
        )
    return proj_dir


def list_chapter_numbers(proj_dir: Path) -> list[int]:
    ch_dir = proj_dir / "chapters"
    if not ch_dir.exists():
        return []
    nums: list[int] = []
    for p in ch_dir.glob("ch_*.md"):
        m = re.match(r"^ch_(\d+)\.md$", p.name)
        if m:
            nums.append(int(m.group(1)))
    return sorted(nums)


def collect_chapter_titles(proj_dir: Path) -> dict[int, str]:
    titles: dict[int, str] = {}
    bible_p = proj_dir / "story_bible.json"
    if bible_p.exists():
        bible = read_json(bible_p)
        if isinstance(bible, dict):
            for c in bible.get("chapters_plan") or []:
                k = int(c.get("chapter_num", 0))
                if k > 0:
                    titles[k] = clean_chapter_title(str(c.get("title", "")))
    for plan_p in sorted(proj_dir.glob("batch_plan_*.json")):
        bp = read_json(plan_p)
        if isinstance(bp, dict):
            for c in bp.get("chapters_plan") or []:
                k = int(c.get("chapter_num", 0))
                if k > 0:
                    titles[k] = clean_chapter_title(str(c.get("title", "")))
    return titles


def clean_chapter_title(raw_title: str) -> str:
    return re.sub(r"^第[一二三四五六七八九十百0-9]+[章集][：:\s·—-]*", "", str(raw_title or "")).strip()


def rebuild_manuscripts(
    proj_dir: Path,
    batch_start: int | None = None,
    batch_end: int | None = None,
    batch_label: str = "新增",
) -> dict[str, str]:
    """统一生成全本合集与可选本轮增量单行本。"""
    nums = list_chapter_numbers(proj_dir)
    if not nums:
        return {}

    bible_p = proj_dir / "story_bible.json"
    series_title = proj_dir.name
    if bible_p.exists():
        b = read_json(bible_p)
        if isinstance(b, dict) and b.get("series_title"):
            series_title = str(b["series_title"])

    titles = collect_chapter_titles(proj_dir)
    manuscript_dir = proj_dir / "manuscripts"
    manuscript_dir.mkdir(parents=True, exist_ok=True)

    full_lines = [f"# 《{series_title}》（第1～{nums[-1]}章连载合集）", "", "---", ""]
    for n in nums:
        ch_txt = (proj_dir / "chapters" / f"ch_{n:03d}.md").read_text(encoding="utf-8").strip()
        t = titles.get(n, f"第{n}章")
        cn = CN_NUMS.get(n, str(n))
        full_lines.extend([f"## 第{cn}章 《{t}》", "", ch_txt, "", "---", ""])

    full_content = "\n".join(full_lines).strip() + "\n"
    out_paths: dict[str, str] = {}

    if nums == [1, 2, 3] or len(nums) <= 3:
        orig_p = manuscript_dir / "原文.txt"
        atomic_write_text(orig_p, full_content)
        out_paths["pilot_manuscript"] = str(orig_p)

    full_p = manuscript_dir / f"全本_第1至{nums[-1]}章.txt"
    atomic_write_text(full_p, full_content)
    out_paths["full_manuscript"] = str(full_p)

    if batch_start is not None and batch_end is not None:
        batch_nums = [n for n in nums if batch_start <= n <= batch_end]
        if batch_nums:
            b_lines = [f"# 《{series_title}》（{batch_label} · 第{batch_start}～{batch_end}章）", "", "---", ""]
            for n in batch_nums:
                ch_txt = (proj_dir / "chapters" / f"ch_{n:03d}.md").read_text(encoding="utf-8").strip()
                t = titles.get(n, f"第{n}章")
                cn = CN_NUMS.get(n, str(n))
                b_lines.extend([f"## 第{cn}章 《{t}》", "", ch_txt, "", "---", ""])
            batch_p = manuscript_dir / f"{batch_label}_第{batch_start}至{batch_end}章.txt"
            atomic_write_text(batch_p, "\n".join(b_lines).strip() + "\n")
            out_paths["batch_manuscript"] = str(batch_p)

    meta_p = proj_dir / "project.json"
    meta = read_json(meta_p) if meta_p.exists() else {"slug": proj_dir.name, "created_at": utc_now_iso()}
    meta.update(
        {
            "series_title": series_title,
            "chapter_count": len(nums),
            "latest_chapter": nums[-1],
            "updated_at": utc_now_iso(),
        }
    )
    atomic_write_json(meta_p, meta)
    return out_paths


def import_prototype_run(
    run_name: str,
    target_slug: str | None = None,
    projects_root: Path | None = None,
    runs_root: Path | None = None,
) -> dict[str, Any]:
    """将 `prototype/runs/<run_name>` 无损迁移导入标准 `projects/<slug>` 目录。"""
    clean_run = validate_project_slug(run_name)
    src_dir = ((runs_root or PROTOTYPE_RUNS_DIR) / clean_run).resolve()
    if not src_dir.exists():
        raise ProjectNotFoundError(clean_run, str(src_dir))

    dest_slug = validate_project_slug(target_slug or clean_run)
    dest_dir = init_project_dir(dest_slug, projects_root=projects_root)

    copied_files: list[str] = []
    for item in src_dir.iterdir():
        if item.is_file():
            shutil.copy2(item, dest_dir / item.name)
            copied_files.append(item.name)
            if item.name.startswith("rolling_ledger_"):
                shutil.copy2(item, dest_dir / "state" / item.name)
        elif item.is_dir() and item.name in ("chapters", "manuscripts", "logs"):
            target_sub = dest_dir / item.name
            target_sub.mkdir(parents=True, exist_ok=True)
            for sub_item in item.iterdir():
                if sub_item.is_file():
                    shutil.copy2(sub_item, target_sub / sub_item.name)
                    copied_files.append(f"{item.name}/{sub_item.name}")

    manuscripts = rebuild_manuscripts(dest_dir)
    return {
        "source_run": str(src_dir),
        "project_slug": dest_slug,
        "project_dir": str(dest_dir),
        "chapter_numbers": list_chapter_numbers(dest_dir),
        "copied_count": len(copied_files),
        "manuscripts": manuscripts,
    }
