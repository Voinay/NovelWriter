"""
tts_providers.py
双主力 TTS 合成引擎（Fish Audio + 字节火山豆包 Seed-TTS 3.0）+ 首尾死静修剪与时长探测。
"""

from __future__ import annotations

import base64
import json
import subprocess
import uuid
from pathlib import Path
from typing import Any

import httpx

from novel_writer.audiobook.config import (
    AudioStudioConfig,
    load_audio_presets,
    validate_fish_model,
)
from novel_writer.audiobook.script_compiler import is_narrator
from novel_writer.exceptions import LLMExecutionError

DOUBAO_V3_BASE = "https://voice.cn-beijing.volces.com/api/v3/text-to-speech"
FISH_API_BASE = "https://api.fish.audio"


def probe_duration_ms(audio_path: Path) -> int:
    """调用 ffprobe 获取精确毫秒时长。"""
    out = subprocess.check_output(
        [
            "ffprobe",
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "default=noprint_wrappers=1:nokey=1",
            str(audio_path),
        ],
        text=True,
    ).strip()
    return max(100, int(round(float(out) * 1000)))


def trim_dead_silence(audio_path: Path, provider: str = "doubao") -> None:
    """用 ffmpeg silenceremove 轻柔修剪单句首尾纯死静（-48dB + 100ms 缓冲，杜绝吞字截断）。"""
    af = (
        "silenceremove=start_periods=1:start_silence=0.04:start_threshold=-48dB,"
        "areverse,silenceremove=start_periods=1:start_silence=0.10:start_threshold=-48dB,areverse"
    )
    trimmed = audio_path.with_suffix(".trim.mp3")
    try:
        subprocess.run(
            [
                "ffmpeg",
                "-y",
                "-i",
                str(audio_path),
                "-af",
                af,
                "-c:a",
                "libmp3lame",
                "-b:a",
                "192k",
                str(trimmed),
            ],
            check=True,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
        )
        if trimmed.exists() and trimmed.stat().st_size > 1000:
            audio_path.write_bytes(trimmed.read_bytes())
    finally:
        if trimmed.exists():
            trimmed.unlink(missing_ok=True)


def synthesize_doubao_v3(
    api_key: str,
    voice_id: str,
    text: str,
    out_mp3: Path,
    timeout_sec: float = 35.0,
) -> Path:
    """调用火山引擎豆包 Seed-TTS 3.0 流式接口并解码 NDJSON base64 MP3。"""
    if not api_key:
        raise LLMExecutionError("未配置 VOLCENGINE_API_KEY，无法调用豆包 Seed-TTS 3.0。")

    url = f"{DOUBAO_V3_BASE}/{voice_id}/streaming"
    headers = {
        "X-Api-Key": api_key,
        "Content-Type": "application/json",
        "X-Api-Request-Id": str(uuid.uuid4()),
    }
    # 注意：豆包 3.0 流式接口仅接受最小载荷，禁止传 output_format/voice_settings
    payload = {"model_id": "doubao-seed-tts-3.0", "text": text}

    with httpx.Client(timeout=timeout_sec) as client:
        resp = client.post(url, json=payload, headers=headers)
    if resp.status_code != 200:
        raise LLMExecutionError(
            f"豆包 Seed-TTS 3.0 调用失败 (HTTP {resp.status_code}): {resp.text[:240]}"
        )

    chunks = bytearray()
    for line in resp.text.splitlines():
        s = line.strip()
        if not s:
            continue
        try:
            obj = json.loads(s)
        except json.JSONDecodeError:
            continue
        b64_audio = obj.get("audio")
        if b64_audio:
            chunks.extend(base64.b64decode(b64_audio))

    if len(chunks) < 500:
        raise LLMExecutionError(f"豆包 Seed-TTS 3.0 返回空音频，请检查音色 ID '{voice_id}' 是否含 _v3_uranus_bigtts。")

    out_mp3.parent.mkdir(parents=True, exist_ok=True)
    out_mp3.write_bytes(bytes(chunks))
    trim_dead_silence(out_mp3, provider="doubao")
    return out_mp3


def auto_cast_fish_voices(
    api_key: str,
    characters: list[dict[str, Any]],
    proxy: str = "",
    workspace_root: Path | None = None,
) -> dict[str, dict[str, str]]:
    """从 Fish Audio `/model` 自动筛选干净、无鬼畜梗的非重复中文音色。"""
    presets = load_audio_presets(workspace_root)
    banned = tuple(presets.get("fish_banned_voice_keywords", []))
    female_hints = ("女", "少女", "御姐", "姐姐", "萝莉", "甜美", "温婉", "小姐姐", "女声")
    male_hints = ("男", "叔", "少年", "青年", "播音", "旁白", "配音", "解说", "有声", "央视", "男声")

    items: list[dict[str, Any]] = []
    try:
        with httpx.Client(proxy=proxy or None, timeout=20.0) as client:
            r = client.get(
                f"{FISH_API_BASE}/model",
                params={"page_size": 50, "language": "zh", "sort_by": "task_count"},
                headers={"Authorization": f"Bearer {api_key}"},
            )
            r.raise_for_status()
            items = r.json().get("items") or []
    except Exception:
        items = []

    males: list[tuple[str, str]] = []
    females: list[tuple[str, str]] = []
    others: list[tuple[str, str]] = []

    for it in items:
        vid = str(it.get("_id") or "").strip()
        title = str(it.get("title") or "").strip()
        desc = str(it.get("description") or "").strip()
        tags_str = " ".join(str(t) for t in (it.get("tags") or []))
        blob = f"{title} {desc} {tags_str}"
        if not vid or any(b in blob for b in banned):
            continue
        is_fem = any(k in blob for k in female_hints)
        is_male = any(k in blob for k in male_hints)
        if is_fem and not is_male:
            females.append((vid, title or vid))
        elif is_male and not is_fem:
            males.append((vid, title or vid))
        else:
            others.append((vid, title or vid))

    used: set[str] = set()
    cast: dict[str, dict[str, str]] = {}

    elder_hints = ("外婆", "奶奶", "爷爷", "老", "叔", "婶", "伯", "会长", "掌柜", "长辈")
    youth_voices = ("大学生", "少女", "萝莉", "少年", "萌", "小孩", "甜妹")
    narr_good = ("有声", "故事", "小说", "旁白", "沉稳", "磁性", "温柔", "温和", "朗诵", "读书", "自然")

    def _pick(pool: list[tuple[str, str]], prefer_narrator: bool = False, is_elder: bool = False) -> tuple[str, str]:
        if prefer_narrator:
            for vid, title in pool:
                if vid not in used and any(k in title for k in narr_good):
                    return vid, title
        if is_elder:
            for vid, title in pool:
                if vid not in used and any(k in title for k in ("叔", "老", "沉稳", "成熟", "中年", "御姐", "知性")):
                    return vid, title
        for vid, title in pool:
            if vid not in used and (not is_elder or not any(y in title for y in youth_voices)):
                return vid, title
        for vid, title in pool:
            if vid not in used:
                return vid, title
        return "", "Fish Default"

    for ch in characters:
        name = str(ch.get("name") or "").strip()
        if not name:
            continue
        gender = str(ch.get("gender") or "male").lower()
        narr = is_narrator(name)
        is_elder = any(k in f"{name} {ch.get('persona', '')}" for k in elder_hints)
        primary_pool = females if gender == "female" else males
        vid, vname = _pick(primary_pool, prefer_narrator=narr, is_elder=is_elder)
        if not vid:
            vid, vname = _pick(others + males + females, prefer_narrator=narr, is_elder=is_elder)
        if vid:
            used.add(vid)
        cast[name] = {"voice_id": vid, "voice_name": vname, "provider": "fish"}

    return cast


def synthesize_fish_audio(
    api_key: str,
    model: str,
    text: str,
    reference_id: str | None,
    out_mp3: Path,
    proxy: str = "",
    workspace_root: Path | None = None,
    timeout_sec: float = 60.0,
) -> Path:
    """调用 Fish Audio `/v1/tts`（带白名单 model 校验与可选代理）。"""
    if not api_key:
        raise LLMExecutionError("未配置 FISH_AUDIO_API_KEY，无法调用 Fish Audio。")
    safe_model = validate_fish_model(model, workspace_root=workspace_root)

    payload: dict[str, Any] = {
        "text": text,
        "format": "mp3",
        "latency": "normal",
    }
    if reference_id:
        payload["reference_id"] = reference_id

    headers = {
        "Authorization": f"Bearer {api_key}",
        "Content-Type": "application/json",
        "model": safe_model,
    }
    with httpx.Client(proxy=proxy or None, timeout=timeout_sec) as client:
        resp = client.post(f"{FISH_API_BASE}/v1/tts", json=payload, headers=headers)

    if resp.status_code != 200 or len(resp.content) < 500:
        raise LLMExecutionError(
            f"Fish Audio ({safe_model}) 调用失败 (HTTP {resp.status_code}): {resp.text[:240]}"
        )

    out_mp3.parent.mkdir(parents=True, exist_ok=True)
    out_mp3.write_bytes(resp.content)
    trim_dead_silence(out_mp3, provider="fish")
    return out_mp3


def synthesize_line(
    provider: str,
    config: AudioStudioConfig,
    voice_id: str,
    tts_text: str,
    out_mp3: Path,
    fish_model_override: str | None = None,
    proxy_override: str | None = None,
) -> Path:
    """统一单句合成入口，分发给豆包 3.0 或 Fish Audio。"""
    if provider == "fish":
        model = fish_model_override or config.fish_audio_model
        proxy = proxy_override if proxy_override is not None else config.fish_audio_proxy
        return synthesize_fish_audio(
            api_key=config.fish_audio_api_key,
            model=model,
            text=tts_text,
            reference_id=voice_id or None,
            out_mp3=out_mp3,
            proxy=proxy,
            workspace_root=config.workspace_root,
        )
    return synthesize_doubao_v3(
        api_key=config.volcengine_api_key,
        voice_id=voice_id,
        text=tts_text,
        out_mp3=out_mp3,
    )
