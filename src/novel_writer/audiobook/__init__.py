"""
NovelWriter Studio v0.4 — 纯 `.mp3` 多角色有声读物工坊（Fish Audio + 豆包 Seed-TTS 3.0 双主力）。
"""

from novel_writer.audiobook.config import (
    AudioStudioConfig,
    check_ffmpeg_available,
    load_audio_config,
    load_audio_presets,
    pick_bgm_for_mood,
    scan_bgm_library,
    validate_fish_model,
)
from novel_writer.audiobook.pipeline import (
    compile_audiobook_script,
    list_project_audiobooks,
    render_audiobook,
)
from novel_writer.audiobook.script_compiler import (
    auto_assign_doubao_voices,
    enforce_anti_breath_rules,
    format_tts_text,
    split_narrator_text,
)

__all__ = [
    "AudioStudioConfig",
    "auto_assign_doubao_voices",
    "check_ffmpeg_available",
    "compile_audiobook_script",
    "enforce_anti_breath_rules",
    "format_tts_text",
    "list_project_audiobooks",
    "load_audio_config",
    "load_audio_presets",
    "pick_bgm_for_mood",
    "render_audiobook",
    "scan_bgm_library",
    "split_narrator_text",
    "validate_fish_model",
]
