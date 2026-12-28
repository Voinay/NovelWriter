"""Run the CLI against a saved desktop cache without regenerating its production material."""

import io
import json
import os
import tarfile
import wave
from pathlib import Path

from novel_writer.cli import main
from novel_writer.storage import atomic_write_json, atomic_write_text, init_project_dir


def test_cli_exports_saved_desktop_cache(tmp_path: Path, capsys) -> None:
    nonce = os.environ.get("NOVELWRITER_DESKTOP_CACHE_NONCE", "DESKTOP-CACHE")
    project = init_project_dir("desktop_probe", projects_root=tmp_path)
    atomic_write_json(project / "story_bible.json", {"series_title": "桌面制片缓存"})
    atomic_write_text(project / "chapters/ch_001.md", "# 第一章\n原著保留。\n")
    saved_script = f"{nonce}。原来保存的剧本。\n第二行。"
    saved_prompt = f"{nonce}。原来保存的横屏分镜。"
    voice_prompt = f"{nonce}。低沉、克制。"
    assets = {"visual_style_anchor": "真实自然", "character_sheets": [{
        "asset_id": "char-saved", "name": "小满", "role": "修理工", "appearance": "旧工作服",
        "primary_sheet_prompt": "原创人物提示词", "wardrobe_default": "旧工作服",
        "weapon_ids": ["tool-saved"],
    }], "scene_sheets": [{
        "asset_id": "scene-saved", "name": "维修社", "place_type": "内景", "time_of_day": "日间",
        "spatial_notes": "两张工作台", "four_view_prompt": "原场景四视图",
    }], "prop_sheets": [{
        "asset_id": "tool-saved", "name": "扳手", "owner_name": "小满", "is_weapon": True,
        "description": "旧扳手", "image_generation_prompt": "原道具提示词",
    }]}
    pack = {"schema_version": "2.0", "episodes": [{
        "episode_id": "ep-saved", "episode_num": 1, "title": "本集", "episode_script": saved_script,
        "episode_outline": "原有分集概要", "target_duration_sec": 6, "aspect_ratio": "16:9",
        "present_asset_ids": ["char-saved", "scene-saved", "tool-saved"],
        "video_15s_blocks": [{"block_index": 1, "duration_sec": 6, "aspect_ratio": "16:9",
                              "beat_summary": "小满走进维修社", "prompt": saved_prompt,
                              "dialogue_lines": [], "referenced_assets": []}],
    }]}
    buffer = io.BytesIO()
    with wave.open(buffer, "wb") as audio:
        audio.setparams((1, 2, 8000, 0, "NONE", "not compressed"))
        audio.writeframes(b"\x11\x00" * 80)
    voices = project / "drama/voices"
    voices.mkdir(parents=True, exist_ok=True)
    (voices / "ref.wav").write_bytes(buffer.getvalue())
    documents = {"styled_assets.json": assets, "drama_pack.json": pack, "music_pack.json": {"directions": []},
                 "voice_casting.json": {"characters": [{"character_id": "char-saved", "name": "小满",
                    "voice_design_prompt": voice_prompt, "local_reference_audio": {"rel_path": "drama/voices/ref.wav"}}]}}
    for name, document in documents.items():
        atomic_write_json(project / "drama" / name, document)
    original = {name: (project / "drama" / name).read_bytes() for name in documents}

    exit_code = main(["export", "desktop_probe", "--projects-dir", str(tmp_path), "--json"])
    result = json.loads(capsys.readouterr().out)
    assert exit_code == 0, result
    assert result["episode_count"] == 1
    assert all((project / "drama" / name).read_bytes() == body for name, body in original.items())

    with tarfile.open(result["aicanvas_archive"], "r:gz") as archive:
        contents = json.load(archive.extractfile("contents.json"))
        owner = contents["project"]["data"]
        graph = owner["storyGraph"]
        assert {node.get("asset", {}).get("id") for node in graph["nodes"]} >= {"char-saved", "scene-saved", "tool-saved"}
        card = owner["dramaAssets"]["characters"][0]
        assert card["id"] == "char-saved"
        assert card["weaponIds"] == ["tool-saved"]
        assert card["voiceNotes"] == voice_prompt
        clip = card["voiceClips"][0]
        assert card["primaryVoiceClipId"] == clip["id"]
        assert archive.extractfile(f"assets/{clip['relativePath']}").read() == buffer.getvalue()

        episodes = json.load(archive.extractfile("episodes.json"))
        entry = next(ep for ep in episodes if ep.get("displayNo") == 1)
        content = next(ep["data"] for ep in contents["episodes"] if ep["episodeId"] == entry["id"])
        episode = next(c for c in json.load(archive.extractfile("canvases.json")) if c["id"] == entry["canvasId"])
        assert episode["episodeId"] == entry["id"] and content["script"] == saved_script
        assert content["outline"] == "原有分集概要"
        script_path = content["scriptFile"]["relativePath"]
        assert archive.extractfile(f"assets/{script_path}").read().decode() == saved_script + "\n"
        shotlist = next(node["data"] for node in episode["nodes"] if node["type"] == "ai-shotlist")
        video = next(node["data"] for node in episode["nodes"] if node["type"] == "ai-video")
        assert video["prompt"] == saved_prompt and video["seedanceRatio"] == "16:9"
        assert video["shotlistProductionSource"]["rowId"] == shotlist["shotlistRows"][0]["id"]
