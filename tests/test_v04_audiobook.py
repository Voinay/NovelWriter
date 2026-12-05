"""
test_v04_audiobook.py
NovelWriter v0.4 纯 `.mp3` 多角色有声读物工坊自动化单元测试与 ffmpeg 混音闭环测试。
"""

from __future__ import annotations

import json
import subprocess
from pathlib import Path
from typing import Any

import pytest

from novel_writer.audiobook import (
    AudioStudioConfig,
    auto_assign_doubao_voices,
    check_ffmpeg_available,
    enforce_anti_breath_rules,
    format_tts_text,
    pick_bgm_for_mood,
    render_audiobook,
    scan_bgm_library,
    split_narrator_text,
    validate_fish_model,
)
from novel_writer.cli import main as cli_main
from novel_writer.exceptions import InputValidationError


def _make_sine_mp3(path: Path, freq: int = 440, dur: float = 0.8) -> Path:
    path.parent.mkdir(parents=True, exist_ok=True)
    subprocess.run(
        [
            "ffmpeg",
            "-y",
            "-f",
            "lavfi",
            "-i",
            f"sine=frequency={freq}:duration={dur}",
            "-c:a",
            "libmp3lame",
            "-b:a",
            "128k",
            str(path),
        ],
        check=True,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.PIPE,
    )
    return path


def test_anti_breath_rules_strip_narrator_tags_and_split_long_clauses() -> None:
    raw_script = {
        "title": "真话武器",
        "mood": "suspense_tension",
        "characters": [
            {"name": "旁白", "gender": "male", "role": "narrator"},
            {"name": "林响", "gender": "male", "role": "protagonist"},
            {"name": "贺鸣", "gender": "male", "role": "sidekick"},
        ],
        "lines": [
            {
                "scene": 1,
                "speaker": "旁白",
                "text": "[serious] [fearful] 林响攥紧裤袋里的金属小方块，心跳如鼓，他只想借支笔却因为紧张触发了怪物的力量。",
                "tags": ["slow", "sigh"],
                "bgm_cue": "normal",
                "gap_after_ms": 220,
            },
            {
                "scene": 1,
                "speaker": "林响",
                "text": "[shouting] [nervous] 你今天的裙子好好看！",
                "tags": ["shouting"],
                "bgm_cue": "climax_mute",
                "gap_after_ms": 420,
            },
            {
                "scene": 1,
                "speaker": "贺鸣",
                "text": "卧槽！林响你牛逼啊！",
                "tags": ["whispering", "excited"],
                "bgm_cue": "normal",
                "gap_after_ms": 260,
            },
        ],
    }

    clean = enforce_anti_breath_rules(raw_script)
    narrator_lines = [ln for ln in clean["lines"] if ln["speaker"] == "旁白"]
    assert len(narrator_lines) >= 2
    for nln in narrator_lines:
        assert nln["tags"] == []
        assert "[" not in nln["text"]
        assert len(split_narrator_text(nln["text"], max_chars=22)) == 1

    lin_line = next(ln for ln in clean["lines"] if ln["speaker"] == "林响")
    assert lin_line["tags"] == ["shouting", "nervous"]
    assert format_tts_text(lin_line["text"], lin_line["tags"], "fish", "林响").startswith("[shouting] [nervous]")

    he_line = next(ln for ln in clean["lines"] if ln["speaker"] == "贺鸣")
    assert format_tts_text(he_line["text"], he_line["tags"], "doubao", "贺鸣").startswith("[whisper] [excited]")
    assert format_tts_text(he_line["text"], he_line["tags"], "fish", "贺鸣").startswith("[whispering] [excited]")


def test_fish_model_allowlist_blocks_typos() -> None:
    assert validate_fish_model("s3-pro-free") == "s3-pro-free"
    assert validate_fish_model("s2.1-pro-free") == "s2.1-pro-free"
    with pytest.raises(InputValidationError):
        validate_fish_model("s3-pro-fre")
    with pytest.raises(InputValidationError):
        validate_fish_model("unknown-paid-model")


def test_auto_assign_doubao_voices_distinct_by_gender_and_role() -> None:
    chars = [
        {"name": "旁白", "gender": "male", "role": "narrator"},
        {"name": "林响", "gender": "male", "role": "protagonist"},
        {"name": "贺鸣", "gender": "male", "role": "sidekick"},
        {"name": "苏晚棠", "gender": "female", "role": "protagonist"},
    ]
    cast = auto_assign_doubao_voices(chars)
    ids = [entry["voice_id"] for entry in cast.values()]
    assert len(ids) == len(set(ids)) == 4
    assert all("_v3_uranus_bigtts" in vid for vid in ids)
    assert cast["旁白"]["voice_id"] == "multi_male_m191_v3_uranus_bigtts"
    assert cast["苏晚棠"]["voice_id"].startswith("multi_female_")


def test_bgm_library_scan_and_mood_matching(tmp_path: Path) -> None:
    bgm_dir = tmp_path / "bgm_library"
    bgm_dir.mkdir()
    (bgm_dir / "suspense_dark_loop.mp3").write_bytes(b"fake-mp3")
    (bgm_dir / "urban_morning.mp3").write_bytes(b"fake-mp3")

    tracks = scan_bgm_library(bgm_dir)
    assert len(tracks) == 2
    by_name = {t["name"]: t["mood"] for t in tracks}
    assert by_name["suspense_dark_loop"] == "suspense_tension"
    assert by_name["urban_morning"] == "urban_light"

    picked = pick_bgm_for_mood("suspense_tension", bgm_dir)
    assert picked is not None and picked.name == "suspense_dark_loop.mp3"
    assert pick_bgm_for_mood("suspense_tension", bgm_dir, explicit_bgm="none") is None


def test_cli_schema_and_dry_run(tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    projects_dir = tmp_path / "projects"
    ch_dir = projects_dir / "demo_book" / "chapters"
    ch_dir.mkdir(parents=True)
    (ch_dir / "ch_001.md").write_text("第一章正文内容测试。", encoding="utf-8")

    rc = cli_main(["schema", "audiobook", "--json"])
    assert rc == 0
    schema_out = json.loads(capsys.readouterr().out)
    assert schema_out["ok"] is True
    assert schema_out["command"] == "audiobook"

    rc = cli_main(
        [
            "audiobook",
            "demo_book",
            "--chapter",
            "1",
            "--provider",
            "fish",
            "--fish-model",
            "s3-pro-free",
            "--dry-run",
            "--projects-dir",
            str(projects_dir),
            "--json",
        ]
    )
    assert rc == 0
    dry_out = json.loads(capsys.readouterr().out)
    assert dry_out["ok"] is True
    assert dry_out["dry_run"] is True
    assert dry_out["provider"] == "fish"
    assert dry_out["fish_model"] == "s3-pro-free"

    # Typo fish model must fail fast with exit code 2
    rc_bad = cli_main(
        [
            "audiobook",
            "demo_book",
            "--chapter",
            "1",
            "--provider",
            "fish",
            "--fish-model",
            "s3-pro-typo",
            "--dry-run",
            "--projects-dir",
            str(projects_dir),
            "--json",
        ]
    )
    assert rc_bad == 2
    bad_out = json.loads(capsys.readouterr().out)
    assert bad_out["ok"] is False


@pytest.mark.skipif(not check_ffmpeg_available()["available"], reason="ffmpeg not installed")
def test_render_audiobook_end_to_end_with_mocked_tts_and_qa(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    proj_dir = tmp_path / "projects" / "demo_book"
    (proj_dir / "chapters").mkdir(parents=True)
    (proj_dir / "chapters" / "ch_001.md").write_text("林响捏紧小方块，大喊了一声。", encoding="utf-8")

    bgm_dir = tmp_path / "bgm_library"
    _make_sine_mp3(bgm_dir / "suspense_bed.mp3", freq=220, dur=2.0)

    class FakeLLM:
        def chat_json(self, **kwargs: Any) -> dict[str, Any]:
            return {
                "title": "真话测试",
                "mood": "suspense_tension",
                "characters": [
                    {"name": "旁白", "gender": "male", "role": "narrator"},
                    {"name": "林响", "gender": "male", "role": "protagonist"},
                ],
                "lines": [
                    {"scene": 1, "speaker": "旁白", "text": "[serious] 林响捏紧口袋里的金属小方块。", "tags": ["slow"], "bgm_cue": "normal", "gap_after_ms": 180},
                    {"scene": 1, "speaker": "林响", "text": "你今天的裙子好好看！", "tags": ["shouting", "nervous"], "bgm_cue": "climax_mute", "gap_after_ms": 400},
                    {"scene": 2, "speaker": "旁白", "text": "十分钟后，教室归于安静。", "tags": [], "bgm_cue": "scene_break_silence", "gap_after_ms": 200},
                    {"scene": 2, "speaker": "林响", "text": "到底是谁在找我？", "tags": ["excited"], "bgm_cue": "ending_return", "gap_after_ms": 200},
                ],
            }

    synth_calls: list[str] = []

    def fake_synth(
        provider: str,
        config: AudioStudioConfig,
        voice_id: str,
        tts_text: str,
        out_mp3: Path,
        fish_model_override: str | None = None,
        proxy_override: str | None = None,
    ) -> Path:
        synth_calls.append(tts_text)
        return _make_sine_mp3(out_mp3, freq=440 + len(synth_calls) * 30, dur=0.7)

    qa_rounds = {"count": 0}

    def fake_qa(
        config: AudioStudioConfig,
        mp3_path: Path,
        lines_meta: list[dict[str, Any]],
        current_mix: dict[str, Any],
    ) -> dict[str, Any]:
        qa_rounds["count"] += 1
        if qa_rounds["count"] == 1:
            return {
                "overall_score": 7.9,
                "verdict": "REPAIR",
                "summary": "第 1 句微调更顺口",
                "detected_issues": [{"line_index": 0, "category": "pronunciation", "severity": "medium", "detail": "测试修复"}],
                "line_repairs": [{"index": 0, "reason": "顺口化", "new_text": "[fearful] 林响紧紧攥着小方块。", "new_tags": ["serious"]}],
                "mix_repairs": {"bgm_volume": 0.36},
            }
        return {
            "overall_score": 9.0,
            "verdict": "PASS",
            "summary": "修复后自然流畅",
            "detected_issues": [],
            "line_repairs": [],
            "mix_repairs": {},
        }

    monkeypatch.setattr("novel_writer.audiobook.pipeline.synthesize_line", fake_synth)
    monkeypatch.setattr("novel_writer.audiobook.pipeline.run_blind_audio_judge", fake_qa)

    cfg = AudioStudioConfig(
        workspace_root=Path.cwd(),
        volcengine_api_key="test-key",
        bgm_library_dir=bgm_dir,
        google_api_key="test-gkey",
    )
    receipt = render_audiobook(
        proj_dir=proj_dir,
        chapter_num=1,
        provider="doubao",
        enable_qa=True,
        llm=FakeLLM(),  # type: ignore[arg-type]
        config=cfg,
    )

    out_mp3 = Path(receipt["output_mp3"])
    assert out_mp3.is_file()
    assert out_mp3.stat().st_size > 8000
    assert receipt["duration_sec"] > 3.0
    assert receipt["qa_report"]["repaired"] is True
    assert receipt["qa_report"]["round2"]["overall_score"] == 9.0
    # Verify anti-breath guard stripped [fearful]/[serious] even on QA repair line!
    assert synth_calls[-1] == "林响紧紧攥着小方块。"
