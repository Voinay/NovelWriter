"""Compile AI Canvas material and publish V4 through NovelWriter's shared desktop exporter."""

from __future__ import annotations

import hashlib
import io
import json
import re
import shutil
import tarfile
import time
from pathlib import Path
from typing import Any

from novel_writer.asset_stylist import compile_styled_assets
from novel_writer.desktop_asset_export import build_desktop_drama_library
from novel_writer.desktop_episode_export import adapt_desktop_drama_pack
from novel_writer.drama_compiler import compile_episodes_and_shotlists, strip_markdown_for_workbench
from novel_writer.llm import LLMClient
from novel_writer.exceptions import InputValidationError
from novel_writer.native_export import build_aicanvas_project_archive, check_destination, export_snapshot, publish
from novel_writer.music_director import compile_music_pack, maybe_prerender_music_tracks
from novel_writer.storage import (
    atomic_write_json,
    atomic_write_text,
    collect_chapter_titles,
    list_chapter_numbers,
    read_json,
    rebuild_manuscripts,
    utc_now_iso,
)
from novel_writer.voice_director import compile_voice_cast, maybe_prerender_voice_clips

# 严格对齐 `AI-Canvas-tauri/src/services/dramaAssetTransferFormat.ts` 白名单键集合
_AIC_BASE_KEYS = (
    "id", "kind", "name", "key", "summary", "visualNotes", "storyRole", "importance",
    "firstSeen", "appearances", "imageUrl", "confirmed", "createdAt", "updatedAt", "source",
)
_AIC_CHAR_KEYS = (
    "libraryOrder", "aliases", "identity", "ageBand", "gender", "personality", "relationships",
    "wardrobeDefault", "voiceNotes", "referenceImages", "primaryReferenceImageId",
    "avatarReferenceImageId", "avatarCrop", "voiceClips", "primaryVoiceClipId", "actions", "weaponIds",
)
_AIC_SCENE_KEYS = ("referenceImages", "primaryReferenceImageId", "placeType", "timeOfDay", "atmosphere", "spatialNotes")
_AIC_PROP_KEYS = ("referenceImages", "primaryReferenceImageId", "ownerName", "category", "significance", "propType")
_AIC_REF_KEYS = ("id", "kind", "imageUrl", "prompt", "createdAt", "updatedAt")
_AIC_VREF_KEYS = ("id", "label", "imageUrl", "prompt", "createdAt", "updatedAt")
_AIC_VOICE_KEYS = ("id", "kind", "label", "audioUrl", "transcript", "durationSec", "createdAt", "updatedAt")
_AIC_ACTION_KEYS = ("id", "category", "customCategory", "name", "prompt", "media", "createdAt", "updatedAt")


def _pick_keys(src: dict[str, Any], allowed: tuple[str, ...]) -> dict[str, Any]:
    return {k: src[k] for k in allowed if k in src and src[k] is not None}


def _detach_transfer_mentions(text: str) -> str:
    """对齐 `detachDramaAssetTransferMentions`，防止 `.aicassets` 文本内带未转义 `@drama{` 导致导入脱钩变化。"""
    s = re.sub(r"@(?:drama)?\{[^:}]*:([^}]*)\}", r"\1", str(text or ""))
    return re.sub(r"@(?=(?:asset|drama|wf|refmod|skill|model|image)?\{)", "＠", s)


def _sanitize_asset_for_aicassets(asset: dict[str, Any]) -> dict[str, Any]:
    kind = str(asset.get("kind"))
    extra = _AIC_CHAR_KEYS if kind == "character" else (_AIC_SCENE_KEYS if kind == "scene" else _AIC_PROP_KEYS)
    clean = _pick_keys(asset, _AIC_BASE_KEYS + extra)
    for k, v in list(clean.items()):
        if isinstance(v, str) and k not in ("id", "kind", "importance", "source", "imageUrl", "propType", "primaryReferenceImageId", "avatarReferenceImageId", "primaryVoiceClipId"):
            clean[k] = _detach_transfer_mentions(v)

    if kind == "prop" and clean.get("propType") != "weapon":
        clean.pop("propType", None)

    if kind == "character":
        clean["referenceImages"] = [_pick_keys(r, _AIC_REF_KEYS) for r in (clean.get("referenceImages") or []) if r.get("imageUrl")]
        clean["voiceClips"] = [_pick_keys(vc, _AIC_VOICE_KEYS) for vc in (clean.get("voiceClips") or []) if vc.get("audioUrl")]
        clean["actions"] = [
            {**_pick_keys(act, _AIC_ACTION_KEYS), "media": [m for m in (act.get("media") or []) if m.get("url")]}
            for act in (clean.get("actions") or [])
        ]
        if not clean["referenceImages"]:
            clean.pop("primaryReferenceImageId", None)
            clean.pop("avatarReferenceImageId", None)
            clean.pop("avatarCrop", None)
        if not clean["voiceClips"]:
            clean.pop("primaryVoiceClipId", None)
    else:
        clean["referenceImages"] = [_pick_keys(r, _AIC_VREF_KEYS) for r in (clean.get("referenceImages") or []) if r.get("imageUrl")]
        if not clean["referenceImages"]:
            clean.pop("primaryReferenceImageId", None)

    return clean


def _tar_add_bytes(tar: tarfile.TarFile, arcname: str, data: bytes, mtime: int) -> None:
    info = tarfile.TarInfo(name=arcname.replace("\\", "/").lstrip("/"))
    info.size = len(data)
    info.mtime = mtime
    info.mode = 0o644
    info.type = tarfile.REGTYPE
    tar.addfile(info, io.BytesIO(data))


def _project_voice_audio(voices_root: Path, path: Path) -> tuple[str, bytes] | None:
    """Read a project-owned sample using the same formats and size cap as the desktop upload."""
    max_bytes = 25 * 1024 * 1024
    try:
        source = path.resolve(strict=True)
        ext = source.suffix.lower()
        if not source.is_relative_to(voices_root) or ext not in {".wav", ".mp3", ".m4a"} or not source.is_file():
            return None
        with source.open("rb") as stream:
            data = stream.read(max_bytes + 1)
    except (OSError, ValueError):
        return None
    return (f"media/voice-{hashlib.sha256(data).hexdigest()}{ext}", data) if 0 < len(data) <= max_bytes else None


def _voice_object(value: Any) -> dict[str, Any]:
    return value if isinstance(value, dict) else {}


def _voice_sample_clips(voice: dict[str, Any]) -> list[dict[str, Any]]:
    samples = _voice_object(voice.get("voice_samples"))
    emotions = samples.get("emotion_clips")
    return [clip for clip in [samples.get("primary_timbre"), *(emotions if isinstance(emotions, list) else [])]
            if isinstance(clip, dict)]


def _read_saved_voice_cast(path: Path) -> dict[str, Any]:
    saved = _voice_object(read_json(path))
    entries = saved.get("characters")
    if not isinstance(entries, list):
        return saved | {"characters": []}
    characters = []
    for entry in entries:
        if not isinstance(entry, dict):
            continue
        name = entry.get("name")
        if not isinstance(name, str) or not name.strip():
            name = entry.get("character_name")
        if not isinstance(name, str) or not name.strip():
            continue
        samples = _voice_object(entry.get("voice_samples"))
        emotions = samples.get("emotion_clips")
        characters.append(entry | {
            "name": name.strip(),
            "minimax_speech_2_8": _voice_object(entry.get("minimax_speech_2_8")),
            "doubao_tts_2_0": _voice_object(entry.get("doubao_tts_2_0")),
            "voice_samples": samples | {
                "primary_timbre": _voice_object(samples.get("primary_timbre")),
                "emotion_clips": [clip for clip in emotions if isinstance(clip, dict)] if isinstance(emotions, list) else [],
            },
        })
    return saved | {"characters": characters}


def build_aicassets_archive(
    archive_path: Path,
    series_title: str,
    drama_library: dict[str, Any],
    voice_cast: dict[str, Any] | None = None,
    *,
    project_dir: Path | None = None,
) -> dict[str, Any]:
    """
    构建原生 `<slug>.aicassets` 归档（`ai-canvas-creative-assets` v1 标准 `tar.gz`）。
    若角色已有预合成音频文件，自动注册为 `aicasset-media:<id>` 并封装至 `assets/media/`。
    """
    now_ms = int(time.time() * 1000)
    now_sec = int(time.time())
    media_entries: list[dict[str, Any]] = []
    media_blobs: dict[str, bytes] = {}

    # 建立角色预渲染语音索引
    voices_root = project_dir.resolve() / "drama" / "voices" if project_dir is not None else None
    prerendered_voices_by_char: dict[str, list[dict[str, Any]]] = {}
    for vc in (voice_cast or {}).get("characters") or []:
        cid = str(vc.get("character_id") or "")
        for clip in [c for c in _voice_sample_clips(vc) if c.get("prerendered_file")]:
            fp = Path(str(clip["prerendered_file"]))
            read = _project_voice_audio(voices_root, project_dir / fp) if voices_root is not None and project_dir is not None else None
            if project_dir is not None and read is None:
                continue
            if read is not None or (fp.is_file() and fp.stat().st_size > 0):
                raw_bytes = read[1] if read is not None else fp.read_bytes()
                mid = f"media-{clip['clip_id']}"
                ext = (Path(read[0]) if read is not None else fp).suffix.lstrip(".").lower() or "mp3"
                rel_media_path = f"media/{mid}.{ext}"
                sha = hashlib.sha256(raw_bytes).hexdigest()
                media_entries.append(
                    {
                        "id": mid,
                        "kind": "audio",
                        "path": rel_media_path,
                        "bytes": len(raw_bytes),
                        "sha256": sha,
                    }
                )
                media_blobs[f"assets/{rel_media_path}"] = raw_bytes
                prerendered_voices_by_char.setdefault(cid, []).append(
                    {
                        "id": str(clip["clip_id"]),
                        "kind": str(clip.get("kind") or "timbre"),
                        "label": str(clip.get("label") or "角色声音"),
                        "audioUrl": f"aicasset-media:{mid}",
                        "transcript": str(clip.get("transcript") or "试音台词"),
                        "durationSec": float(clip.get("duration_sec") or 5.0),
                        "createdAt": now_ms,
                        "updatedAt": now_ms,
                    }
                )

    raw_all_assets: list[dict[str, Any]] = []
    # 武器道具排在角色前（对齐 AI-Canvas 武器依赖顺序习惯）
    for pr in drama_library.get("props") or []:
        raw_all_assets.append(_sanitize_asset_for_aicassets(dict(pr)))
    for sc in drama_library.get("scenes") or []:
        raw_all_assets.append(_sanitize_asset_for_aicassets(dict(sc)))
    for ch in drama_library.get("characters") or []:
        ch_copy = dict(ch)
        v_clips = prerendered_voices_by_char.get(str(ch_copy.get("id")), [])
        if v_clips:
            ch_copy["voiceClips"] = v_clips
            ch_copy["primaryVoiceClipId"] = v_clips[0]["id"]
        raw_all_assets.append(_sanitize_asset_for_aicassets(ch_copy))

    transfer_doc = {
        "format": "ai-canvas-creative-assets",
        "version": 1,
        "exportedAt": now_ms,
        "name": series_title[:120],
        "assets": raw_all_assets,
        "media": media_entries,
    }
    manifest_bytes = json.dumps(transfer_doc, ensure_ascii=False, indent=2).encode("utf-8")

    archive_path.parent.mkdir(parents=True, exist_ok=True)
    tmp_path = archive_path.with_suffix(".aicassets.tmp")
    with tarfile.open(tmp_path, mode="w:gz") as tar:
        _tar_add_bytes(tar, "manifest.json", manifest_bytes, now_sec)
        for arc_path, blob in sorted(media_blobs.items()):
            _tar_add_bytes(tar, arc_path, blob, now_sec)
    tmp_path.replace(archive_path)

    return {
        "archive_path": str(archive_path),
        "asset_count": len(raw_all_assets),
        "media_count": len(media_entries),
        "archive_bytes": archive_path.stat().st_size,
    }


def compile_production_pack(
    client: LLMClient | None,
    proj_dir: Path,
    chapter_nums: list[int] | None = None,
    prerender_audio: bool = False,
    *,
    voice_cast: dict[str, Any] | None = None,
    reuse_cached_design: bool = False,
) -> dict[str, Any]:
    """
    一键运行上游工业化视听编译流水线：
    Voice Casting (字节+MiniMax) → Asset Styling (人物4:5/场景四视图/#808080道具) → Episode & 15s Multi-Cut Compiler → Dual-Direction Suno/MiniMax BGM Pack。
    """
    bible = read_json(proj_dir / "story_bible.json") if (proj_dir / "story_bible.json").exists() else {"series_title": proj_dir.name}
    greenlight_card = read_json(proj_dir / "greenlight_card.json") if (proj_dir / "greenlight_card.json").exists() else None
    ledgers = sorted((proj_dir / "state").glob("rolling_ledger_*.json"))
    latest_ledger = read_json(ledgers[-1]) if ledgers else None

    series_id = f"series-{proj_dir.name}"
    if voice_cast is None:
        voice_cast = compile_voice_cast(client, proj_dir, bible)
    saved_assets = proj_dir / "drama/styled_assets.json"
    if reuse_cached_design and saved_assets.exists():
        styled_assets = read_json(saved_assets)
        if not styled_assets.get("ai_canvas_drama_library"):
            styled_assets["ai_canvas_drama_library"] = build_desktop_drama_library(
                styled_assets, series_title=str(bible.get("series_title") or proj_dir.name), now_ms=int(time.time() * 1000),
            )
    else:
        styled_assets = compile_styled_assets(client, proj_dir, bible, voice_cast=voice_cast, greenlight_card=greenlight_card, latest_ledger=latest_ledger)
    drama_pack = compile_episodes_and_shotlists(
        client,
        proj_dir,
        bible,
        styled_assets=styled_assets,
        voice_cast=voice_cast,
        chapter_nums=chapter_nums,
        series_id=series_id,
    )
    ep_meta = [{"episode_num": e["episode_num"], "title": e["title"], "target_duration_sec": e["target_duration_sec"]} for e in drama_pack["episodes"]]
    saved_music = proj_dir / "drama/music_pack.json"
    if reuse_cached_design and saved_music.exists():
        music_pack = read_json(saved_music)
    else:
        music_pack = compile_music_pack(client, proj_dir, bible, episodes_meta=ep_meta, voice_cast=voice_cast)

    prerender_receipts: dict[str, Any] = {}
    if prerender_audio:
        v_rec = maybe_prerender_voice_clips(voice_cast, proj_dir / "drama" / "voices")
        m_rec = maybe_prerender_music_tracks(music_pack, proj_dir / "drama" / "bgm", direction_filter="ALL")
        atomic_write_json(proj_dir / "drama" / "voice_casting.json", voice_cast)
        atomic_write_json(proj_dir / "drama" / "music_pack.json", music_pack)
        prerender_receipts = {"voices": v_rec, "bgm": m_rec}

    return {
        "series_id": series_id,
        "voice_cast": voice_cast,
        "styled_assets": styled_assets,
        "drama_pack": drama_pack,
        "music_pack": music_pack,
        "prerender_receipts": prerender_receipts,
    }


def export_ai_canvas_bundle(
    proj_dir: Path,
    out_dir: Path | None = None,
    prerender_audio: bool = False,
    *,
    native_project: bool = False,
) -> dict[str, Any]:
    """Publish V4 with the desktop revision journal. Custom outputs get their own snapshot."""
    project = proj_dir.resolve()
    default = project / "exports/ai_canvas"
    target = out_dir.resolve() if out_dir else default
    check_destination(target)
    if target != default:
        return export_snapshot(project, target, _export_bundle,
                               prerender_audio=prerender_audio, native_project=native_project)
    return _export_bundle(project, prerender_audio=prerender_audio, native_project=native_project)


def _export_bundle(proj_dir: Path, *, prerender_audio: bool, native_project: bool) -> dict[str, Any]:
    target = proj_dir / "exports/ai_canvas"
    if target.resolve() != target or any(path.is_symlink() for path in target.glob("*")):
        raise InputValidationError("导出目录中存在符号链接，已停止写入。")
    manuscripts_out = target / "manuscripts"
    chapters_out = target / "chapters"
    episodes_out_dir = target / "episodes"
    for folder in (manuscripts_out, chapters_out, episodes_out_dir):
        if any(p.is_symlink() for p in folder.glob("*")):
            raise InputValidationError("导出子目录中存在符号链接，已停止写入。")
    manuscripts_out.mkdir(parents=True, exist_ok=True)
    chapters_out.mkdir(parents=True, exist_ok=True)
    episodes_out_dir.mkdir(parents=True, exist_ok=True)

    manuscripts = rebuild_manuscripts(proj_dir)
    nums = list_chapter_numbers(proj_dir)
    titles = collect_chapter_titles(proj_dir)

    chapter_index: list[dict[str, Any]] = []
    plain_novel_parts: list[str] = []
    for n in nums:
        src_ch = proj_dir / "chapters" / f"ch_{n:03d}.md"
        dst_ch = chapters_out / f"CH{n:03d}.txt"
        txt = src_ch.read_text(encoding="utf-8").strip()
        dst_ch.write_text(txt + "\n", encoding="utf-8")
        t_name = titles.get(n, f"第{n}章")
        plain_novel_parts.append(f"第{n}章 《{t_name}》\n\n{strip_markdown_for_workbench(txt)}")
        chapter_index.append(
            {
                "chapter_num": n,
                "title": t_name,
                "char_count": len(txt.replace("\n", "").strip()),
                "file": f"chapters/CH{n:03d}.txt",
            }
        )

    novel_plain_text = "\n\n\n".join(plain_novel_parts).strip() or f"《{proj_dir.name}》原著正文待补充"
    atomic_write_text(manuscripts_out / "原文.txt", novel_plain_text + "\n")
    for p in (proj_dir / "manuscripts").glob("*.txt"):
        if p.name != "原文.txt":
            shutil.copy2(p, manuscripts_out / p.name)

    bible = read_json(proj_dir / "story_bible.json") if (proj_dir / "story_bible.json").exists() else {}
    greenlight_card = read_json(proj_dir / "greenlight_card.json") if (proj_dir / "greenlight_card.json").exists() else None
    series_title = str((bible.get("series_title") if isinstance(bible, dict) else None) or proj_dir.name)
    series_id = f"series-{proj_dir.name}"

    if bible:
        atomic_write_json(target / "story_bible.json", bible)
    if greenlight_card:
        atomic_write_json(target / "greenlight_card.json", greenlight_card)

    ledgers = sorted((proj_dir / "state").glob("rolling_ledger_*.json"))
    latest_ledger_name = None
    if ledgers:
        shutil.copy2(ledgers[-1], target / "latest_rolling_ledger.json")
        latest_ledger_name = "latest_rolling_ledger.json"

    drama_dir = proj_dir / "drama"
    cast_path = drama_dir / "voice_casting.json"
    if (drama_dir / "drama_pack.json").exists():
        # Never replace a saved screenplay because an optional asset, voice or music file is absent.
        voice_cast = _read_saved_voice_cast(cast_path) if cast_path.exists() else {"characters": []}
        asset_path = drama_dir / "styled_assets.json"
        styled_assets = read_json(asset_path) if asset_path.exists() else {}
        drama_pack = read_json(drama_dir / "drama_pack.json")
        music_path = drama_dir / "music_pack.json"
        music_pack = read_json(music_path) if music_path.exists() else {"directions": []}
        drama_library = styled_assets.get("ai_canvas_drama_library")
        needs_asset_library = not isinstance(drama_library, dict) or not drama_library
        if needs_asset_library:
            drama_library = build_desktop_drama_library(
                styled_assets, series_title=series_title, now_ms=int(time.time() * 1000),
            )
            styled_assets = {**styled_assets, "ai_canvas_drama_library": drama_library}
        graph = drama_pack.get("story_graph")
        if needs_asset_library or not isinstance(graph, dict) or not graph:
            drama_pack = adapt_desktop_drama_pack(drama_pack, drama_library, series_id)
        if prerender_audio:
            maybe_prerender_voice_clips(voice_cast, drama_dir / "voices")
            maybe_prerender_music_tracks(music_pack, drama_dir / "bgm", direction_filter="ALL")
            atomic_write_json(cast_path, voice_cast)
            atomic_write_json(drama_dir / "music_pack.json", music_pack)
    elif any(drama_dir.glob("*audit_pending*draft*.json")):
        raise InputValidationError("仅有待审草稿，请先完成分集终审。")
    else:
        existing_cast = _read_saved_voice_cast(cast_path) if cast_path.exists() else None
        compiled = compile_production_pack(
            client=None, proj_dir=proj_dir, prerender_audio=prerender_audio,
            voice_cast=existing_cast if existing_cast and existing_cast.get("characters") else None,
            reuse_cached_design=True,
        )
        voice_cast = compiled["voice_cast"]
        styled_assets = compiled["styled_assets"]
        drama_pack = compiled["drama_pack"]
        music_pack = compiled["music_pack"]

    # 写出明文制片 JSON 与分集 TXT
    atomic_write_json(target / "voice_casting.json", voice_cast)
    atomic_write_json(target / "styled_assets.json", styled_assets)
    atomic_write_json(target / "drama_pack.json", drama_pack)
    atomic_write_json(target / "story_graph.json", drama_pack["story_graph"])
    atomic_write_json(target / "bgm_suno_minimax_pack.json", music_pack)

    for ep in drama_pack.get("episodes") or []:
        ep_fname = str(ep["manuscript_file_name"])
        if not ep_fname.endswith(".txt") or "/" in ep_fname or "\\" in ep_fname:
            raise InputValidationError("无效的分集文本文件名。")
        atomic_write_text(manuscripts_out / ep_fname, str(ep["episode_script"]).strip() + "\n")
        atomic_write_json(episodes_out_dir / f"EP{int(ep['episode_num']):03d}_shotlist.json", ep)

    receipt = publish(proj_dir, native=native_project)
    native_path = receipt.get("nativeProjectPath")
    drama_lib = styled_assets["ai_canvas_drama_library"]
    assets_manifest = {
        "schema_version": "ai-canvas-bridge/2.0",
        "exported_at": utc_now_iso(),
        "project_slug": proj_dir.name,
        "series_title": series_title,
        "genre_and_tone": bible.get("genre_and_tone", "") if isinstance(bible, dict) else "",
        "chapter_count": len(nums),
        "episode_count": len(drama_pack.get("episodes") or []),
        "native_archives": {
            "aicanvas_project_pack": f"{proj_dir.name}.aicanvas",
            "aicanvas_format_version": 4,
            "native_project": Path(native_path).relative_to(target).as_posix() if native_path else None,
            "aicassets_library_pack": f"{proj_dir.name}.aicassets",
        },
        "bgm_directions": [
            {
                "direction_id": d["direction_id"],
                "direction_name": d["direction_name"],
                "instrumental_beds_count": len(d.get("pure_instrumental_beds") or []),
                "scene_cues_count": len(d.get("episode_scene_cues") or []),
                "character_vocal_songs_count": len(d.get("character_vocal_songs") or []),
            }
            for d in (music_pack.get("directions") or [])
        ],
        "chapters": chapter_index,
        "characters": drama_lib.get("characters", []),
        "reusable_scenes": drama_lib.get("scenes", []),
        "signature_props": drama_lib.get("props", []),
        "voice_casting_file": "voice_casting.json",
        "bgm_pack_file": "bgm_suno_minimax_pack.json",
        "story_graph_file": "story_graph.json",
        "latest_ledger": latest_ledger_name,
        "manuscripts": [p.name for p in sorted(manuscripts_out.glob("*.txt"))],
    }
    manifest_path = target / "assets_manifest.json"
    atomic_write_json(manifest_path, assets_manifest)
    return {
        "export_dir": str(target),
        "manifest_path": str(manifest_path),
        "aicanvas_archive": receipt["aicanvasPath"],
        "aicanvas_format_version": 4,
        "native_project_path": native_path,
        "archive_sha256": receipt["archiveSha256"],
        "aicassets_archive": receipt["aicassetsPath"],
        "chapter_count": len(nums),
        "episode_count": len(drama_pack.get("episodes") or []),
        "asset_count": receipt["assetCount"],
        "bgm_direction_count": len(music_pack.get("directions") or []),
        "manuscripts_rebuilt": manuscripts,
    }
