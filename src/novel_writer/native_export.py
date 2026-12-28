"""Reuse the desktop V4 publisher, including project lineage and optional SQLite project."""

from __future__ import annotations

import json
import os
import shutil
import subprocess
import tarfile
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import Any

from novel_writer.exceptions import InputValidationError, NovelWriterError
from novel_writer.storage import ROOT_DIR, atomic_write_json, atomic_write_text, read_json, validate_project_slug


def check_destination(target: Path) -> None:
    """Never export over or into a live AI Canvas project."""
    for parent in (target, *target.parents):
        if (parent / "project.aicproj").exists() or (parent / ".aicanvas" / "project.db").exists():
            raise InputValidationError("不可在已有 AI Canvas 工程内导出，请另选目录。")


def _rust_exporter() -> list[str]:
    # Use Cargo's source/dependency fingerprint. Never guess freshness by binary timestamp.
    manifest = ROOT_DIR / "desktop/src-tauri/Cargo.toml"
    cargo = shutil.which("cargo") or str(Path.home() / ".cargo/bin" / ("cargo.exe" if os.name == "nt" else "cargo"))
    if not manifest.is_file() or not Path(cargo).is_file():
        raise NovelWriterError("EXPORTER_UNAVAILABLE", "导出需要 NovelWriter 桌面端源码和本机 Cargo，请先安装并构建 studio_batch。")
    return [
        cargo, "run", "--quiet", "--offline", "--locked", "--manifest-path", str(manifest),
        "--bin", "studio_batch", "--",
    ]


def publish(project: Path, native: bool = False) -> dict[str, Any]:
    """Point the exporter at exactly the selected projects directory, even with --projects-dir."""
    slug = validate_project_slug(project.name)
    cmd = [*_rust_exporter(), slug, "--export-only", "--json"]
    if native:
        cmd.append("--native-project")
    with TemporaryDirectory(prefix="nw-export-") as base:
        # A synthetic root prevents discovery from picking another project's desktop settings.
        atomic_write_json(Path(base) / "desktop_settings.json", {"projectsDir": str(project.parent.resolve())})
        run = subprocess.run(
            cmd, cwd=ROOT_DIR / "desktop/src-tauri", capture_output=True, text=True, encoding="utf-8",
            errors="replace", env={**os.environ, "NOVELWRITER_WORKSPACE": base},
        )
    if run.returncode:
        detail = next((s for s in run.stderr.splitlines() if s.startswith("AI Canvas 导出失败")), None)
        raise NovelWriterError("EXPORT_FAILED", detail or (
            "无法离线构建或运行共享导出器。请在 desktop/src-tauri 运行 cargo build --offline --locked --bin studio_batch 检查。"
        ))
    out = project / "exports" / "ai_canvas"
    try:
        data = json.loads(run.stdout)
        if data["slug"] != slug or Path(data["exportDir"]).resolve() != out.resolve():
            raise ValueError
        for key, suffix in (("aicanvasPath", ".aicanvas"), ("aicassetsPath", ".aicassets")):
            path = Path(data[key])
            if not path.is_file() or path.resolve() != out.resolve() / (slug + suffix):
                raise ValueError
        if native:
            entry = Path(data["nativeProjectPath"]).resolve()
            if not entry.is_relative_to(out.resolve()) or entry.name != "project.aicproj" or not entry.is_file():
                raise ValueError
            if not (entry.parent / ".aicanvas/project.db").is_file():
                raise ValueError
        return data
    except (ValueError, TypeError, KeyError) as exc:
        raise NovelWriterError("EXPORT_FAILED", "共享导出器未返回完整的项目回执，已停止交付。") from exc


def _copy_inputs(source: Path, dest: Path, *, media_only: bool = False) -> None:
    """Copy project inputs only, never the publication history, generated videos or other exports."""
    def copy(path: Path) -> None:
        if path == dest.parent:
            return
        if path.is_symlink():
            raise InputValidationError("隔离导出不跟随符号链接，请检查项目输入。")
        if path.is_dir():
            for child in path.iterdir():
                if child != source / "drama/renders":
                    copy(child)
        elif path.is_file():
            target = dest / path.relative_to(source)
            target.parent.mkdir(exist_ok=True, parents=True)
            shutil.copyfile(path, target)

    copy(source / "drama")
    if media_only:
        return
    for name in ("chapters", "manuscripts", "audiobooks", "story_bible.json", "greenlight_card.json"):
        copy(source / name)
    for ledger in (source / "state").glob("rolling_ledger_*.json"):
        copy(ledger)


def _rebase_samples(cast: dict[str, Any], source: Path) -> None:
    """Keep legacy absolute voice paths usable inside a snapshot without importing external files."""
    for voice in cast.get("characters") or []:
        samples = voice.get("voice_samples") if isinstance(voice, dict) else None
        if not isinstance(samples, dict):
            continue
        emotions = samples.get("emotion_clips")
        for clip in [samples.get("primary_timbre"), *(emotions if isinstance(emotions, list) else [])]:
            if isinstance(clip, dict) and isinstance(file := clip.get("prerendered_file"), str):
                if Path(file).is_relative_to(source):
                    clip["prerendered_file"] = str(Path(file).relative_to(source))


def export_snapshot(source: Path, target: Path, export: Any, **options: Any) -> dict[str, Any]:
    """Publish --out as a separate new project without advancing the original sync history."""
    if target.is_relative_to(source) and target.relative_to(source).parts[:1] != ("exports",):
        raise InputValidationError("请将自定义导出目录放在项目 exports 内或独立的工作区目录中。")
    if target.exists() and (not target.is_dir() or any(target.iterdir())):
        raise InputValidationError("自定义导出目录必须为空，以免覆盖其他工程或修订记录。")
    target.parent.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(prefix=".nw-snapshot-", dir=target.parent) as base:
        project = Path(base).resolve() / source.name
        project.mkdir()
        _copy_inputs(source, project)
        cast_path = project / "drama/voice_casting.json"
        if cast_path.exists():
            cast = read_json(cast_path)
            _rebase_samples(cast, source)
            atomic_write_json(cast_path, cast)
        result = export(project, **options)
        staged = Path(result["export_dir"])
        for key in ("export_dir", "manifest_path", "aicanvas_archive", "aicassets_archive", "native_project_path"):
            if result.get(key):
                result[key] = str(target / Path(result[key]).relative_to(staged))
        result["manuscripts_rebuilt"] = {
            k: str(target / "manuscripts" / Path(v).name) for k, v in result["manuscripts_rebuilt"].items()
        }
        if target.exists():
            target.rmdir()  # Only succeeds if still empty (also works on Windows).
        staged.rename(target)
        return result


def build_aicanvas_project_archive(
    archive_path: Path, series_id: str, series_title: str, novel_plain_text: str,
    styled_assets: dict[str, Any], voice_cast: dict[str, Any], drama_pack: dict[str, Any],
    music_pack: dict[str, Any], *, project_dir: Path | None = None,
) -> dict[str, Any]:
    """Legacy Python API. Rust allocates V4 project identity for this standalone snapshot."""
    check_destination(archive_path.parent.resolve())
    archive_path.parent.mkdir(parents=True, exist_ok=True)
    if archive_path.exists():
        raise InputValidationError("独立项目包已存在。更新原工程请使用 nw export 以保留导出历史。")
    with TemporaryDirectory(prefix=".nw-package-", dir=archive_path.parent) as base:
        snapshot = Path(base).resolve() / "standalone"
        if project_dir:
            _copy_inputs(project_dir.resolve(), snapshot, media_only=True)
            voice_cast = json.loads(json.dumps(voice_cast))
            _rebase_samples(voice_cast, project_dir.resolve())
        atomic_write_json(snapshot / "story_bible.json", {"series_title": series_title})
        atomic_write_text(snapshot / "manuscripts/原文.txt", novel_plain_text)
        for name, doc in (("voice_casting", voice_cast), ("styled_assets", styled_assets),
                          ("drama_pack", drama_pack), ("music_pack", music_pack)):
            atomic_write_json(snapshot / f"drama/{name}.json", doc)
        result = publish(snapshot)
        package = Path(result["aicanvasPath"])
        with tarfile.open(package, "r:gz") as tar:
            canvases = json.load(tar.extractfile("canvases.json"))
            setup = next((c for c in canvases if c["id"] == "canvas-setup-000"), {})
            files = sum(member.name.startswith("assets/") for member in tar)
        package.rename(archive_path)
    return {
        "archive_path": str(archive_path), "episode_count": len(drama_pack.get("episodes") or []),
        "master_node_count": len(setup.get("nodes", [])), "asset_file_count": files,
        "archive_bytes": result["aicanvasBytes"],
    }
