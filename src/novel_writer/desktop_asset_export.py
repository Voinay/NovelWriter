"""Project saved desktop asset sheets into portable AI Canvas cards without recompiling them."""

from __future__ import annotations

from typing import Any

from novel_writer.exceptions import InputValidationError


def _text(*values: Any) -> str:
    for value in values:
        if isinstance(value, str):
            cleaned = value.replace("\x00", "").strip()
            if cleaned:
                return cleaned.encode("utf-8")[:65536].decode("utf-8", errors="ignore").rstrip()
    return ""


def _list(value: Any) -> list[Any]:
    return value if isinstance(value, list) else []


def _sheets(document: dict[str, Any], key: str) -> list[dict[str, Any]]:
    rows = document.get(key, [])
    if not isinstance(rows, list) or any(not isinstance(row, dict) for row in rows):
        raise InputValidationError(f"已保存的造型资产字段 {key} 必须是对象列表")
    return rows


def _base_card(
    sheet: dict[str, Any], kind: str, index: int, now_ms: int, seen: set[str],
) -> dict[str, Any]:
    asset_id = sheet.get("asset_id")
    name = _text(sheet.get("name"))
    if not isinstance(asset_id, str) or not asset_id.strip() or not name:
        raise InputValidationError(f"{kind} 造型卡第 {index + 1} 项缺少资产 ID 或名称")
    if asset_id in seen:
        raise InputValidationError(f"{kind} 造型卡第 {index + 1} 项的资产 ID 重复")
    seen.add(asset_id)
    importance = sheet.get("importance")
    return {
        "id": asset_id,
        "kind": kind,
        "name": name,
        "key": _text(sheet.get("key")) or f"{'char' if kind == 'character' else kind}_{index + 1:03d}",
        "importance": importance if importance in ("main", "supporting", "minor") else "supporting",
        "confirmed": sheet.get("confirmed") is not False,
        "createdAt": now_ms,
        "updatedAt": now_ms,
        "source": "ai",
        "referenceImages": [],
    }


def _notes(*entries: tuple[str, str]) -> str:
    return _text("\n".join(f"{label}：{value}" for label, value in entries if value))


def build_desktop_drama_library(
    styled_assets: dict[str, Any], *, series_title: str, now_ms: int,
) -> dict[str, Any]:
    """Build cards from saved desktop sheets, retaining the IDs used by scene and canvas references."""
    seen: set[str] = set()
    props = []
    weapons: dict[str, str] = {}
    for index, sheet in enumerate(_sheets(styled_assets, "prop_sheets")):
        card = _base_card(sheet, "prop", index, now_ms, seen)
        description = _text(sheet.get("description"), sheet.get("material_and_form"))
        scale = _text(sheet.get("scale_cm_note"))
        owner = _text(sheet.get("owner_name"), sheet.get("ownerName"))
        is_weapon = sheet.get("is_weapon") is True or sheet.get("propType") == "weapon"
        background = "#808080 中性灰底" if sheet.get("neutral_gray_808080_required") is True else ""
        card.update({
            "summary": _text(sheet.get("summary"), description, card["name"]),
            "visualNotes": _text(
                sheet.get("visualNotes"), sheet.get("visual_notes"),
                _notes(("造型", description), ("尺寸", scale), ("背景", background)),
                sheet.get("image_generation_prompt"),
            ),
            "ownerName": owner,
            "category": _text(sheet.get("category")) or ("随身法器/工具" if is_weapon else "剧情关键物"),
            "significance": _text(sheet.get("significance")),
        })
        if is_weapon:
            card["propType"] = "weapon"
            weapons[card["id"]] = owner
        props.append(card)

    scenes = []
    for index, sheet in enumerate(_sheets(styled_assets, "scene_sheets")):
        card = _base_card(sheet, "scene", index, now_ms, seen)
        place_type = _text(sheet.get("place_type"), sheet.get("placeType"))
        time_of_day = _text(sheet.get("time_of_day"), sheet.get("timeOfDay"))
        atmosphere = _text(sheet.get("atmosphere"))
        spatial = _text(sheet.get("spatial_notes"), sheet.get("spatialNotes"))
        card.update({
            "summary": _text(sheet.get("summary"), card["name"]),
            "visualNotes": _text(
                sheet.get("visualNotes"), sheet.get("visual_notes"),
                _notes(("空间锚点", spatial), ("氛围", atmosphere)), sheet.get("four_view_prompt"),
            ),
            "placeType": place_type,
            "timeOfDay": time_of_day,
            "atmosphere": atmosphere,
            "spatialNotes": spatial,
        })
        scenes.append(card)

    characters = []
    for index, sheet in enumerate(_sheets(styled_assets, "character_sheets")):
        card = _base_card(sheet, "character", index, now_ms, seen)
        role = _text(sheet.get("identity"), sheet.get("role"), sheet.get("storyRole"), "核心角色")
        appearance = _text(sheet.get("appearance"), sheet.get("physical_appearance"))
        wardrobe = _text(sheet.get("wardrobe_default"), sheet.get("wardrobeDefault"))
        card.update({
            "libraryOrder": index,
            "aliases": [alias for value in _list(sheet.get("aliases"))[:1000] if (alias := _text(value))],
            "storyRole": _text(sheet.get("storyRole"), sheet.get("role"), role),
            "identity": role,
            "summary": _text(sheet.get("summary"), "。".join(filter(None, (role, appearance)))),
            "visualNotes": _text(
                sheet.get("visualNotes"), sheet.get("visual_notes"),
                _notes(("外观", appearance), ("默认服装", wardrobe)), sheet.get("primary_sheet_prompt"),
            ),
            "ageBand": _text(sheet.get("age_band"), sheet.get("ageBand")),
            "gender": _text(sheet.get("gender")),
            "personality": _text(sheet.get("personality"), sheet.get("vivid_traits")),
            "wardrobeDefault": wardrobe,
            "relationships": [
                {"targetName": target, "relation": relation}
                for row in _list(sheet.get("relationships"))[:1000]
                if isinstance(row, dict)
                and (target := _text(row.get("targetName"), row.get("target_name")))
                and (relation := _text(row.get("relation")))
            ],
            "voiceClips": [],
            "actions": [],
        })
        voice_notes = _text(sheet.get("voice_design_prompt"), sheet.get("voice_notes"), sheet.get("voiceNotes"))
        if voice_notes:
            card["voiceNotes"] = voice_notes
        saved_weapons = _list(sheet.get("weapon_ids", sheet.get("weaponIds")))
        owned_weapons = [weapon_id for weapon_id, owner in weapons.items() if owner == card["name"]]
        links = list(dict.fromkeys(
            weapon_id for weapon_id in [*saved_weapons, *owned_weapons]
            if isinstance(weapon_id, str) and weapon_id in weapons
        ))[:64]
        if links:
            card["weaponIds"] = links
        characters.append(card)

    return {
        "version": 2,
        "lastExtract": {
            "at": now_ms,
            "scopeNote": _text(f"NovelWriter Studio 保存的造型资产：《{series_title}》"),
            "kinds": ["character", "scene", "prop"],
        },
        "characters": characters,
        "scenes": scenes,
        "props": props,
    }
