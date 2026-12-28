"""Regression coverage for role voice portability in the CLI project archive."""

import io
import json
import os
import shutil
import tarfile
import wave
from pathlib import Path

import pytest

from novel_writer.exporter import compile_production_pack, export_ai_canvas_bundle
from novel_writer.storage import atomic_write_json, atomic_write_text, init_project_dir, read_json


def _wav(sample: bytes) -> bytes:
    output = io.BytesIO()
    with wave.open(output, "wb") as audio:
        audio.setparams((1, 2, 8000, 0, "NONE", "not compressed"))
        audio.writeframes(sample * 80)
    return output.getvalue()


@pytest.mark.parametrize("cached", [True, False], ids=["cached-pack", "partial-pack"])
def test_cli_project_archive_keeps_role_voice(tmp_path: Path, cached: bool) -> None:
    nonce = os.environ.get("NOVELWRITER_CLI_VOICE_INTEROP_NONCE", "NWCLI-VOICE-BOUND")
    prompt = f"{nonce}。低沉干净，短句利落。"
    nested_prompt = f"{nonce}。轻声平稳。\n保留内部换行。"
    project = init_project_dir("voice_probe", projects_root=tmp_path)
    names = ("录音甲", "录音乙", "录音丙")
    atomic_write_json(project / "story_bible.json", {
        "series_title": "音色归档测试",
        "characters": [{"name": name, "role": "角色", "speech_style": "清晰口语"} for name in names],
    })
    atomic_write_text(project / "chapters/ch_001.md", "录音甲说：“现在开始。”录音乙点头。\n")
    if cached:
        compile_production_pack(None, project)

    bound_audio = _wav(b"\x10\x00")
    generated_audio = _wav(b"\x20\x00")
    voices = project / "drama/voices"
    voices.mkdir(parents=True, exist_ok=True)
    (voices / "char-001_ref.wav").write_bytes(bound_audio)
    sample_path = voices / "generated.wav"
    sample_path.write_bytes(generated_audio)
    cast_path = project / "drama/voice_casting.json"
    atomic_write_json(cast_path, {"characters": [
        {
            "character_id": "char-001", "name": names[0], "voice_design_prompt": prompt,
            "minimax_speech_2_8": {"voice_design_prompt": "低优先级的旧提示词"},
            "local_reference_audio": {"rel_path": "drama/voices/char-001_ref.wav", "file_name": "录音甲参考.wav"},
            "voice_samples": {"primary_timbre": {
                "clip_id": "char-001-generated", "kind": "timbre", "transcript": "单独生成的试音",
                "prerendered_file": str(sample_path),
            }},
        },
        {
            "character_id": "char-002", "name": names[1], "voice_design_prompt": "  ",
            "minimax_speech_2_8": {"voice_design_prompt": nested_prompt},
            "voice_notes": "旧厂商参数和音色摘要",
            "local_reference_audio": {"rel_path": "drama/voices/missing.wav"},
        },
        {
            "character_id": "old-char-003", "name": f" {names[2]} ", "voice_design_prompt": "\x00 ",
            "voice_notes": "老项目的音色描述", "minimax_speech_2_8": "旧格式无结构化供应商信息",
            "voice_samples": [], "local_reference_audio": "旧格式无可读绑定",
        },
    ]})

    result = export_ai_canvas_bundle(project)
    archive = Path(result["aicanvas_archive"])
    with tarfile.open(archive, "r:gz") as tar:
        owner = json.load(tar.extractfile("contents.json"))["project"]["data"]
        manifest = json.load(tar.extractfile("manifest.json"))
        assert manifest["formatVersion"] == 4
        cards = {card["name"]: card for card in owner["dramaAssets"]["characters"]}
        assert cards[names[0]]["voiceNotes"] == prompt
        assert cards[names[1]]["voiceNotes"] == nested_prompt
        assert cards[names[2]]["voiceNotes"] == "老项目的音色描述"

        card = cards[names[0]]
        clips = {clip["id"]: clip for clip in card["voiceClips"]}
        assert len(clips) == 2
        primary = clips[card["primaryVoiceClipId"]]
        assert primary["label"] == "录音甲参考.wav"
        assert primary["kind"] == "timbre"
        assert tar.extractfile(f"assets/{primary['relativePath']}").read() == bound_audio
        assert tar.extractfile(f"assets/{clips['char-001-generated']['relativePath']}").read() == generated_audio
        assert all("filePath" not in clip for clip in clips.values())
        assert cards[names[1]].get("voiceClips", []) == []
        assert "primaryVoiceClipId" not in cards[names[1]]
    assert read_json(cast_path)["characters"][0]["local_reference_audio"]["rel_path"] == "drama/voices/char-001_ref.wav"

    with tarfile.open(result["aicassets_archive"], "r:gz") as tar:
        transfer = json.load(tar.extractfile("manifest.json"))
        media = transfer["media"]
        assert len(media) == 2
        assert {tar.extractfile(f"assets/{m['path']}").read() for m in media} == {bound_audio, generated_audio}

    if cached and (fixture_path := os.environ.get("NOVELWRITER_CLI_VOICE_INTEROP_OUT")):
        shutil.copyfile(archive, fixture_path)
