"""Project stored desktop episodes onto the legacy CLI archive shape without regenerating them."""

from __future__ import annotations

import time
from typing import Any

from novel_writer.drama_compiler import _build_story_graph, aicanvas_episode_script_fingerprint


def _episode_shots(episode_num: int, episode: dict[str, Any]) -> tuple[list[dict[str, Any]], list[dict[str, Any]]]:
    stored_rows = episode.get("shotlist_rows") or []
    rows = list(stored_rows)
    row_ids = {row["id"] for row in rows}
    blocks = []
    for index, block in enumerate(episode.get("video_15s_blocks") or episode.get("blocks_15s") or [], start=1):
        existing_id = stored_rows[index - 1]["id"] if index <= len(stored_rows) else None
        row_id = block.get("row_id") or existing_id or f"shot-ep{episode_num:02d}-{index:02d}"
        shot_no = str(block.get("block_no") or block.get("block_index") or index)
        duration = block.get("duration_sec") or 15
        prompt = block.get("prompt") or block.get("video_prompt_15s") or ""
        blocks.append({**block, "row_id": row_id, "block_no": shot_no, "duration_sec": duration, "prompt": prompt})
        if row_id in row_ids:
            continue
        dialogue = "\n".join(
            f"{line.get('speaker') or ''}{line.get('vocal_bracket') or ''}：{line['line']}"
            for line in block.get("dialogue_lines") or [] if line.get("line")
        )
        rows.append({
            "id": row_id,
            "shotNo": shot_no,
            "frame": None,
            "shotSize": block.get("shot_size") or "中景",
            "camera": block.get("camera") or "",
            "content": block.get("beat_summary") or block.get("summary") or prompt,
            "dialogue": dialogue,
            "audio": block.get("ambient_sfx") or "",
            "transition": block.get("transition") or "切",
            "duration": duration,
            "note": block.get("time_range") or "",
        })
        row_ids.add(row_id)
    return blocks, rows


def _episode_roster(episode: dict[str, Any], library: dict[str, Any], timestamp: int) -> dict[str, Any]:
    number = episode["episode_num"]
    script = episode["episode_script"]
    fingerprint = aicanvas_episode_script_fingerprint(script)
    stored_ids = episode.get("present_asset_ids")
    present = {value for value in stored_ids if isinstance(value, str)} if isinstance(stored_ids, list) else None
    roster = {
        "version": 1,
        "revision": 1,
        "sourceFingerprints": {kind: fingerprint for kind in ("character", "scene", "prop")},
    }
    for key, kind, notes_field in (("characters", "character", "voiceNotes"), ("scenes", "scene", "spatialNotes"), ("props", "prop", "significance")):
        bound = [
            card for card in library.get(key) or []
            if (card["id"] in present if present is not None else card["name"] in script)
        ]
        roster[key] = [
            {
                "id": f"ep{number:02d}-{kind}-{index:02d}", "kind": kind, "name": card["name"],
                "boundDramaAssetId": card["id"], "summary": card.get("summary", ""),
                "visualNotes": card.get("visualNotes", ""), "notes": card.get(notes_field, ""),
                "createdAt": timestamp, "updatedAt": timestamp,
                **({"identity": card["identity"]} if kind == "character" and card.get("identity") else {}),
                **({"ownerName": card["ownerName"]} if kind == "prop" and card.get("ownerName") else {}),
            }
            for index, card in enumerate(bound[:300], start=1)
        ]
    return roster


def adapt_desktop_drama_pack(
    drama_pack: dict[str, Any], drama_library: dict[str, Any], series_id: str,
) -> dict[str, Any]:
    """Fill absent export metadata while preserving stored script, outline and production blocks."""
    timestamp = int(time.time() * 1000)
    episodes = []
    for position, source in enumerate(drama_pack.get("episodes") or [], start=1):
        number = int(source.get("episode_num") or source.get("source_chapter_num") or position)
        blocks, rows = _episode_shots(number, source)
        episode = {
            **source,
            "episode_num": number,
            "episode_id": source.get("episode_id") or f"ep-{number:03d}",
            "title": source.get("title") or source.get("episode_title") or f"第{number}集",
            "manuscript_file_name": source.get("manuscript_file_name") or f"EP{number:03d}.txt",
            "episode_script": source.get("episode_script", source.get("dehydrated_script", "")),
            "episode_outline": source.get("episode_outline", source.get("one_line_conflict", "")),
            "target_duration_sec": source.get("target_duration_sec") or sum(row["duration"] for row in rows),
            "video_15s_blocks": blocks,
            "shotlist_rows": rows,
        }
        if "episode_creative" not in episode:
            episode["episode_creative"] = {
                "task": episode["title"], "coreConflict": episode["episode_outline"],
                "beats": [row["content"] for row in rows if row["content"]],
                "targetDurationSec": episode["target_duration_sec"],
            }
        if "episode_asset_roster" not in episode:
            episode["episode_asset_roster"] = _episode_roster(episode, drama_library, timestamp)
        episodes.append(episode)

    story_graph = drama_pack.get("story_graph")
    if not isinstance(story_graph, dict) or not story_graph:
        story_graph = _build_story_graph(series_id, drama_library, episodes)
    return {
        **drama_pack, "episodes": episodes, "episode_count": len(episodes),
        "story_graph": story_graph,
    }
