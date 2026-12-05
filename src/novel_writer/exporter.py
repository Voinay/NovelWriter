"""
exporter.py
Plan #5：`AI-Canvas` 深度融合全剧制片母包导出器（`ai-canvas-bridge/2.0`）。

一键导出三层交付物，实现“导入 AI-Canvas 后零手写、零连线傻瓜出视频”：
1. `<slug>.aicanvas`（`AI-Canvas` 原生整剧项目包，`formatVersion: 2` 标准 `tar.gz`）：
   - 含原著纯文本 `assets/manuscripts/原文.txt`、分集剧本 `assets/manuscripts/EP00X.txt`、`outline-documents/` 音乐与配音导演手册；
   - 含全剧 `dramaAssets`（人物/场景/道具及武器绑定）与 `series.storyGraph` 跨集关系图谱；
   - 每集画布已自动排好三区节点矩阵并完成连线：① 资产一键定妆生图区（绑好 `dramaAssetId`，生成自动回填卡片）与角色 TTS 试音区（预填精确字节/MiniMax `voice_id`）；② 剧本快照 → `ai-shotlist` 分镜表 → `15秒原生多切视频生成节点`（已带 `无字幕，无BGM`、`@drama` 胶囊、逐句情绪括号与无台词静音锁）；③ 方向 A / 方向 B 两套可选 BGM 音乐生成节点（纯音乐底床 + 剧情卡点情景乐 + 融入角色音色演唱曲）。
2. `<slug>.aicassets`（`AI-Canvas` 原生独立创作资产包，`ai-canvas-creative-assets v1` 标准 `tar.gz`）：
   - 100% 遵循 `dramaAssetTransferFormat.ts` 字段白名单与 `aicasset-media:` SHA-256 摘要校验，支持跨项目/全局库一键导入。
3. 明文可检视目录（`exports/ai_canvas/`）：
   - `assets_manifest.json`、`bgm_suno_minimax_pack.json`、`voice_casting.json`、`styled_assets.json`、`drama_pack.json`、`story_graph.json`、`manuscripts/`、`chapters/`。
"""

from __future__ import annotations

import hashlib
import io
import json
import math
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


def _project_character_voices(
    card: dict[str, Any], voice: dict[str, Any], project_dir: Path | None, now_ms: int, assets: dict[str, bytes],
) -> dict[str, Any]:
    """Project archives locate audio by relativePath instead of the asset-transfer token."""
    card = dict(card)
    minimax = _voice_object(voice.get("minimax_speech_2_8"))
    notes = (
        voice.get("voice_design_prompt"), minimax.get("voice_design_prompt"), voice.get("voice_notes"),
        voice.get("voiceNotes"), card.get("voiceNotes"), voice.get("speech_style"),
    )
    clean_notes = (note.replace("\x00", "") for note in notes if isinstance(note, str))
    prompt = next((note for note in clean_notes if note.strip()), None)
    if prompt is not None:
        card["voiceNotes"] = prompt.encode("utf-8")[:65536].decode("utf-8", errors="ignore")
    if project_dir is None:
        return card

    voices_root = project_dir.resolve() / "drama" / "voices"
    reference = _voice_object(voice.get("local_reference_audio"))
    reference_path = reference.get("rel_path")
    sources = []
    reference_clip_id = f"clip-{card['id']}-ref"
    if isinstance(reference_path, str) and reference_path and not Path(reference_path).is_absolute():
        file_name = str(reference.get("file_name") or "角色参考声纹").replace("\\", "/").rsplit("/", 1)[-1]
        sources.append(({
            "clip_id": reference_clip_id, "kind": "timbre",
            "label": file_name, "transcript": reference.get("transcript") or "角色参考干声",
            "duration_sec": reference.get("duration_sec"),
        }, reference_path))
    sources.extend((clip, clip["prerendered_file"]) for clip in _voice_sample_clips(voice)
                   if isinstance(clip.get("prerendered_file"), str))
    packed: dict[str, dict[str, Any]] = {}
    for clip, path in sources:
        clip_id = clip.get("clip_id")
        if not isinstance(clip_id, str) or not clip_id or clip_id in packed:
            continue
        audio = _project_voice_audio(voices_root, project_dir / path)
        if audio is None:
            continue
        relative_path, data = audio
        assets.setdefault(f"assets/{relative_path}", data)
        duration = clip.get("duration_sec")
        packed[clip_id] = {
            "id": clip_id, "kind": clip.get("kind") or "timbre", "label": str(clip.get("label") or "角色声音"),
            "relativePath": relative_path, "transcript": str(clip.get("transcript") or ""),
            "createdAt": now_ms, "updatedAt": now_ms,
        }
        if isinstance(duration, (int, float)) and not isinstance(duration, bool) and 0 < duration < math.inf:
            packed[clip_id]["durationSec"] = duration
    if packed:
        existing = [clip for clip in card.get("voiceClips") or [] if clip.get("id") not in packed]
        card["voiceClips"] = list(packed.values()) + existing
        if reference_clip_id in packed or not any(clip.get("id") == card.get("primaryVoiceClipId") for clip in existing):
            card["primaryVoiceClipId"] = next(iter(packed))
    return card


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


def _build_master_setup_canvas(
    styled_assets: dict[str, Any],
    voice_cast: dict[str, Any],
    music_pack: dict[str, Any],
) -> tuple[list[dict[str, Any]], list[dict[str, Any]]]:
    """
    在根剧集主画布上预排好【全剧角色 4:5 定妆节点 + 场景四视图节点 + 灰底道具节点 + 字节/MiniMax 试音节点 + 双方向主题曲节点】。
    所有生图节点均已预绑 `dramaAssetId` 与 `dramaAssetKind`：用户在 AI-Canvas 中框选点击生成后，产物自动回填进全剧资产库！
    """
    nodes: list[dict[str, Any]] = []
    edges: list[dict[str, Any]] = []
    disp_id = 10

    # Row 1: 人物 4:5 五格定妆生图节点 + 对应角色 Speech 2.8 / Doubao 主音色干声节点
    voice_by_cid = {str(v.get("character_id")): v for v in (voice_cast.get("characters") or [])}
    for idx, cs in enumerate(styled_assets.get("character_sheets") or []):
        x = 80 + idx * 380
        img_nid = f"node-master-char-img-{idx + 1:02d}"
        nodes.append(
            {
                "id": img_nid,
                "type": "ai-image",
                "position": {"x": x, "y": 80},
                "data": {
                    "type": "ai-image",
                    "displayId": disp_id,
                    "label": f"人物定妆·{cs['name']} (4:5五格)",
                    "role": "generator",
                    "status": "idle",
                    "dramaAssetId": cs["asset_id"],
                    "dramaAssetKind": "character",
                    "aspectRatio": cs.get("aspect_ratio", "4:5"),
                    "imageSize": "2K",
                    "prompt": cs["primary_sheet_prompt"],
                    "nodeWidth": 320,
                    "nodeHeight": 400,
                },
            }
        )
        disp_id += 1

        vc = voice_by_cid.get(str(cs["asset_id"]))
        if vc:
            mm = _voice_object(vc.get("minimax_speech_2_8"))
            timbre = _voice_object(_voice_object(vc.get("voice_samples")).get("primary_timbre"))
            tts_nid = f"node-master-char-tts-{idx + 1:02d}"
            nodes.append(
                {
                    "id": tts_nid,
                    "type": "ai-audio",
                    "position": {"x": x, "y": 530},
                    "data": {
                        "type": "ai-audio",
                        "displayId": disp_id,
                        "label": f"角色主音色·{cs['name']} ({mm.get('voice_id', 'male-qn-qingse')})",
                        "role": "generator",
                        "status": "idle",
                        "audioPurpose": "speech",
                        "provider": "minimax",
                        "model": "speech-2.8-hd",
                        "audioVoice": mm.get("voice_id", "male-qn-qingse"),
                        "audioFormat": "mp3",
                        "audioSpeed": float(mm.get("speed", 1.0)),
                        "prompt": str(timbre.get("transcript") or f"我是{cs['name']}。"),
                        "nodeWidth": 320,
                        "nodeHeight": 200,
                    },
                }
            )
            disp_id += 1

    # Row 2: 场景四视图空间锚点生图节点
    for idx, ss in enumerate(styled_assets.get("scene_sheets") or []):
        x = 80 + idx * 420
        nodes.append(
            {
                "id": f"node-master-scene-img-{idx + 1:02d}",
                "type": "ai-image",
                "position": {"x": x, "y": 800},
                "data": {
                    "type": "ai-image",
                    "displayId": disp_id,
                    "label": f"场景四视图·{ss['name']}",
                    "role": "generator",
                    "status": "idle",
                    "dramaAssetId": ss["asset_id"],
                    "dramaAssetKind": "scene",
                    "aspectRatio": "16:9",
                    "imageSize": "2K",
                    "prompt": ss["four_view_prompt"],
                    "nodeWidth": 360,
                    "nodeHeight": 240,
                },
            }
        )
        disp_id += 1

    # Row 3: 道具/手持武器定妆生图节点（透明/发光物自动锁定 #808080 灰底）
    for idx, ps in enumerate(styled_assets.get("prop_sheets") or []):
        x = 80 + idx * 340
        nodes.append(
            {
                "id": f"node-master-prop-img-{idx + 1:02d}",
                "type": "ai-image",
                "position": {"x": x, "y": 1120},
                "data": {
                    "type": "ai-image",
                    "displayId": disp_id,
                    "label": f"道具定妆·{ps['name']}" + (" [#808080灰底]" if ps.get("neutral_gray_808080_required") else ""),
                    "role": "generator",
                    "status": "idle",
                    "dramaAssetId": ps["asset_id"],
                    "dramaAssetKind": "prop",
                    "aspectRatio": "1:1",
                    "imageSize": "2K",
                    "prompt": ps["image_generation_prompt"],
                    "nodeWidth": 280,
                    "nodeHeight": 280,
                },
            }
        )
        disp_id += 1

    # Row 4: 全剧双可选方向（Direction A / B）纯音乐底床 + 融入角色音色演唱主题曲节点
    for d_idx, d in enumerate(music_pack.get("directions") or []):
        base_y = 1480 + d_idx * 300
        dir_id = str(d.get("direction_id") or ("A" if d_idx == 0 else "B"))
        tracks = [*(d.get("pure_instrumental_beds") or []), *(d.get("character_vocal_songs") or [])]
        for t_idx, trk in enumerate(tracks):
            spec = trk.get("ai_canvas_audio_node") or {}
            nodes.append(
                {
                    "id": f"node-master-bgm-{dir_id.lower()}-{t_idx + 1:02d}",
                    "type": "ai-audio",
                    "position": {"x": 80 + t_idx * 380, "y": base_y},
                    "data": {
                        "type": "ai-audio",
                        "displayId": disp_id,
                        "label": f"[BGM方向{dir_id}] {trk.get('title', '配乐')}",
                        "role": "generator",
                        "status": "idle",
                        **spec,
                        "nodeWidth": 340,
                        "nodeHeight": 230,
                    },
                }
            )
            disp_id += 1

    return nodes, edges


def _build_episode_canvas(
    ep: dict[str, Any],
    music_pack: dict[str, Any],
) -> tuple[list[dict[str, Any]], list[dict[str, Any]]]:
    """
    为每一集构建“一键傻瓜出视频”预排线画布：
    1. `source-text`（本集剧本快照）──► `ai-shotlist`（本集完整分镜表）；
    2. `ai-shotlist` ──► `6~8` 个 `ai-video`（15秒原生多切音画一体视频节点，带 `shotlistProductionSource` 生成后自动回填分镜表成片列！）；
    3. 底部附带本集专属【BGM 方向 A】与【BGM 方向 B】情景卡点配乐生成节点。
    """
    ep_id = str(ep["episode_id"])
    ep_no = int(ep["episode_num"])
    src_nid = f"node-{ep_id}-script-src"
    shotlist_nid = f"node-{ep_id}-shotlist"

    nodes: list[dict[str, Any]] = [
        {
            "id": src_nid,
            "type": "source-text",
            "position": {"x": 80, "y": 80},
            "data": {
                "type": "source-text",
                "displayId": 1,
                "label": f"第{ep_no}集《{ep['title']}》剧本快照",
                "role": "source",
                "output": ep["episode_script"],
                "status": "success",
                "nodeWidth": 340,
                "nodeHeight": 360,
            },
        },
        {
            "id": shotlist_nid,
            "type": "ai-shotlist",
            "position": {"x": 480, "y": 80},
            "data": {
                "type": "ai-shotlist",
                "displayId": 2,
                "label": f"第{ep_no}集《{ep['title']}》分镜表",
                "role": "generator",
                "status": "success",
                "prompt": f"改编自@{src_nid}的15秒原生多切分镜表",
                "shotlistRows": ep["shotlist_rows"],
                "shotlistColumns": [
                    "shotNo", "frame", "video", "shotSize", "camera",
                    "content", "dialogue", "audio", "transition", "duration", "note",
                ],
                "shotlistScriptSource": {"episodeId": ep_id, "nodeId": src_nid},
                "nodeWidth": 1880,
                "nodeHeight": 580,
            },
        },
    ]
    edges: list[dict[str, Any]] = [
        {
            "id": f"edge-{ep_id}-src-to-shotlist",
            "source": src_nid,
            "target": shotlist_nid,
            "sourceHandle": "right",
            "targetHandle": "left",
        }
    ]

    disp_id = 10
    for idx, blk in enumerate(ep.get("video_15s_blocks") or []):
        vid_nid = f"node-{ep_id}-video-{idx + 1:02d}"
        dur = int(blk.get("duration_sec") or 15)
        nodes.append(
            {
                "id": vid_nid,
                "type": "ai-video",
                "position": {"x": 80 + idx * 380, "y": 740},
                "data": {
                    "type": "ai-video",
                    "displayId": disp_id,
                    "label": f"EP{ep_no:02d}·第{blk['block_no']}段 ({dur}s多切直出)",
                    "role": "generator",
                    "status": "idle",
                    "prompt": blk["prompt"],
                    "seedanceRatio": blk.get("aspect_ratio") or ep.get("aspect_ratio") or "9:16",
                    "seedanceResolution": "1080p",
                    "seedanceDuration": dur,
                    "generateAudio": True,
                    "shotlistProductionSource": {
                        "nodeId": shotlist_nid,
                        "rowId": blk["row_id"],
                        "kind": "video",
                        "durationSync": "auto",
                    },
                    "nodeWidth": 340,
                    "nodeHeight": 420,
                },
            }
        )
        edges.append(
            {
                "id": f"edge-{ep_id}-shot-to-vid-{idx + 1:02d}",
                "source": shotlist_nid,
                "target": vid_nid,
                "sourceHandle": "right",
                "targetHandle": "left",
            }
        )
        disp_id += 1

    # 本集专属 BGM 方向 A vs 方向 B 情景卡点音乐节点
    for d_idx, d in enumerate(music_pack.get("directions") or []):
        dir_id = str(d.get("direction_id") or ("A" if d_idx == 0 else "B"))
        ep_cues = [c for c in (d.get("episode_scene_cues") or []) if int(c.get("episode_num", 0)) == ep_no]
        for c_idx, cue in enumerate(ep_cues):
            spec = cue.get("ai_canvas_audio_node") or {}
            nodes.append(
                {
                    "id": f"node-{ep_id}-bgm-{dir_id.lower()}-{c_idx + 1:02d}",
                    "type": "ai-audio",
                    "position": {"x": 80 + (d_idx * 3 + c_idx) * 380, "y": 1240},
                    "data": {
                        "type": "ai-audio",
                        "displayId": disp_id,
                        "label": f"[可选BGM方向{dir_id}] {cue.get('title', '情景配乐')}",
                        "role": "generator",
                        "status": "idle",
                        **spec,
                        "nodeWidth": 340,
                        "nodeHeight": 230,
                    },
                }
            )
            disp_id += 1

    return nodes, edges


def _render_director_guide_markdown(music_pack: dict[str, Any], voice_cast: dict[str, Any]) -> str:
    lines = [
        f"# 《{music_pack.get('series_title', '')}》AI-Canvas 双方向配乐与角色音色执行单",
        "",
        "## 一、角色音色选角表（字节 Doubao TTS 2.0 + MiniMax Speech 2.8）",
        "",
    ]
    for c in voice_cast.get("characters") or []:
        mm = _voice_object(c.get("minimax_speech_2_8"))
        db = c.get("doubao_tts_2_0") or {}
        lines.append(
            f"- **{c['name']}**（{c.get('role', '')}）：MiniMax `{mm.get('voice_id')}` | "
            f"字节豆包 `{db.get('voice_id')}` | 语速 `{mm.get('speed')}x` | 口音：{c.get('dialect_tag')}"
        )
    lines.extend(["", "## 二、两套可选 BGM 配乐方向（Suno chirp-v6 + MiniMax Music 双协议）", ""])
    for d in music_pack.get("directions") or []:
        dna = d.get("musical_dna") or {}
        lines.append(f"### {d.get('direction_name')} (Direction {d.get('direction_id')})")
        lines.append(f"- **标志主奏乐器**：{', '.join(dna.get('lead_instruments') or [])}")
        lines.append(f"- **调式与基准 BPM**：{dna.get('key_and_mode')} / {dna.get('default_bpm')} BPM")
        lines.append(f"- **混音闪避规则**：{dna.get('mixing_notes')}")
        for s in d.get("character_vocal_songs") or []:
            vb = s.get("voice_binding") or {}
            lines.append(
                f"- **角色音色演唱曲**：{s.get('title')}（演唱者：{vb.get('character_name')}，"
                f"MiniMax `refer_voice`: `{vb.get('minimax_voice_id')}`）"
            )
        lines.append("")
    return "\n".join(lines).strip() + "\n"


def build_aicanvas_project_archive(
    archive_path: Path,
    series_id: str,
    series_title: str,
    novel_plain_text: str,
    styled_assets: dict[str, Any],
    voice_cast: dict[str, Any],
    drama_pack: dict[str, Any],
    music_pack: dict[str, Any],
    *,
    project_dir: Path | None = None,
) -> dict[str, Any]:
    """
    构建 `AI-Canvas` 原生整剧项目归档 `<slug>.aicanvas`（`formatVersion: 2` 标准 `tar.gz`）。
    严格通过 `readProjectArchiveContents`（`manifest.json` + `project.json` + `episodes.json` + `chat.json` + `assets/`）全部校验！
    """
    now_ms = int(time.time() * 1000)
    now_sec = int(time.time())
    episodes = drama_pack.get("episodes") or []
    drama_library = dict(styled_assets["ai_canvas_drama_library"])
    visual_style = str(styled_assets.get("visual_style_anchor") or "")

    master_nodes, master_edges = _build_master_setup_canvas(styled_assets, voice_cast, music_pack)
    combined_scripts = "\n\n====================\n\n".join(str(ep.get("episode_script") or "") for ep in episodes)

    root_project: dict[str, Any] = {
        "id": series_id,
        "name": series_title,
        "createdAt": now_ms,
        "updatedAt": now_ms,
        "revisionScope": "project",
        "settings": {
            "visualStyle": {
                "styleId": "custom",
                "styleName": "NovelWriter 锁定剧集母风格",
                "prompt": visual_style,
                "locked": True,
            },
            "modelAutoRouting": True,
            "generation": {
                "imageAspectRatio": "4:5",
                "imageSize": "2K",
                "videoAspectRatio": "9:16",
                "videoResolution": "1080p",
                "videoDuration": 15,
            },
        },
        "dramaAssets": drama_library,
        "series": {
            "originalWork": {
                "fileName": "原文.txt",
                "relativePath": "manuscripts/原文.txt",
                "addedAt": now_ms,
            },
            "script": combined_scripts,
            "storyGraph": drama_pack["story_graph"],
        },
        "nodes": master_nodes,
        "edges": master_edges,
        "groups": [],
    }

    empty_chat = {"conversations": [], "messages": [], "memories": []}
    archive_episodes: list[dict[str, Any]] = []
    asset_files: dict[str, bytes] = {
        "assets/manuscripts/原文.txt": (novel_plain_text.strip() + "\n").encode("utf-8"),
        "assets/outline-documents/配乐与角色音色导演手册.md": _render_director_guide_markdown(music_pack, voice_cast).encode("utf-8"),
    }
    voices = [entry for entry in voice_cast.get("characters") or [] if isinstance(entry, dict)]
    voices_by_id = {entry.get("character_id"): entry for entry in voices if entry.get("character_id")}
    voices_by_name = {entry["name"].strip(): entry for entry in voices if isinstance(entry.get("name"), str)}
    characters = []
    for card in drama_library.get("characters") or []:
        voice = voices_by_id.get(card.get("id"))
        name = str(card.get("name") or "").strip()
        if not voice or str(voice.get("name") or "").strip() not in ("", name):
            voice = voices_by_name.get(name, {})
        characters.append(_project_character_voices(card, voice, project_dir, now_ms, asset_files))
    drama_library["characters"] = characters

    for ep in episodes:
        ep_nodes, ep_edges = _build_episode_canvas(ep, music_pack)
        ep_fname = str(ep["manuscript_file_name"])
        ep_script_bytes = (str(ep["episode_script"]).strip() + "\n").encode("utf-8")
        ep_digest = hashlib.sha256(ep_script_bytes).hexdigest()
        asset_files[f"assets/manuscripts/{ep_fname}"] = ep_script_bytes

        ep_project = {
            "id": ep["episode_id"],
            "parentId": series_id,
            "episodeNo": int(ep["episode_num"]),
            "name": f"第{ep['episode_num']}集 {ep['title']}",
            "createdAt": now_ms,
            "updatedAt": now_ms,
            "revisionScope": "project",
            "episodeOutline": ep["episode_outline"],
            "episodeScript": ep["episode_script"],
            "episodeScriptFile": {
                "fileName": ep_fname,
                "relativePath": f"manuscripts/{ep_fname}",
                "digest": ep_digest,
                "sourceName": ep_fname,
            },
            "episodeCreative": ep["episode_creative"],
            "episodeAssetRoster": ep["episode_asset_roster"],
            "nodes": ep_nodes,
            "edges": ep_edges,
            "groups": [],
        }
        archive_episodes.append({"project": ep_project, "chat": empty_chat})

    manifest = {
        "formatVersion": 2,
        "appVersion": "0.11.14",
        "exportedAt": now_ms,
        "projectId": series_id,
        "projectName": series_title,
        "episodeCount": len(archive_episodes),
    }

    archive_path.parent.mkdir(parents=True, exist_ok=True)
    tmp_path = archive_path.with_suffix(".aicanvas.tmp")
    with tarfile.open(tmp_path, mode="w:gz") as tar:
        _tar_add_bytes(tar, "manifest.json", json.dumps(manifest, ensure_ascii=False, indent=2).encode("utf-8"), now_sec)
        _tar_add_bytes(tar, "project.json", json.dumps(root_project, ensure_ascii=False, indent=2).encode("utf-8"), now_sec)
        _tar_add_bytes(tar, "chat.json", json.dumps(empty_chat, ensure_ascii=False, indent=2).encode("utf-8"), now_sec)
        _tar_add_bytes(tar, "episodes.json", json.dumps(archive_episodes, ensure_ascii=False, indent=2).encode("utf-8"), now_sec)
        for arc_name, blob in sorted(asset_files.items()):
            _tar_add_bytes(tar, arc_name, blob, now_sec)
    tmp_path.replace(archive_path)

    return {
        "archive_path": str(archive_path),
        "episode_count": len(archive_episodes),
        "master_node_count": len(master_nodes),
        "asset_file_count": len(asset_files),
        "archive_bytes": archive_path.stat().st_size,
    }


def compile_production_pack(
    client: LLMClient | None,
    proj_dir: Path,
    chapter_nums: list[int] | None = None,
    prerender_audio: bool = False,
    *,
    voice_cast: dict[str, Any] | None = None,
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
) -> dict[str, Any]:
    """
    导出完整 `AI-Canvas` 深度融合母包（含 `<slug>.aicanvas` 整剧一键开拍包 + `<slug>.aicassets` 资产包 + 明文目录）。
    若项目尚未运行过 `nw drama` LLM 精编，则自动使用确定性规则即时补齐基础剧集与配乐结构，保证零报错可导入。
    """
    target = (out_dir or (proj_dir / "exports" / "ai_canvas")).resolve()
    manuscripts_out = target / "manuscripts"
    chapters_out = target / "chapters"
    episodes_out_dir = target / "episodes"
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
    if (
        cast_path.exists()
        and (drama_dir / "styled_assets.json").exists()
        and (drama_dir / "drama_pack.json").exists()
        and (drama_dir / "music_pack.json").exists()
    ):
        voice_cast = _read_saved_voice_cast(cast_path)
        styled_assets = read_json(drama_dir / "styled_assets.json")
        drama_pack = read_json(drama_dir / "drama_pack.json")
        music_pack = read_json(drama_dir / "music_pack.json")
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
    else:
        existing_cast = _read_saved_voice_cast(cast_path) if cast_path.exists() else None
        compiled = compile_production_pack(
            client=None, proj_dir=proj_dir, prerender_audio=prerender_audio,
            voice_cast=existing_cast if existing_cast and existing_cast.get("characters") else None,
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
        atomic_write_text(manuscripts_out / ep_fname, str(ep["episode_script"]).strip() + "\n")
        atomic_write_json(episodes_out_dir / f"EP{int(ep['episode_num']):03d}_shotlist.json", ep)

    # 构建两大 AI-Canvas 原生一键导入归档包
    aicassets_info = build_aicassets_archive(
        target / f"{proj_dir.name}.aicassets",
        series_title=series_title,
        drama_library=styled_assets["ai_canvas_drama_library"],
        voice_cast=voice_cast,
        project_dir=proj_dir,
    )
    aicanvas_info = build_aicanvas_project_archive(
        target / f"{proj_dir.name}.aicanvas",
        series_id=series_id,
        series_title=series_title,
        novel_plain_text=novel_plain_text,
        styled_assets=styled_assets,
        voice_cast=voice_cast,
        drama_pack=drama_pack,
        music_pack=music_pack,
        project_dir=proj_dir,
    )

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
        "aicanvas_archive": aicanvas_info["archive_path"],
        "aicassets_archive": aicassets_info["archive_path"],
        "chapter_count": len(nums),
        "episode_count": aicanvas_info["episode_count"],
        "asset_count": aicassets_info["asset_count"],
        "bgm_direction_count": len(music_pack.get("directions") or []),
        "manuscripts_rebuilt": manuscripts,
    }
