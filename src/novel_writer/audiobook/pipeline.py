"""
pipeline.py
NovelWriter Studio v0.4 端到端纯 `.mp3` 多角色有声读物编排管道。
"""

from __future__ import annotations

import shutil
from pathlib import Path
from typing import Any

from novel_writer.audiobook.audio_qa import (
    PASS_SCORE_THRESHOLD,
    run_blind_audio_judge,
    sanitize_repair_line,
)
from novel_writer.audiobook.config import (
    AudioStudioConfig,
    check_ffmpeg_available,
    load_audio_config,
    pick_bgm_for_mood,
    validate_fish_model,
)
from novel_writer.audiobook.mixer import DEFAULT_MIX_CONFIG, render_audiobook_mix
from novel_writer.audiobook.script_compiler import (
    auto_assign_doubao_voices,
    compile_chapter_to_audiobook_script,
    enforce_anti_breath_rules,
    format_tts_text,
)
from novel_writer.audiobook.tts_providers import auto_cast_fish_voices, synthesize_line
from novel_writer.exceptions import InputValidationError
from novel_writer.llm import LLMClient
from novel_writer.storage import atomic_write_json, read_json, utc_now_iso


def audiobook_episode_dir(proj_dir: Path, chapter_num: int) -> Path:
    return proj_dir / "audiobooks" / f"ch_{chapter_num:03d}"


def compile_audiobook_script(
    proj_dir: Path,
    chapter_num: int,
    provider: str = "doubao",
    target_duration_sec: int = 55,
    mode: str = "full",
    llm: LLMClient | None = None,
    config: AudioStudioConfig | None = None,
    proxy_override: str | None = None,
) -> dict[str, Any]:
    """将指定章节编译为有声剧本（默认 `full` 一字不删完整原文；可选 `teaser` 精编切片）。"""
    cfg = config or load_audio_config(proj_dir.parents[1] if len(proj_dir.parents) >= 2 else None)
    script = compile_chapter_to_audiobook_script(
        proj_dir=proj_dir,
        chapter_num=chapter_num,
        llm=llm,
        target_duration_sec=target_duration_sec,
        workspace_root=cfg.workspace_root,
        mode=mode,
    )

    ep_dir = audiobook_episode_dir(proj_dir, chapter_num)
    ep_dir.mkdir(parents=True, exist_ok=True)
    cast = resolve_voice_cast(
        provider=provider,
        characters=script["characters"],
        config=cfg,
        proxy_override=proxy_override,
    )
    script["compiled_at"] = utc_now_iso()
    atomic_write_json(ep_dir / "script.json", script)
    atomic_write_json(ep_dir / "cast.json", cast)
    if not (ep_dir / "mix_config.json").is_file():
        atomic_write_json(ep_dir / "mix_config.json", DEFAULT_MIX_CONFIG)
    return {"script": script, "cast": cast, "episode_dir": str(ep_dir)}


def resolve_voice_cast(
    provider: str,
    characters: list[dict[str, Any]],
    config: AudioStudioConfig,
    existing_cast: dict[str, Any] | None = None,
    proxy_override: str | None = None,
) -> dict[str, dict[str, str]]:
    """按目标 TTS 引擎解析完整配音表；若已有同引擎自定义音色则优先沿用。"""
    if provider == "fish":
        auto = auto_cast_fish_voices(
            api_key=config.fish_audio_api_key,
            characters=characters,
            proxy=proxy_override if proxy_override is not None else config.fish_audio_proxy,
            workspace_root=config.workspace_root,
        )
    else:
        auto = auto_assign_doubao_voices(characters, workspace_root=config.workspace_root)

    if existing_cast:
        for sp, entry in existing_cast.items():
            if isinstance(entry, dict) and entry.get("provider") == provider and entry.get("voice_id"):
                auto[sp] = {
                    "voice_id": str(entry["voice_id"]),
                    "voice_name": str(entry.get("voice_name") or entry["voice_id"]),
                    "provider": provider,
                }
    return auto


def render_audiobook(
    proj_dir: Path,
    chapter_num: int,
    provider: str = "doubao",
    fish_model: str | None = None,
    proxy_override: str | None = None,
    explicit_bgm: str | None = None,
    enable_qa: bool = False,
    target_duration_sec: int = 55,
    mode: str = "full",
    recompile_script: bool = False,
    llm: LLMClient | None = None,
    config: AudioStudioConfig | None = None,
) -> dict[str, Any]:
    """一键全自动执行：剧本编译（或复用已编辑剧本）→ 双引擎配音 → 去呼吸母带混音 → 可选 1 轮盲听 QA。"""
    prov = provider.strip().lower()
    if prov not in ("doubao", "fish"):
        raise InputValidationError(f"不支持的 TTS 引擎 '{provider}'，仅支持 'doubao' 或 'fish'。")

    ff = check_ffmpeg_available()
    if not ff["available"]:
        raise InputValidationError("未检测到系统 ffmpeg / ffprobe，请先安装 ffmpeg（如 `brew install ffmpeg`）。")

    cfg = config or load_audio_config(proj_dir.parents[1] if len(proj_dir.parents) >= 2 else None)
    safe_fish_model = validate_fish_model(fish_model or cfg.fish_audio_model, cfg.workspace_root) if prov == "fish" else ""

    ep_dir = audiobook_episode_dir(proj_dir, chapter_num)
    script_path = ep_dir / "script.json"
    cast_path = ep_dir / "cast.json"
    mix_path = ep_dir / "mix_config.json"

    if recompile_script or not script_path.is_file():
        compiled = compile_audiobook_script(
            proj_dir=proj_dir,
            chapter_num=chapter_num,
            provider=prov,
            target_duration_sec=target_duration_sec,
            mode=mode,
            llm=llm,
            config=cfg,
            proxy_override=proxy_override,
        )
        script = compiled["script"]
        cast = compiled["cast"]
    else:
        script = enforce_anti_breath_rules(read_json(script_path), workspace_root=cfg.workspace_root)
        existing_cast = read_json(cast_path) if cast_path.is_file() else {}
        cast = resolve_voice_cast(
            provider=prov,
            characters=script["characters"],
            config=cfg,
            existing_cast=existing_cast,
            proxy_override=proxy_override,
        )
        atomic_write_json(script_path, script)
        atomic_write_json(cast_path, cast)

    mix_cfg = {**DEFAULT_MIX_CONFIG, **(read_json(mix_path) if mix_path.is_file() else {})}
    bgm_src = pick_bgm_for_mood(
        mood=str(script.get("mood") or "suspense_tension"),
        bgm_dir=cfg.bgm_library_dir,
        explicit_bgm=explicit_bgm,
        workspace_root=cfg.workspace_root,
    )

    clips_dir = ep_dir / f"clips_{prov}"
    clips_dir.mkdir(parents=True, exist_ok=True)
    lines = script["lines"]
    line_paths: list[Path] = []

    for idx, ln in enumerate(lines):
        sp = str(ln["speaker"])
        voice_id = str((cast.get(sp) or {}).get("voice_id") or "")
        tts_text = format_tts_text(str(ln["text"]), list(ln.get("tags") or []), provider=prov, speaker=sp)
        clip_path = clips_dir / f"line_{idx:03d}.mp3"
        synthesize_line(
            provider=prov,
            config=cfg,
            voice_id=voice_id,
            tts_text=tts_text,
            out_mp3=clip_path,
            fish_model_override=safe_fish_model or None,
            proxy_override=proxy_override,
        )
        line_paths.append(clip_path)

    out_mp3 = ep_dir / f"ch_{chapter_num:03d}_{prov}.mp3"
    timeline = render_audiobook_mix(
        line_paths=line_paths,
        lines_meta=lines,
        out_mp3=out_mp3,
        bgm_src=bgm_src,
        mix_cfg=mix_cfg,
    )

    qa_report: dict[str, Any] | None = None
    if enable_qa:
        r1 = run_blind_audio_judge(cfg, out_mp3, lines, mix_cfg)
        qa_report = {"round1": r1, "repaired": False}
        score = float(r1.get("overall_score") or 0.0) if not r1.get("skipped") else 10.0
        verdict = str(r1.get("verdict") or "PASS").upper()
        repairs = list(r1.get("line_repairs") or [])[:3]
        mix_repairs = r1.get("mix_repairs") if isinstance(r1.get("mix_repairs"), dict) else {}

        if not r1.get("skipped") and (score < PASS_SCORE_THRESHOLD or verdict == "REPAIR") and (repairs or mix_repairs):
            for rep in repairs:
                try:
                    idx = int(rep["index"])
                except (KeyError, TypeError, ValueError):
                    continue
                if 0 <= idx < len(lines):
                    sp = str(lines[idx]["speaker"])
                    plain, clean_tags, tts_text = sanitize_repair_line(sp, rep, prov, cfg.workspace_root)
                    if plain:
                        voice_id = str((cast.get(sp) or {}).get("voice_id") or "")
                        repaired_clip = clips_dir / f"line_{idx:03d}_qa_fixed.mp3"
                        synthesize_line(
                            provider=prov,
                            config=cfg,
                            voice_id=voice_id,
                            tts_text=tts_text,
                            out_mp3=repaired_clip,
                            fish_model_override=safe_fish_model or None,
                            proxy_override=proxy_override,
                        )
                        line_paths[idx] = repaired_clip
                        lines[idx]["text"] = plain
                        lines[idx]["tags"] = clean_tags

            if mix_repairs:
                for k in ("bgm_volume", "scene_gap_ms", "mute_pad_after_ms"):
                    if k in mix_repairs and mix_repairs[k] is not None:
                        mix_cfg[k] = mix_repairs[k]
                atomic_write_json(mix_path, mix_cfg)

            timeline = render_audiobook_mix(
                line_paths=line_paths,
                lines_meta=lines,
                out_mp3=out_mp3,
                bgm_src=bgm_src,
                mix_cfg=mix_cfg,
            )
            r2 = run_blind_audio_judge(cfg, out_mp3, lines, mix_cfg)
            qa_report["repaired"] = True
            qa_report["round2"] = r2
        atomic_write_json(ep_dir / "qa_report.json", qa_report)

    latest_mp3 = ep_dir / "latest.mp3"
    shutil.copy2(out_mp3, latest_mp3)

    receipt = {
        "project_slug": proj_dir.name,
        "chapter_num": chapter_num,
        "title": script.get("title", f"第{chapter_num}章"),
        "provider": prov,
        "fish_model": safe_fish_model or None,
        "mood": script.get("mood"),
        "line_count": len(lines),
        "character_count": len(cast),
        "duration_sec": timeline["final_duration_sec"],
        "bgm_used": timeline["bgm_used"],
        "output_mp3": str(out_mp3),
        "latest_mp3": str(latest_mp3),
        "episode_dir": str(ep_dir),
        "cast": cast,
        "qa_report": qa_report,
        "rendered_at": utc_now_iso(),
    }
    atomic_write_json(ep_dir / "receipt.json", receipt)
    return receipt


def list_project_audiobooks(proj_dir: Path) -> list[dict[str, Any]]:
    """列出项目下所有已编译或已渲染的有声读物章节。"""
    root = proj_dir / "audiobooks"
    if not root.is_dir():
        return []
    out: list[dict[str, Any]] = []
    for ep_dir in sorted(root.glob("ch_*")):
        if not ep_dir.is_dir():
            continue
        receipt = read_json(ep_dir / "receipt.json") if (ep_dir / "receipt.json").is_file() else {}
        script = read_json(ep_dir / "script.json") if (ep_dir / "script.json").is_file() else {}
        out.append(
            {
                "episode_dir": str(ep_dir),
                "chapter_num": int(receipt.get("chapter_num") or script.get("chapter_num") or 0),
                "title": receipt.get("title") or script.get("title") or ep_dir.name,
                "provider": receipt.get("provider"),
                "duration_sec": receipt.get("duration_sec"),
                "output_mp3": receipt.get("output_mp3"),
                "rendered_at": receipt.get("rendered_at"),
                "has_script": (ep_dir / "script.json").is_file(),
                "has_mp3": bool(receipt.get("output_mp3") and Path(receipt["output_mp3"]).is_file()),
            }
        )
    return out
