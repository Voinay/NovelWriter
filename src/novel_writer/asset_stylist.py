"""
asset_stylist.py
Plan #3：人物造型 / 物品法器造型 / 场景造型工业级定妆与 `.aicassets` 白名单结构编译器。

严格对齐 `Tenney95/AI-Canvas-tauri` 源码契约：
1. 人物造型（`DramaCharacter`）：
   - 生成严格遵循 `AI-Canvas` 内置黄金模板的【4:5 竖版上二下三五格定妆板 Prompt】（上排 45% 正面+严格90°正侧头肩特写，下排 55% 正/90°侧/背三格“颈根至脚底无头全身裁切 neck-down body crops”，中性灰无缝棚拍底，杜绝缩头矮化）；
   - 自动拆分默认常服（`wardrobeDefault`）与剧情换装子卡（`outfit`）；
   - 自动挂载来自 `voice_director` 的 `voiceNotes` 与随身武器/手持道具绑定（`weaponIds`）。
2. 物品/武器造型（`DramaProp`）：
   - 自动检测透明/半透明/发光/浅白材质（玻璃、水晶、玉、白瓷、塑料、夜明珠、符纸等），强制切换 `#808080` 中性中灰无缝棚拍底（严禁纯白底防折射吞没）；
   - 强制注入【成年人手掌厘米级物理尺寸参照】，根治跨镜头道具忽大忽小。
3. 场景造型（`DramaScene`）：
   - 提取 `placeType`（内景/外景）、`timeOfDay`、`atmosphere` 与 `spatialNotes`（东西南北方位锚点）；
   - 自动生成无人物干扰的【场景四视图 Prompt（顶视平面 + 45°轴测 + 主视角立面 + 180°反打立面）】，解决反打镜头穿帮。
"""

from __future__ import annotations

import json
import re
import time
from pathlib import Path
from typing import Any

from novel_writer.llm import LLMClient
from novel_writer.storage import atomic_write_json, utc_now_iso

_TRANSPARENT_OR_LIGHT_KEYWORDS = (
    "玻璃", "透明", "水晶", "冰", "水", "罐", "瓶", "玉", "翡翠", "白瓷", "白布",
    "塑料", "夜明珠", "发光", "灯", "荧光", "珍珠", "银针", "镜", "琥珀", "茶汤",
)

_HANDHELD_WEAPON_OR_TOOL_KEYWORDS = (
    "剑", "刀", "尺", "印", "唢呐", "罗盘", "保温杯", "胶带", "剪刀", "手电",
    "鱼竿", "钓竿", "木牌", "铜钱", "铃", "锤", "撬棍", "手套", "符", "枪", "棍",
)

# 对齐 AI-Canvas `预设提示词-图片.md` 4:5 人物三视图＋双面部特写规格
AICANVAS_4X5_CHARACTER_SHEET_HEADER = (
    "生成一张4:5竖版人物设定图，严格采用上二下三的两排布局，共五个独立视图。"
    "上排占画面高度45%（左右两格等宽）：左格为正面面部与头肩特写，右格为严格90度正侧面面部与头肩特写；整张图恰好只有上排这两个可见头部。"
    "下排占画面高度55%（左中右三列等宽）：依次为正面、严格90度正侧面、背面身体图，统一从颈根裁切至脚底（neck-down body crops），"
    "画框上沿紧贴颈根与肩部衔接处，下排三格画框外零头部，肩线、腰线、胯线、膝线、脚踝和脚底严格水平对齐，不为塞入头部而缩小身体。"
    "所有格子统一使用中性灰无缝摄影棚背景与同色地面，柔和均匀漫射棚光，所有主体清晰对焦无浅景深虚化，无文字、标签或水印。"
)

AICANVAS_SCENE_FOUR_VIEW_HEADER = (
    "生成一张16:9四宫格场景设定图（画面中严禁出现任何人物或动物），包含四个正交一致的空间视图："
    "左上为顶视平面图（Plan View），右上为45度轴测俯视图（Axonometric View），"
    "左下为主机位正交立面图（Primary Elevation），右下为180度反打正交立面图（Reverse Elevation）。"
    "四格材质、陈设位置、门窗朝向与主光源色温严格统一，无文字水印。"
)


def needs_neutral_gray_backdrop(name: str, desc: str) -> bool:
    blob = f"{name} {desc}"
    return any(k in blob for k in _TRANSPARENT_OR_LIGHT_KEYWORDS)


def is_handheld_signature_tool(name: str, desc: str) -> bool:
    blob = f"{name} {desc}"
    return any(k in blob for k in _HANDHELD_WEAPON_OR_TOOL_KEYWORDS)


def build_character_4x5_prompt(
    name: str,
    visual_style: str,
    appearance: str,
    wardrobe_default: str,
) -> str:
    return (
        f"{AICANVAS_4X5_CHARACTER_SHEET_HEADER}\n"
        f"视觉风格：{visual_style}。\n"
        f"人物身份与骨相特征：{name}，{appearance}。\n"
        f"默认锁定常服（五格完全一致）：{wardrobe_default}。"
    )


def build_prop_studio_prompt(
    name: str,
    visual_style: str,
    material_and_form: str,
    scale_cm_note: str,
    gray_backdrop: bool,
) -> str:
    bg = (
        "#808080 中性中灰无缝摄影棚背景（保留透明折射高光与浅色边缘轮廓，严禁纯白底）"
        if gray_backdrop
        else "#E6E6E6 浅中性灰无缝摄影棚纯净背景"
    )
    return (
        f"生成一张1:1道具设定资产图（画面无人物），包含主视图45度斜侧特写与右侧局部结构微距细节。"
        f"背景：{bg}，柔和棚拍轮廓光，材质纹理清晰。\n"
        f"视觉风格：{visual_style}。\n"
        f"道具名称与造型材质：{name}，{material_and_form}。\n"
        f"物理尺寸锚点（供视频握持比例锁定）：{scale_cm_note}。"
    )


def build_scene_four_view_prompt(
    name: str,
    visual_style: str,
    place_type: str,
    time_of_day: str,
    atmosphere: str,
    spatial_notes: str,
) -> str:
    return (
        f"{AICANVAS_SCENE_FOUR_VIEW_HEADER}\n"
        f"视觉风格：{visual_style}。\n"
        f"场景名称：{name}（{place_type} · {time_of_day}）。\n"
        f"光影与色温氛围：{atmosphere}。\n"
        f"空间方位与固定陈设锚点：{spatial_notes}。"
    )


def _slug_key(prefix: str, name: str, idx: int) -> str:
    clean = re.sub(r"[\s\x00-\x1f:{}@\\/<>\"'|?*]+", "_", str(name or "").strip())[:40]
    return f"{prefix}_{idx:03d}_{clean}" if clean else f"{prefix}_{idx:03d}"


def compile_styled_assets(
    client: LLMClient | None,
    proj_dir: Path,
    bible: dict[str, Any],
    voice_cast: dict[str, Any] | None = None,
    greenlight_card: dict[str, Any] | None = None,
    latest_ledger: dict[str, Any] | None = None,
) -> dict[str, Any]:
    """
    提取并编译全剧人物、场景、道具/武器定妆设定，同时输出：
    1. `styled_assets.json`：含完整生图 Prompt、换装卡、正反打场景与尺寸参照；
    2. `ai_canvas_drama_library`：100% 符合 `AI-Canvas` `DramaAssetLibrary (v2)` 与 `.aicassets` 字段白名单的对象。
    """
    now_ms = int(time.time() * 1000)
    series_title = str(bible.get("series_title") or proj_dir.name)
    genre_tone = str(bible.get("genre_and_tone") or "写实都市电影质感")
    default_visual_style = (
        str((greenlight_card or {}).get("visual_style") or "")
        or ("写实冷暖反差都市电影感，真实皮肤肌理与市井生活烟火细节，轻微胶片颗粒" if "都市" in genre_tone or "市井" in genre_tone else "高质感东方奇幻写实电影风，细腻材质光影")
    )

    raw_chars = list(bible.get("characters") or [])
    chapters_plan = list(bible.get("chapters_plan") or [])
    for bp in sorted(proj_dir.glob("batch_plan_*.json")):
        try:
            bdata = json.loads(bp.read_text(encoding="utf-8"))
            if isinstance(bdata, dict) and isinstance(bdata.get("chapters_plan"), list):
                chapters_plan.extend(bdata["chapters_plan"])
        except Exception:
            pass

    llm_extracted: dict[str, Any] = {}
    if client is not None:
        sys_prompt = (
            "你是资深影视美术指导兼 AI-Canvas 资产定妆总监。\n"
            "请根据小说圣经与分章剧情，提炼全剧高复用的【人物造型】、【核心常驻场景（3~5个）】与【关键道具/手持法器（4~8个）】。\n"
            "【硬性美术规范】：\n"
            "1. 人物必须区分“真身为人”与“拟人发声的老家具/器灵/动物”：若是老座钟、马桶圈、晾衣架等不会变成人形的物件角色，既要在人物表标注其器物本体外观（不强行画成人类），也可同步列入关键道具；人类角色必须给出具体的五官骨相、发型、体型与精确到颜色材质款式的默认常服 `wardrobe_default`（15~35字固定锚点）及可选换装 `outfit_variants`；\n"
            "2. 每个道具必须写清材质反光特征，以及【相对成年人手掌/身高的厘米级物理尺寸与握持方式 `scale_cm_note`】；若是角色常拿在手里的标志物（如保温杯、警示胶带、唢呐、罗盘、钓竿、拆板撬棍），将 `is_handheld_weapon_or_tool` 设为 `true` 并填 `owner_name`；\n"
            "3. 每个场景必须禁止出现人物描写，写清 `place_type`（内景/外景）、`time_of_day`、`atmosphere`（色温与主辅光源方向）以及 `spatial_notes`（主视角前方是什么、180度反打背后门窗在哪、左右两侧固定陈设位置）。\n\n"
            "严格输出单个 JSON Object：\n"
            "{\n"
            '  "visual_style_anchor": str,\n'
            '  "characters": [\n'
            '    {"name": str, "identity": str, "age_band": str, "gender": str, "importance": "main|supporting|minor", "personality": str, "physical_appearance": str, "wardrobe_default": str, "outfit_variants": [{"label": str, "wardrobe_desc": str}], "relationships": [{"targetName": str, "relation": str}]}\n'
            "  ],\n"
            '  "scenes": [\n'
            '    {"name": str, "importance": "main|supporting", "summary": str, "place_type": "内景|外景|内外结合", "time_of_day": str, "atmosphere": str, "spatial_notes": str}\n'
            "  ],\n"
            '  "props": [\n'
            '    {"name": str, "owner_name": str, "category": str, "importance": "main|supporting", "is_handheld_weapon_or_tool": bool, "summary": str, "material_and_form": str, "scale_cm_note": str, "significance": str}\n'
            "  ]\n"
            "}"
        )
        user_prompt = (
            f"【作品】：《{series_title}》\n"
            f"【题材基调】：{genre_tone}\n"
            f"【原著角色表】：\n{json.dumps(raw_chars, ensure_ascii=False, indent=2)}\n\n"
            f"【章节场次摘要】：\n{json.dumps(chapters_plan[:6], ensure_ascii=False, indent=2)[:6000]}"
        )
        llm_extracted = client.call_json("reasoning", "asset_stylist_extract", sys_prompt, user_prompt, max_tokens=6000)

    visual_style = str((llm_extracted.get("visual_style_anchor") if isinstance(llm_extracted, dict) else "") or default_visual_style)

    # ── 1. 编译道具与手持武器（先编道具以便给角色挂 weaponIds） ──
    raw_props = (llm_extracted.get("props") if isinstance(llm_extracted, dict) and isinstance(llm_extracted.get("props"), list) else None) or []
    if not raw_props:
        for p_str in (greenlight_card or {}).get("signature_props") or ["超大号不锈钢保温杯", "黄色施工警示胶带", "夹层红木老衣柜"]:
            raw_props.append(
                {
                    "name": str(p_str),
                    "owner_name": str(raw_chars[0].get("name", "")) if raw_chars else "",
                    "category": "核心剧情道具",
                    "importance": "main",
                    "is_handheld_weapon_or_tool": is_handheld_signature_tool(str(p_str), ""),
                    "summary": f"《{series_title}》高频出镜关键道具：{p_str}",
                    "material_and_form": f"带有真实市井使用磨损痕迹的{p_str}",
                    "scale_cm_note": "长/高约 22 厘米，成年人单手可稳固抓握",
                    "significance": "推动剧情线索与喜剧动作外化的核心物件",
                }
            )

    drama_props: list[dict[str, Any]] = []
    prop_prompts_meta: list[dict[str, Any]] = []
    owner_to_weapon_ids: dict[str, list[str]] = {}

    for idx, rp in enumerate(raw_props[:24], start=1):
        pid = f"prop-{idx:03d}"
        pname = str(rp.get("name") or f"道具{idx}").strip()
        mat = str(rp.get("material_and_form") or rp.get("summary") or pname).strip()
        scale_note = str(rp.get("scale_cm_note") or "高约 20 厘米，成年人单手握持标准比例").strip()
        gray_bg = needs_neutral_gray_backdrop(pname, mat)
        is_weapon = bool(rp.get("is_handheld_weapon_or_tool")) or is_handheld_signature_tool(pname, mat)
        owner = str(rp.get("owner_name") or "").strip()
        studio_prompt = build_prop_studio_prompt(pname, visual_style, mat, scale_note, gray_bg)

        imp = str(rp.get("importance") or "main")
        if imp not in ("main", "supporting", "minor"):
            imp = "supporting"

        prop_card: dict[str, Any] = {
            "id": pid,
            "kind": "prop",
            "name": pname,
            "key": _slug_key("prop", pname, idx),
            "summary": str(rp.get("summary") or f"{pname}（{scale_note}）")[:500],
            "visualNotes": f"{mat}。尺寸参照：{scale_note}。定妆背景要求：{'#808080中性中灰底（防透明/浅色反光丢失）' if gray_bg else '纯净浅灰棚拍底'}。",
            "importance": imp,
            "confirmed": True,
            "createdAt": now_ms,
            "updatedAt": now_ms,
            "source": "ai",
            "ownerName": owner or "公共场景/多角色交互",
            "category": str(rp.get("category") or ("随身法器/工具" if is_weapon else "剧情关键物")),
            "significance": str(rp.get("significance") or "关键剧情触发物"),
            "referenceImages": [],
        }
        if is_weapon:
            prop_card["propType"] = "weapon"
            if owner:
                owner_to_weapon_ids.setdefault(owner, []).append(pid)

        drama_props.append(prop_card)
        prop_prompts_meta.append(
            {
                "asset_id": pid,
                "name": pname,
                "is_weapon": is_weapon,
                "owner_name": owner,
                "neutral_gray_808080_required": gray_bg,
                "scale_cm_note": scale_note,
                "image_generation_prompt": studio_prompt,
                "aspect_ratio": "1:1",
            }
        )

    # ── 2. 编译场景（含场景四视图与 180° 反打空间锚点） ──
    raw_scenes = (llm_extracted.get("scenes") if isinstance(llm_extracted, dict) and isinstance(llm_extracted.get("scenes"), list) else None) or []
    if not raw_scenes:
        raw_scenes = [
            {
                "name": f"{series_title}·核心主室内场景",
                "importance": "main",
                "summary": "全剧 70% 核心对手戏发生的高复用室内主空间",
                "place_type": "内景",
                "time_of_day": "夜晚灯光",
                "atmosphere": "顶灯暖黄偏暗与窗外冷蓝路灯形成冷暖反差，空气中有真实生活旧物陈设感",
                "spatial_notes": "正打主视角面向客厅核心陈设与走廊入口；180度反打视角正对入户防盗门（门框贴有封条/胶带）；左侧通向阳台推拉门，右侧连接厨房与卫生间窄门。",
            },
            {
                "name": f"{series_title}·街道/院落外景过渡场",
                "importance": "supporting",
                "summary": "人物进出、装卸货与追逐交接的高复用外景锚点",
                "place_type": "外景",
                "time_of_day": "清晨/黄昏",
                "atmosphere": "自然天光带市井街巷潮湿地面反光，层次分明",
                "spatial_notes": "正打面向单元楼道口/院门与停放三轮车的空地；180度反打面向巷口马路与街边商铺招牌。",
            },
        ]

    drama_scenes: list[dict[str, Any]] = []
    scene_prompts_meta: list[dict[str, Any]] = []
    for idx, rs in enumerate(raw_scenes[:16], start=1):
        sid = f"scene-{idx:03d}"
        sname = str(rs.get("name") or f"场景{idx}").strip()
        ptype = str(rs.get("place_type") or "内景").strip()
        tod = str(rs.get("time_of_day") or "夜晚").strip()
        atmo = str(rs.get("atmosphere") or "写实电影冷暖戏剧光效").strip()
        spatial = str(rs.get("spatial_notes") or "明确区分正打主墙面与180度反打入户门方位，陈设固定不漂移").strip()
        four_view_prompt = build_scene_four_view_prompt(sname, visual_style, ptype, tod, atmo, spatial)

        imp = str(rs.get("importance") or "main")
        if imp not in ("main", "supporting", "minor"):
            imp = "main"

        scene_card: dict[str, Any] = {
            "id": sid,
            "kind": "scene",
            "name": sname,
            "key": _slug_key("scene", sname, idx),
            "summary": str(rs.get("summary") or f"{sname}（{ptype}·{tod}）")[:500],
            "visualNotes": f"【风格与光影】{visual_style}；{atmo}。【正反打空间锚点】{spatial}",
            "importance": imp,
            "confirmed": True,
            "createdAt": now_ms,
            "updatedAt": now_ms,
            "source": "ai",
            "placeType": ptype,
            "timeOfDay": tod,
            "atmosphere": atmo,
            "spatialNotes": spatial,
            "referenceImages": [],
        }
        drama_scenes.append(scene_card)
        scene_prompts_meta.append(
            {
                "asset_id": sid,
                "name": sname,
                "place_type": ptype,
                "time_of_day": tod,
                "four_view_prompt": four_view_prompt,
                "reverse_angle_prompt": (
                    f"生成一张16:9无人物电影空镜（180度反打机位）：{sname}（{ptype}·{tod}），"
                    f"严格按照空间锚点展示反打方向结构：{spatial}。光影：{atmo}。风格：{visual_style}。"
                ),
                "aspect_ratio": "16:9",
            }
        )

    # ── 3. 编译人物（对齐 4:5 上二下三五格定妆板 + 音色卡绑定 + 武器绑定） ──
    voice_by_name = {
        str(v.get("name", "")).strip(): v
        for v in ((voice_cast or {}).get("characters") or [])
        if isinstance(v, dict)
    }
    llm_chars_by_name = {
        str(c.get("name", "")).strip(): c
        for c in ((llm_extracted.get("characters") if isinstance(llm_extracted, dict) else None) or [])
        if isinstance(c, dict) and c.get("name")
    }

    merged_char_sources = list(raw_chars)
    seen_cnames = {str(c.get("name", "")).strip() for c in merged_char_sources}
    for cname, lc in llm_chars_by_name.items():
        if cname and cname not in seen_cnames:
            merged_char_sources.append(lc)
            seen_cnames.add(cname)

    drama_characters: list[dict[str, Any]] = []
    char_prompts_meta: list[dict[str, Any]] = []

    for idx, rc in enumerate(merged_char_sources[:20], start=1):
        cname = str(rc.get("name") or f"角色{idx}").strip()
        lc = llm_chars_by_name.get(cname, {})
        vc = voice_by_name.get(cname, {})
        cid = str(vc.get("character_id") or f"char-{idx:03d}")

        identity = str(lc.get("identity") or rc.get("role") or "核心角色").strip()
        age_band = str(lc.get("age_band") or vc.get("age_band") or "青年").strip()
        gender = str(lc.get("gender") or vc.get("gender") or "男").strip()
        personality = str(lc.get("personality") or rc.get("vivid_traits") or "").strip()[:500]
        appearance = str(lc.get("physical_appearance") or rc.get("vivid_traits") or f"{age_band}{gender}性，五官辨识度鲜明").strip()
        wardrobe_default = str(
            lc.get("wardrobe_default")
            or "日常市井实穿旧工装外套配深色长裤与耐磨旧运动鞋"
        ).strip()

        # 检测是否为非人形发声物件（如老座钟、马桶圈、晾衣架）
        is_object_speaker = any(k in f"{cname} {identity}" for k in ("座钟", "马桶", "晾衣架", "衣柜", "沙发", "油烟机", "灶台"))
        if is_object_speaker:
            sheet_prompt = build_prop_studio_prompt(
                cname,
                visual_style,
                appearance,
                "真实居家家具标准实体比例（非人形角色，通过柜门/指针/表面震动发声演绎）",
                needs_neutral_gray_backdrop(cname, appearance),
            )
            sheet_ratio = "1:1"
        else:
            sheet_prompt = build_character_4x5_prompt(cname, visual_style, appearance, wardrobe_default)
            sheet_ratio = "4:5"

        outfits_raw = lc.get("outfit_variants") if isinstance(lc.get("outfit_variants"), list) else []
        outfit_prompts = [
            {
                "label": str(o.get("label") or f"换装状态{oi}"),
                "wardrobe_desc": str(o.get("wardrobe_desc") or ""),
                "prompt": build_character_4x5_prompt(
                    cname,
                    visual_style,
                    appearance,
                    str(o.get("wardrobe_desc") or wardrobe_default),
                ),
            }
            for oi, o in enumerate(outfits_raw[:4], start=1)
            if isinstance(o, dict) and o.get("wardrobe_desc")
        ]

        rels_clean: list[dict[str, str]] = []
        for rel in (lc.get("relationships") if isinstance(lc.get("relationships"), list) else [])[:12]:
            if isinstance(rel, dict) and rel.get("targetName") and rel.get("relation"):
                rels_clean.append({"targetName": str(rel["targetName"]).strip(), "relation": str(rel["relation"]).strip()})

        voice_notes = str(vc.get("voice_notes") or str(rc.get("speech_style") or "吐字清晰贴合人设"))
        imp = str(lc.get("importance") or ("main" if idx <= 3 else "supporting"))
        if imp not in ("main", "supporting", "minor"):
            imp = "supporting"

        # 角色预设招牌动作定义（CharacterAction 无媒体时合法携带动作提示词）
        default_action_id = f"act-{cid}-signature"
        actions = [
            {
                "id": default_action_id,
                "category": "interacting",
                "name": f"{cname}·招牌神态动作",
                "prompt": f"{cname}（{wardrobe_default}）展现标志性肢体反应：{personality[:120]}",
                "media": [],
                "createdAt": now_ms,
                "updatedAt": now_ms,
            }
        ]

        w_ids = owner_to_weapon_ids.get(cname, [])
        char_card: dict[str, Any] = {
            "id": cid,
            "libraryOrder": idx - 1,
            "kind": "character",
            "name": cname,
            "key": _slug_key("char", cname, idx),
            "summary": f"{identity}。{personality[:220]}",
            "visualNotes": f"【外观骨相】{appearance} 【默认常服锁】{wardrobe_default}",
            "storyRole": identity,
            "importance": imp,
            "confirmed": True,
            "createdAt": now_ms,
            "updatedAt": now_ms,
            "source": "ai",
            "identity": identity,
            "ageBand": age_band,
            "gender": gender,
            "personality": personality,
            "wardrobeDefault": wardrobe_default,
            "voiceNotes": voice_notes,
            "relationships": rels_clean,
            "referenceImages": [],
            "voiceClips": [],
            "actions": actions,
        }
        if w_ids:
            char_card["weaponIds"] = w_ids

        drama_characters.append(char_card)
        char_prompts_meta.append(
            {
                "asset_id": cid,
                "name": cname,
                "is_object_speaker": is_object_speaker,
                "wardrobe_default": wardrobe_default,
                "aspect_ratio": sheet_ratio,
                "primary_sheet_prompt": sheet_prompt,
                "outfit_variants": outfit_prompts,
                "weapon_ids": w_ids,
            }
        )

    drama_library = {
        "version": 2,
        "lastExtract": {
            "at": now_ms,
            "scopeNote": f"NovelWriter 工业级前置制片编译：《{series_title}》",
            "kinds": ["character", "scene", "prop"],
        },
        "characters": drama_characters,
        "scenes": drama_scenes,
        "props": drama_props,
    }

    styled_bundle = {
        "schema_version": "nw-styled-assets/2.0",
        "generated_at": utc_now_iso(),
        "series_title": series_title,
        "visual_style_anchor": visual_style,
        "character_sheets": char_prompts_meta,
        "scene_sheets": scene_prompts_meta,
        "prop_sheets": prop_prompts_meta,
        "ai_canvas_drama_library": drama_library,
    }
    atomic_write_json(proj_dir / "drama" / "styled_assets.json", styled_bundle)
    return styled_bundle
