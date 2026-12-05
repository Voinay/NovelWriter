"""
config.py
Audiobook Studio v0.4 统一配置、跨语言共享预设读取、Fish Audio 模型防误扣费白名单与本地 BGM 库扫描。
"""

from __future__ import annotations

import json
import os
import shutil
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

from dotenv import dotenv_values

from novel_writer.exceptions import InputValidationError
from novel_writer.storage import ROOT_DIR

AUDIO_EXTENSIONS = {".mp3", ".wav", ".m4a", ".flac", ".ogg"}
DEFAULT_PRESETS_PATH = ROOT_DIR / "shared" / "audio_studio" / "voice_presets.json"


def load_audio_presets(workspace_root: Path | None = None) -> dict[str, Any]:
    """加载 `shared/audio_studio/voice_presets.json` 单一事实源。"""
    root = (workspace_root or ROOT_DIR).resolve()
    candidate = root / "shared" / "audio_studio" / "voice_presets.json"
    path = candidate if candidate.is_file() else DEFAULT_PRESETS_PATH
    return json.loads(path.read_text(encoding="utf-8"))


def _read_merged_env(workspace_root: Path) -> dict[str, str]:
    merged: dict[str, str] = {}
    for env_file in (
        workspace_root / "prototype" / ".env",
        workspace_root / ".env",
        workspace_root / ".env.tts",
    ):
        if env_file.is_file():
            for k, v in dotenv_values(env_file).items():
                if k and v is not None and str(v).strip():
                    merged[k] = str(v).strip()

    for k, v in os.environ.items():
        if v.strip():
            merged[k] = v.strip()

    settings_file = workspace_root / "desktop_settings.json"
    if settings_file.is_file():
        try:
            saved = json.loads(settings_file.read_text(encoding="utf-8"))
            if isinstance(saved, dict):
                key_map = {
                    "globalProxy": "GLOBAL_PROXY",
                    "volcengineApiKey": "VOLCENGINE_API_KEY",
                    "fishAudioApiKey": "FISH_AUDIO_API_KEY",
                    "fishAudioModel": "FISH_AUDIO_MODEL",
                    "fishAudioProxy": "FISH_AUDIO_PROXY",
                    "audioBgmDir": "AUDIO_BGM_LIBRARY_DIR",
                    "audioQaProtocol": "AUDIO_QA_PROTOCOL",
                    "audioQaBaseUrl": "AUDIO_QA_BASE_URL",
                    "audioQaApiKey": "AUDIO_QA_API_KEY",
                    "audioQaModel": "AUDIO_QA_MODEL",
                    "googleApiKey": "GOOGLE_API_KEY",
                }
                for js_key, env_key in key_map.items():
                    val = str(saved.get(js_key) or "").strip()
                    if val and not val.startswith("••••"):
                        merged[env_key] = val
        except (OSError, json.JSONDecodeError):
            pass

    return merged


@dataclass
class AudioStudioConfig:
    workspace_root: Path
    global_proxy: str = ""
    volcengine_api_key: str = ""
    fish_audio_api_key: str = ""
    fish_audio_model: str = "s3-pro-free"
    fish_audio_proxy: str = ""
    bgm_library_dir: Path = field(default_factory=lambda: ROOT_DIR / "bgm_library")
    sfx_library_dir: Path = field(default_factory=lambda: ROOT_DIR / "sfx_library")
    google_api_key: str = ""
    audio_qa_protocol: str = "gemini"
    audio_qa_base_url: str = "https://generativelanguage.googleapis.com/v1beta"
    audio_qa_model: str = "gemini-3.5-flash-lite"


def load_audio_config(workspace_root: Path | None = None) -> AudioStudioConfig:
    """加载多来源有声工坊配置（.env / prototype/.env / .env.tts / desktop_settings.json / 环境变量）。"""
    root = (workspace_root or ROOT_DIR).resolve()
    env = _read_merged_env(root)

    raw_bgm = env.get("AUDIO_BGM_LIBRARY_DIR", "").strip()
    if raw_bgm:
        bgm_dir = Path(raw_bgm).expanduser()
        if not bgm_dir.is_absolute():
            bgm_dir = (root / bgm_dir).resolve()
    else:
        bgm_dir = (root / "bgm_library").resolve()

    global_proxy = (
        env.get("GLOBAL_PROXY", "").strip()
        or env.get("HTTPS_PROXY", "").strip()
        or env.get("https_proxy", "").strip()
    )
    proxy = env.get("FISH_AUDIO_PROXY", "").strip() or global_proxy
    qa_protocol = env.get("AUDIO_QA_PROTOCOL", "gemini").strip().lower() or "gemini"
    qa_base = env.get("AUDIO_QA_BASE_URL", "").strip() or (
        "https://dashscope.aliyuncs.com/compatible-mode/v1"
        if qa_protocol == "openai_chat"
        else "https://generativelanguage.googleapis.com/v1beta"
    )

    return AudioStudioConfig(
        workspace_root=root,
        global_proxy=global_proxy,
        volcengine_api_key=env.get("VOLCENGINE_API_KEY", "").strip(),
        fish_audio_api_key=env.get("FISH_AUDIO_API_KEY", "").strip(),
        fish_audio_model=env.get("FISH_AUDIO_MODEL", "s3-pro-free").strip() or "s3-pro-free",
        fish_audio_proxy=proxy,
        bgm_library_dir=bgm_dir,
        google_api_key=env.get("AUDIO_QA_API_KEY", "").strip() or env.get("GOOGLE_API_KEY", "").strip(),
        audio_qa_protocol=qa_protocol,
        audio_qa_base_url=qa_base.rstrip("/"),
        audio_qa_model=env.get("AUDIO_QA_MODEL", "gemini-3.5-flash-lite").strip()
        or "gemini-3.5-flash-lite",
    )


def validate_fish_model(model: str, workspace_root: Path | None = None) -> str:
    """严格白名单校验 Fish Audio model header，防止拼写错误静默回退到付费模型。"""
    clean = (model or "").strip()
    presets = load_audio_presets(workspace_root)
    allowed = [str(m["id"]) for m in presets.get("fish_audio_models", []) if m.get("id")]
    if clean not in allowed:
        raise InputValidationError(
            f"非法的 Fish Audio 模型 '{clean}'。为防止拼错 header 静默回退到付费模型，仅允许白名单模型：{', '.join(allowed)}",
            {"fish_model": clean, "allowed": allowed},
        )
    return clean


def check_ffmpeg_available() -> dict[str, Any]:
    """检测本机 ffmpeg / ffprobe 可用性。"""
    ffmpeg = shutil.which("ffmpeg") or ""
    ffprobe = shutil.which("ffprobe") or ""
    return {
        "available": bool(ffmpeg and ffprobe),
        "ffmpeg": ffmpeg,
        "ffprobe": ffprobe,
    }


def _infer_mood_from_name(name: str, moods: list[dict[str, Any]]) -> str:
    low = name.lower()
    for mood in moods:
        mid = str(mood.get("id") or "")
        if not mid or mid == "none":
            continue
        for kw in mood.get("keywords") or []:
            if str(kw).lower() in low:
                return mid
    return "urban_light"


def scan_bgm_library(bgm_dir: Path, workspace_root: Path | None = None) -> list[dict[str, Any]]:
    """扫描本地零成本无版权 BGM 目录并返回按情绪标注的曲目列表。"""
    if not bgm_dir.exists() or not bgm_dir.is_dir():
        return []
    presets = load_audio_presets(workspace_root)
    moods = presets.get("bgm_moods", [])
    tracks: list[dict[str, Any]] = []
    for p in sorted(bgm_dir.rglob("*")):
        if not p.is_file() or p.suffix.lower() not in AUDIO_EXTENSIONS:
            continue
        if p.name.startswith("."):
            continue
        rel = str(p.relative_to(bgm_dir))
        mood = _infer_mood_from_name(rel, moods)
        tracks.append(
            {
                "id": rel,
                "name": p.stem,
                "path": str(p.resolve()),
                "mood": mood,
                "size_bytes": p.stat().st_size,
            }
        )
    return tracks


def pick_bgm_for_mood(
    mood: str,
    bgm_dir: Path,
    explicit_bgm: str | None = None,
    workspace_root: Path | None = None,
) -> Path | None:
    """按显式路径或情绪标签匹配本地 BGM；若显式传入 `none` 或目录为空则返回 None。"""
    if explicit_bgm:
        val = explicit_bgm.strip()
        if val.lower() in ("none", "off", "null"):
            return None
        if val.lower() != "auto":
            candidate = Path(val).expanduser()
            if not candidate.is_absolute():
                in_lib = bgm_dir / val
                candidate = in_lib if in_lib.is_file() else ((workspace_root or ROOT_DIR) / val)
            if not candidate.is_file():
                raise InputValidationError(f"找不到指定的 BGM 文件：{val}")
            return candidate.resolve()

    if mood == "none":
        return None
    tracks = scan_bgm_library(bgm_dir, workspace_root)
    if not tracks:
        return None
    for t in tracks:
        if t["mood"] == mood:
            return Path(t["path"])
    # 严格不跨情绪错配（如轻喜剧绝不硬套上一本书的悬疑曲）
    return None
