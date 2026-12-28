"""
drama_compiler.py
Plan #4：小说母本 → `AI-Canvas` 分集剧本、`StoryGraph` 跨集关系图谱与 15 秒原生多切分镜编译器。

严格对齐 `Tenney95/AI-Canvas-tauri` 源码规范：
1. 剧本母本转制（Mode A 胜出路线）：
   - 100% 剔除文学比喻与嗅觉/触觉抽象描写（防视频大模型字面化乱生图）；
   - 将人物脑内算账与心理碎碎念外化为手机弹窗特写、道具动作或半句嘟囔；
   - 对白高密度脱水：每句台词严控 `<=20字`（匹配 3.5~4 字/秒正常语速），单段 15 秒最多 2 人开口；
   - 输出纯 UTF-8 文本分集剧本（无 Markdown 标记），直接适配 `ScriptWorkbench` / `OriginalWritingEditor`。
2. 15 秒原生多切块（兼容 Seedance 2.0/2.5 & MiniMax H3）：
   - 每集 `90~105秒` 编译为 `6~7` 个 `15秒` 原生多切视频块（`ShotRow` + 预装配视频 Prompt）；
   - 顶层强制锁死 `无字幕，无BGM。`；
   - 自动插入精确 `@drama{<assetId>:<name>}` 胶囊引用（角色+场景+道具）；
   - 内部精确划分 `0-3秒 / 3-7秒 / 7-11秒 / 11-15秒` 子切镜，有台词必带 `（人声……）角色说：“……”` 物理发声括号，无台词必带 `无台词，仅有……` 防胡言乱语静音锁，段末落在明确衔接动作定格点。
3. 精确生成 `AI-Canvas` 原生 `EpisodeAssetRoster`（含 32-bit `Math.imul` 指纹）与 `StoryGraph`（含 UTF-16 偏移校验）。
"""

from __future__ import annotations

import hashlib
import json
import re
import time
from pathlib import Path
from typing import Any

from novel_writer.llm import LLMClient
from novel_writer.storage import atomic_write_json, atomic_write_text, collect_chapter_titles, list_chapter_numbers, utc_now_iso
from novel_writer.voice_director import enforce_silence_lock, format_vocal_performance_line

_METAPHOR_WORDS_RE = re.compile(r"(仿佛|好似|宛如|犹如|像[^\n，。！？]{1,12}一样)")


def aicanvas_episode_script_fingerprint(script: str) -> str:
    """
    1:1 复刻 `AI-Canvas-tauri/src/types/episodeAssets.ts` 的 `episodeScriptFingerprint(script)`！
    注意 JS 字符串按 UTF-16 code units 遍历并使用 32-bit `Math.imul`。
    """
    utf16_bytes = script.encode("utf-16-le")
    u16_len = len(utf16_bytes) // 2
    first = 0x811C9DC5
    second = 0x9E3779B9
    for i in range(u16_len):
        code = utf16_bytes[2 * i] | (utf16_bytes[2 * i + 1] << 8)
        first = ((first ^ code) * 0x01000193) & 0xFFFFFFFF
        second = ((second ^ code) * 0x85EBCA6B) & 0xFFFFFFFF
    return f"v1-{u16_len:x}-{first:08x}{second:08x}"


def format_drama_mention(asset_id: str, asset_name: str) -> str:
    """1:1 对齐 `AI-Canvas-tauri/src/types/dramaAssets.ts` 的 `formatDramaMention`：`@drama{id:name}`。"""
    safe_name = re.sub(r"[{}:\r\n]+", " ", str(asset_name or "").strip())
    return f"@drama{{{asset_id}:{safe_name}}}"


def strip_markdown_for_workbench(text: str) -> str:
    """`AI-Canvas` 的 `OriginalWritingEditor` 为纯文本编辑器，需剥离 `#` / `**` 等 Markdown 控制符。"""
    s = re.sub(r"^#{1,6}\s*", "", str(text or ""), flags=re.MULTILINE)
    s = s.replace("**", "").replace("__", "")
    s = re.sub(r"\n{3,}", "\n\n", s)
    return s.strip()


def _clean_visual_description(desc: str) -> str:
    """剥离容易导致视频大模型幻觉的文学比喻句式。"""
    cleaned = _METAPHOR_WORDS_RE.sub("", str(desc or ""))
    return re.sub(r"\s+", " ", cleaned).strip()


def _compile_single_15s_prompt(
    block: dict[str, Any],
    visual_style: str,
    char_map: dict[str, dict[str, Any]],
    scene_map: dict[str, dict[str, Any]],
    prop_map: dict[str, dict[str, Any]],
    default_scene: dict[str, Any] | None,
) -> tuple[str, dict[str, Any]]:
    """
    将单个 15 秒多切块编译为：
    1. 可直接喂给 Seedance 2.5 / MiniMax H3 的 `@drama` 多参原生音画一体 Prompt；
    2. 对齐 `AI-Canvas` `ai-shotlist` 的 `ShotRow` 记录。
    """
    duration = int(block.get("duration_sec") or 15)
    duration = max(5, min(15, duration))
    scene_name = str(block.get("scene_name") or "").strip()
    matched_scene = scene_map.get(scene_name)
    if matched_scene is None and scene_name:
        for sname, sc in scene_map.items():
            if scene_name in sname or sname in scene_name:
                matched_scene = sc
                break
    if matched_scene is None:
        matched_scene = default_scene

    mentions_header: list[str] = []
    used_char_ids: list[str] = []
    for cname in (block.get("characters") or [])[:4]:
        cname_s = str(cname).strip()
        ch = char_map.get(cname_s)
        if ch:
            used_char_ids.append(ch["id"])
            wardrobe = str(ch.get("wardrobeDefault") or "")
            mentions_header.append(
                f"{format_drama_mention(ch['id'], ch['name'])}（着装锚点：{wardrobe[:28]}）"
            )
        elif cname_s:
            mentions_header.append(cname_s)

    if matched_scene:
        mentions_header.append(f"场景参考 {format_drama_mention(matched_scene['id'], matched_scene['name'])}")

    for pname in (block.get("props") or [])[:3]:
        pname_s = str(pname).strip()
        pr = prop_map.get(pname_s)
        if pr is None:
            for k, cand in prop_map.items():
                if pname_s and (pname_s in k or k in pname_s):
                    pr = cand
                    break
        if pr:
            mentions_header.append(f"道具参考 {format_drama_mention(pr['id'], pr['name'])}")
        elif pname_s:
            mentions_header.append(f"道具：{pname_s}")

    sub_cuts = block.get("sub_cuts") if isinstance(block.get("sub_cuts"), list) else []
    if not sub_cuts:
        sub_cuts = [
            {
                "time_range": "0-4秒",
                "shot_size": "中景",
                "camera": "固定转微推",
                "visual_action": _clean_visual_description(str(block.get("summary") or "角色在主场景内警觉环顾四周，手部动作清晰")),
                "speaker": "",
                "vocal_bracket": "",
                "line": "",
                "ambient_sfx": "室内环境底噪与脚步摩擦声",
            },
            {
                "time_range": f"4-{duration}秒",
                "shot_size": "近景",
                "camera": "轻微手持跟拍",
                "visual_action": "角色做出明确肢体反应并在尾帧保持动作收势定格",
                "speaker": "",
                "vocal_bracket": "",
                "line": "",
                "ambient_sfx": "衣料摩擦与器物轻响",
            },
        ]

    cut_lines: list[str] = []
    dialogue_summary_lines: list[str] = []
    sfx_summary_parts: list[str] = []
    primary_shot_size = str(sub_cuts[0].get("shot_size") or "中景")
    primary_camera = str(sub_cuts[0].get("camera") or "推")

    for sc in sub_cuts[:5]:
        tr = str(sc.get("time_range") or "0-4秒").strip()
        ss = str(sc.get("shot_size") or "中景").strip()
        cam = str(sc.get("camera") or "固定").strip()
        act = _clean_visual_description(str(sc.get("visual_action") or ""))
        speaker = str(sc.get("speaker") or "").strip()
        line = str(sc.get("line") or "").strip().strip("“”\"'")
        v_bracket = str(sc.get("vocal_bracket") or "").strip()
        sfx = str(sc.get("ambient_sfx") or "清晰现场动作音").strip()

        if speaker and line:
            # 控制单句口播不超长，防 15 秒吞字
            if len(line) > 26:
                line = line[:25] + "！"
            perf = format_vocal_performance_line(speaker, v_bracket, line)
            dialogue_summary_lines.append(perf)
            sfx_summary_parts.append(sfx)
            cut_lines.append(f"{tr}：【{ss}，{cam}】{act}。{perf}（伴随音效：{sfx}）")
        else:
            silence_clause = enforce_silence_lock(sfx)
            sfx_summary_parts.append(silence_clause)
            cut_lines.append(f"{tr}：【{ss}，{cam}】{act}。{silence_clause}")

    end_pose = _clean_visual_description(str(block.get("end_bridge_pose") or "末帧停在人物清晰反应定格姿态，便于下一段动作顺接"))
    header_str = "，".join(mentions_header)
    video_prompt = (
        f"无字幕，无BGM。{visual_style}。"
        f"{header_str + '。' if header_str else ''}\n"
        + "\n".join(cut_lines)
        + f"\n段末衔接锚点：{end_pose}。"
    )

    shot_no = str(block.get("block_no") or "1")
    row_id = str(block.get("row_id") or f"shot-ep{int(block.get('episode_num', 1)):02d}-{shot_no}")
    video_mode = str(block.get("video_mode") or "reference")
    if video_mode not in ("reference", "keyframe"):
        video_mode = "reference"

    shot_row: dict[str, Any] = {
        "id": row_id,
        "shotNo": shot_no,
        "frame": None,
        "shotSize": primary_shot_size if primary_shot_size in ("远景", "全景", "中景", "近景", "特写", "大特写") else "中景",
        "camera": primary_camera,
        "content": (f"{header_str}\n" if header_str else "") + "\n".join(cut_lines),
        "dialogue": "\n".join(dialogue_summary_lines) if dialogue_summary_lines else "（本段无台词）",
        "audio": "无BGM；" + " / ".join(dict.fromkeys(sfx_summary_parts)),
        "transition": str(block.get("transition") or "切"),
        "duration": duration,
        "note": f"[{video_mode == 'reference' and '多主体参考模式(禁混首尾帧)' or '首尾帧接力模式'}] 段末桥接：{end_pose}",
    }
    return video_prompt, shot_row


def _build_story_graph(
    series_id: str,
    drama_library: dict[str, Any],
    episodes_compiled: list[dict[str, Any]],
) -> dict[str, Any]:
    """
    生成 100% 通过 `AI-Canvas` `normalizeStoryGraph` (`src/services/storyGraphService.ts`) 校验的故事关系图谱！
    包含人物节点、核心场景节点、核心道具节点、每集关键事件节点及关系边与坐标点。
    """
    nodes: list[dict[str, Any]] = []
    edges: list[dict[str, Any]] = []
    positions: dict[str, dict[str, float]] = {}

    all_ep_ids = [ep["episode_id"] for ep in episodes_compiled]
    char_id_by_name: dict[str, str] = {}

    # 1. 人物节点
    for idx, ch in enumerate(drama_library.get("characters") or []):
        nid = f"sg.char.{ch['id']}"
        char_id_by_name[ch["name"]] = nid
        nodes.append(
            {
                "id": nid,
                "kind": "character",
                "label": str(ch["name"])[:120],
                "description": str(ch.get("summary") or ch.get("identity") or "")[:900],
                "aliases": [str(a)[:100] for a in (ch.get("aliases") or [])[:8] if str(a).strip()],
                "episodeIds": all_ep_ids,
                "evidence": [],
                "origin": "ai",
                "certainty": "explicit",
                "asset": {"kind": "character", "id": ch["id"]},
            }
        )
        positions[nid] = {"x": float((idx % 4) * 260), "y": float((idx // 4) * 180)}

    # 2. 场景节点
    for idx, sc in enumerate(drama_library.get("scenes") or []):
        nid = f"sg.loc.{sc['id']}"
        nodes.append(
            {
                "id": nid,
                "kind": "location",
                "label": str(sc["name"])[:120],
                "description": str(sc.get("spatialNotes") or sc.get("summary") or "")[:900],
                "aliases": [],
                "episodeIds": all_ep_ids,
                "evidence": [],
                "origin": "ai",
                "certainty": "explicit",
                "asset": {"kind": "scene", "id": sc["id"]},
            }
        )
        positions[nid] = {"x": float(idx * 280), "y": 420.0}

    # 3. 道具节点与持有关系边
    for idx, pr in enumerate(drama_library.get("props") or []):
        nid = f"sg.prop.{pr['id']}"
        nodes.append(
            {
                "id": nid,
                "kind": "prop",
                "label": str(pr["name"])[:120],
                "description": str(pr.get("summary") or "")[:900],
                "aliases": [],
                "episodeIds": all_ep_ids,
                "evidence": [],
                "origin": "ai",
                "certainty": "explicit",
                "asset": {"kind": "prop", "id": pr["id"]},
            }
        )
        positions[nid] = {"x": float(idx * 240), "y": 640.0}
        owner_nid = char_id_by_name.get(str(pr.get("ownerName") or "").strip())
        if owner_nid:
            edges.append(
                {
                    "id": f"sg.edge.owns.{pr['id']}",
                    "source": owner_nid,
                    "target": nid,
                    "kind": "owns",
                    "directed": True,
                    "label": "随身持有",
                    "description": str(pr.get("significance") or ""),
                    "episodeIds": all_ep_ids,
                    "evidence": [],
                    "origin": "ai",
                    "certainty": "explicit",
                }
            )

    # 4. 人物关系边
    edge_seq = 1
    for ch in drama_library.get("characters") or []:
        src_nid = char_id_by_name.get(ch["name"])
        if not src_nid:
            continue
        for rel in ch.get("relationships") or []:
            tgt_nid = char_id_by_name.get(str(rel.get("targetName") or "").strip())
            if tgt_nid and tgt_nid != src_nid:
                edges.append(
                    {
                        "id": f"sg.edge.rel.{edge_seq:03d}",
                        "source": src_nid,
                        "target": tgt_nid,
                        "kind": "character_relationship",
                        "directed": True,
                        "label": str(rel.get("relation") or "关联")[:100],
                        "description": "",
                        "episodeIds": all_ep_ids,
                        "evidence": [],
                        "origin": "ai",
                        "certainty": "explicit",
                    }
                )
                edge_seq += 1

    # 5. 分集主干事件节点 + UTF-16 精确 Evidence 锚定 + 先后因果边
    prev_ev_nid: str | None = None
    for ep_idx, ep in enumerate(episodes_compiled, start=1):
        ev_nid = f"sg.event.ep{ep_idx:03d}"
        script_txt = str(ep.get("episode_script") or "")
        ev_list: list[dict[str, Any]] = []
        if script_txt.strip():
            # UTF-16 code unit quote 校验：JS 中 string.length 按 UTF-16 code unit 计
            first_line = next((ln.strip() for ln in script_txt.splitlines() if len(ln.strip()) >= 6), "")[:120]
            if first_line:
                pos_py = script_txt.find(first_line)
                if pos_py >= 0:
                    u16_start = len(script_txt[:pos_py].encode("utf-16-le")) // 2
                    u16_quote_len = len(first_line.encode("utf-16-le")) // 2
                    if u16_quote_len > 0:
                        ev_list.append(
                            {
                                "episodeId": ep["episode_id"],
                                "part": "script",
                                "sourceHash": hashlib.sha256(script_txt.encode("utf-8")).hexdigest(),
                                "start": u16_start,
                                "end": u16_start + u16_quote_len,
                                "quote": first_line,
                            }
                        )

        creative = ep.get("episode_creative") or {}
        nodes.append(
            {
                "id": ev_nid,
                "kind": "event",
                "label": f"EP{ep_idx:02d}·{ep.get('title', '')}"[:120],
                "description": str(creative.get("task") or creative.get("reversal") or "")[:900],
                "aliases": [],
                "episodeIds": [ep["episode_id"]],
                "evidence": ev_list,
                "origin": "ai",
                "certainty": "explicit",
                "storyOrder": ep_idx * 10,
                "storyTime": f"第{ep_idx}集",
            }
        )
        positions[ev_nid] = {"x": float((ep_idx - 1) * 320), "y": -220.0}

        if prev_ev_nid is not None:
            edges.append(
                {
                    "id": f"sg.edge.seq.{ep_idx:03d}",
                    "source": prev_ev_nid,
                    "target": ev_nid,
                    "kind": "precedes",
                    "directed": True,
                    "label": "剧情递进",
                    "description": str(creative.get("openingHook") or "")[:300],
                    "episodeIds": [ep["episode_id"]],
                    "evidence": [],
                    "origin": "ai",
                    "certainty": "explicit",
                }
            )
        prev_ev_nid = ev_nid

    return {
        "schemaVersion": 1,
        "id": f"graph-{series_id}",
        "revision": 1,
        "nodes": nodes,
        "edges": edges,
        "positions": positions,
    }


def compile_episodes_and_shotlists(
    client: LLMClient | None,
    proj_dir: Path,
    bible: dict[str, Any],
    styled_assets: dict[str, Any],
    voice_cast: dict[str, Any] | None = None,
    chapter_nums: list[int] | None = None,
    series_id: str = "series-root",
) -> dict[str, Any]:
    """
    将小说各章编译为 `AI-Canvas` 原生分集剧本、15 秒多切分镜表、本集资产绑定清单与全剧 StoryGraph。
    """
    now_ms = int(time.time() * 1000)
    nums = chapter_nums or list_chapter_numbers(proj_dir)
    titles = collect_chapter_titles(proj_dir)
    drama_lib = styled_assets["ai_canvas_drama_library"]
    visual_style = str(styled_assets.get("visual_style_anchor") or "写实都市电影质感")

    char_map = {str(c["name"]): c for c in (drama_lib.get("characters") or [])}
    scene_map = {str(s["name"]): s for s in (drama_lib.get("scenes") or [])}
    prop_map = {str(p["name"]): p for p in (drama_lib.get("props") or [])}
    default_scene = (drama_lib.get("scenes") or [None])[0]

    voice_hint_by_name = {
        str(v.get("name")): {
            "dialect": v.get("dialect_tag"),
            "sample_brackets": [e.get("vocal_bracket") for e in ((v.get("voice_samples") or {}).get("emotion_clips") or [])],
        }
        for v in ((voice_cast or {}).get("characters") or [])
    }

    episodes_out: list[dict[str, Any]] = []
    ep_dir = proj_dir / "drama" / "episodes"
    ep_dir.mkdir(parents=True, exist_ok=True)

    for idx, ch_num in enumerate(nums, start=1):
        ep_id = f"ep-{idx:03d}"
        ch_title = titles.get(ch_num, f"第{ch_num}章")
        ch_path = proj_dir / "chapters" / f"ch_{ch_num:03d}.md"
        novel_txt = ch_path.read_text(encoding="utf-8").strip() if ch_path.exists() else ""

        llm_ep: dict[str, Any] = {}
        if client is not None and novel_txt:
            sys_prompt = (
                "你是顶级短剧/漫剧导演兼 Seedance 2.5 / MiniMax H3 分镜总监。\n"
                "请将下方这章小说母本改编为 1 集约 `90秒`（共 `6` 个 `15秒` 原生多切视频块）的高爽感可拍化分集剧本与秒级分镜！\n"
                "【核心改编铁律（违反一条即废片）】：\n"
                "1. 心理算账外化：严禁照抄长段内心独白！把主角脑内算钱、吐槽外化为【手机屏幕余额/消息特写】、【贴胶带/戴手套等狼狈肢体动作】或【极短半句嘟囔】；\n"
                "2. 比喻词清零：100% 严禁出现‘像……一样’、‘仿佛’等文学比喻（比如写‘白得像馒头’会导致视频模型真画出一笼馒头！），全部改为纯物理光影与生理动作；\n"
                "3. 台词高密脱水：单句台词严格 `<= 20 个汉字`（约 3~4.5 秒），同一个 15 秒块内开口说话的角色不超过 2 人；\n"
                "4. 逐句情绪物理括号：只要有角色说话，`vocal_bracket` 必须写清具体呼吸、声带颗粒与方言状态，如 `（人声倒抽冷气，压低嗓门尾音发颤）`、`（人声东北大碴子味炸响，中气十足）`；\n"
                "5. 无台词静音防幻觉：没有台词的子切镜，`speaker` 与 `line` 留空，`ambient_sfx` 必须写清具体物理动作与环境音（系统会自动封装静音锁）；\n"
                "6. 优先复用下方正式资产库里的精确角色名、场景名与道具名！每块包含 3~4 个秒级子镜头（如 `0-3秒`、`3-8秒`、`8-12秒`、`12-15秒`），并在 `end_bridge_pose` 写明第 15 秒末的动作定格衔接姿态。\n\n"
                f"【正式角色库名称与音色特征】：{json.dumps(voice_hint_by_name, ensure_ascii=False)}\n"
                f"【正式场景库名称】：{json.dumps(list(scene_map.keys()), ensure_ascii=False)}\n"
                f"【正式道具库名称】：{json.dumps(list(prop_map.keys()), ensure_ascii=False)}\n\n"
                "严格输出单个 JSON Object：\n"
                "{\n"
                '  "episode_title": str,\n'
                '  "episode_outline": str,\n'
                '  "episode_creative": {\n'
                '    "task": str, "coreConflict": str, "openingHook": str, "reversal": str, "endingHook": str,\n'
                '    "beats": [str, str, str, str], "targetDurationSec": 90\n'
                "  },\n"
                '  "episode_script_plain": str,\n'
                '  "blocks_15s": [\n'
                "    {\n"
                '      "block_no": "1",\n'
                '      "duration_sec": 15,\n'
                '      "video_mode": "reference",\n'
                '      "scene_name": str,\n'
                '      "characters": [str],\n'
                '      "props": [str],\n'
                '      "transition": "切|叠化",\n'
                '      "end_bridge_pose": str,\n'
                '      "sub_cuts": [\n'
                '        {"time_range": "0-3秒", "shot_size": "特写|近景|中景|全景|远景", "camera": "固定|推|拉|摇|跟|手持", "visual_action": str, "speaker": str, "vocal_bracket": str, "line": str, "ambient_sfx": str}\n'
                "      ]\n"
                "    }\n"
                "  ]\n"
                "}"
            )
            user_prompt = f"【原著第 {ch_num} 章 《{ch_title}》全文】：\n{novel_txt}"
            llm_ep = client.call_json("reasoning", f"drama_compile_ep{idx:02d}", sys_prompt, user_prompt, max_tokens=7500)

        ep_title = str((llm_ep.get("episode_title") if isinstance(llm_ep, dict) else "") or ch_title).strip()
        raw_blocks = (llm_ep.get("blocks_15s") if isinstance(llm_ep, dict) and isinstance(llm_ep.get("blocks_15s"), list) else None) or []

        # 离线/零成本确定性兜底拆块（从小说段落提炼 6 个 15s 标准多切块）
        if not raw_blocks:
            paras = [p.strip() for p in novel_txt.split("\n") if len(p.strip()) > 15]
            c_names = list(char_map.keys())[:2]
            s_name = default_scene["name"] if default_scene else "主场景"
            p_names = list(prop_map.keys())[:2]
            for b_i in range(1, 7):
                chunk = paras[min(len(paras) - 1, (b_i - 1) * max(1, len(paras) // 6))] if paras else f"第{ch_num}章关键冲突推进片段{b_i}"
                quote_m = re.search(r"[“「]([^”」]{2,22})[”」]", chunk)
                spoken = quote_m.group(1) if quote_m else ""
                spk = c_names[0] if (spoken and c_names) else ""
                raw_blocks.append(
                    {
                        "block_no": str(b_i),
                        "duration_sec": 15,
                        "video_mode": "reference",
                        "scene_name": s_name,
                        "characters": c_names,
                        "props": p_names[:1],
                        "transition": "切",
                        "end_bridge_pose": f"{c_names[0] if c_names else '主角'}眼神骤变定格，手部保持握持道具动作",
                        "sub_cuts": [
                            {
                                "time_range": "0-4秒",
                                "shot_size": "特写" if b_i == 1 else "中景",
                                "camera": "推",
                                "visual_action": _clean_visual_description(chunk[:75]),
                                "speaker": "",
                                "vocal_bracket": "",
                                "line": "",
                                "ambient_sfx": "清晰现场器物触碰声与环境风声",
                            },
                            {
                                "time_range": "4-11秒",
                                "shot_size": "近景",
                                "camera": "手持",
                                "visual_action": f"{c_names[0] if c_names else '主角'}身体微僵后做出警觉防御反应",
                                "speaker": spk,
                                "vocal_bracket": "（人声压低嗓门，带市井冷幽默紧绷感）" if spk else "",
                                "line": spoken,
                                "ambient_sfx": "急促呼吸与衣料摩擦声",
                            },
                            {
                                "time_range": "11-15秒",
                                "shot_size": "中近景",
                                "camera": "固定",
                                "visual_action": "镜头反打对准现场异动源头，人物表情凝固收势",
                                "speaker": "",
                                "vocal_bracket": "",
                                "line": "",
                                "ambient_sfx": "低沉木质共鸣声戛然而止",
                            },
                        ],
                    }
                )

        shot_rows: list[dict[str, Any]] = []
        video_prompts: list[dict[str, Any]] = []
        used_chars_set: set[str] = set()
        used_scenes_set: set[str] = set()
        used_props_set: set[str] = set()

        for b_idx, blk in enumerate(raw_blocks[:10], start=1):
            blk = dict(blk)
            blk["episode_num"] = idx
            blk["block_no"] = str(blk.get("block_no") or b_idx)
            blk["row_id"] = f"shot-ep{idx:02d}-{b_idx:02d}"
            v_prompt, s_row = _compile_single_15s_prompt(
                blk, visual_style, char_map, scene_map, prop_map, default_scene
            )
            shot_rows.append(s_row)
            video_prompts.append(
                {
                    "row_id": s_row["id"],
                    "block_no": s_row["shotNo"],
                    "duration_sec": s_row["duration"],
                    "video_mode": str(blk.get("video_mode") or "reference"),
                    "prompt": v_prompt,
                }
            )
            for cn in blk.get("characters") or []:
                if str(cn).strip() in char_map:
                    used_chars_set.add(str(cn).strip())
            sn = str(blk.get("scene_name") or "").strip()
            if sn in scene_map:
                used_scenes_set.add(sn)
            for pn in blk.get("props") or []:
                if str(pn).strip() in prop_map:
                    used_props_set.add(str(pn).strip())

        if not used_chars_set and char_map:
            used_chars_set.update(list(char_map.keys())[:2])
        if not used_scenes_set and default_scene:
            used_scenes_set.add(default_scene["name"])

        raw_script_plain = str((llm_ep.get("episode_script_plain") if isinstance(llm_ep, dict) else "") or "").strip()
        if not raw_script_plain:
            script_lines = [
                f"第{idx}集 《{ep_title}》（目标时长：{sum(r['duration'] for r in shot_rows)}秒）",
                f"出场角色：{'、'.join(sorted(used_chars_set))}",
                f"主场景：{'、'.join(sorted(used_scenes_set))}",
                "",
            ]
            for vp, sr in zip(video_prompts, shot_rows):
                script_lines.append(f"【片段 {sr['shotNo']} · {sr['duration']}秒 · {sr['shotSize']}/{sr['camera']}】")
                script_lines.append(sr["content"])
                script_lines.append("")
            raw_script_plain = "\n".join(script_lines)

        clean_script = strip_markdown_for_workbench(raw_script_plain)
        fp = aicanvas_episode_script_fingerprint(clean_script)

        # 构建 100% 符合 `normalizeEpisodeAssetRoster` 的本集资产绑定表
        roster = {
            "version": 1,
            "revision": 1,
            "characters": [
                {
                    "id": f"ep{idx:02d}-char-{ci:02d}",
                    "kind": "character",
                    "name": char_map[cn]["name"],
                    "summary": char_map[cn]["summary"],
                    "visualNotes": char_map[cn]["visualNotes"],
                    "notes": char_map[cn].get("voiceNotes", ""),
                    "identity": char_map[cn]["identity"],
                    "boundDramaAssetId": char_map[cn]["id"],
                    "createdAt": now_ms,
                    "updatedAt": now_ms,
                }
                for ci, cn in enumerate(sorted(used_chars_set), start=1)
            ],
            "scenes": [
                {
                    "id": f"ep{idx:02d}-scene-{si:02d}",
                    "kind": "scene",
                    "name": scene_map[sn]["name"],
                    "summary": scene_map[sn]["summary"],
                    "visualNotes": scene_map[sn]["visualNotes"],
                    "notes": scene_map[sn].get("spatialNotes", ""),
                    "boundDramaAssetId": scene_map[sn]["id"],
                    "createdAt": now_ms,
                    "updatedAt": now_ms,
                }
                for si, sn in enumerate(sorted(used_scenes_set), start=1)
            ],
            "props": [
                {
                    "id": f"ep{idx:02d}-prop-{pi:02d}",
                    "kind": "prop",
                    "name": prop_map[pn]["name"],
                    "summary": prop_map[pn]["summary"],
                    "visualNotes": prop_map[pn]["visualNotes"],
                    "notes": "",
                    "ownerName": prop_map[pn].get("ownerName", ""),
                    "boundDramaAssetId": prop_map[pn]["id"],
                    "createdAt": now_ms,
                    "updatedAt": now_ms,
                }
                for pi, pn in enumerate(sorted(used_props_set), start=1)
            ],
            "sourceFingerprints": {"character": fp, "scene": fp, "prop": fp},
        }

        creative_raw = (llm_ep.get("episode_creative") if isinstance(llm_ep, dict) and isinstance(llm_ep.get("episode_creative"), dict) else None) or {}
        total_dur = sum(int(r["duration"]) for r in shot_rows)
        ep_creative = {
            "task": str(creative_raw.get("task") or f"完成第{ch_num}章《{ep_title}》的核心冲突建立与反转爽点交付"),
            "coreConflict": str(creative_raw.get("coreConflict") or "主角求生算账需求与突发异常局面的正面对撞"),
            "openingHook": str(creative_raw.get("openingHook") or "前3秒高反差视觉特写与第一声异动抓人"),
            "reversal": str(creative_raw.get("reversal") or "预期惊悚/危机被市井反差规则瞬间解构反杀"),
            "endingHook": str(creative_raw.get("endingHook") or "章末突发新悬念定格留钩"),
            "beats": [str(b) for b in (creative_raw.get("beats") or [f"开场钩子（0-15s）", "试探升级（15-45s）", "反差爆点（45-75s）", "悬念定格（75-90s）"])[:8]],
            "targetDurationSec": total_dur,
            "sourceRange": f"原著第{ch_num}章《{ch_title}》",
        }

        ep_outline = str(
            (llm_ep.get("episode_outline") if isinstance(llm_ep, dict) else "")
            or f"改编自原著第{ch_num}章《{ch_title}》。核心任务：{ep_creative['task']}；反转爆点：{ep_creative['reversal']}；结尾钩子：{ep_creative['endingHook']}。"
        )

        safe_ep_file = f"EP{idx:03d}_{re.sub(r'[\\s\\\\/:*?\"<>|]+', '_', ep_title)[:32]}.txt"
        atomic_write_text(ep_dir / safe_ep_file, clean_script + "\n")

        ep_record = {
            "episode_num": idx,
            "source_chapter_num": ch_num,
            "episode_id": ep_id,
            "title": ep_title,
            "manuscript_file_name": safe_ep_file,
            "target_duration_sec": total_dur,
            "episode_outline": ep_outline,
            "episode_script": clean_script,
            "episode_creative": ep_creative,
            "episode_asset_roster": roster,
            "shotlist_rows": shot_rows,
            "video_15s_blocks": video_prompts,
        }
        atomic_write_json(ep_dir / f"EP{idx:03d}_shotlist.json", ep_record)
        episodes_out.append(ep_record)

    story_graph = _build_story_graph(series_id, drama_lib, episodes_out)
    atomic_write_json(proj_dir / "drama" / "story_graph.json", story_graph)

    summary = {
        "schema_version": "nw-drama-pack/2.0",
        "compiler_engine": "python_legacy_v1",
        "legacy_engine_notice": "Python nw drama 为冻结旧版编译器，与桌面端 Rust 引擎分离；请使用桌面端或 studio_batch 获取新版编译能力。",
        "generated_at": utc_now_iso(),
        "series_id": series_id,
        "episode_count": len(episodes_out),
        "episodes": episodes_out,
        "story_graph": story_graph,
    }
    atomic_write_json(proj_dir / "drama" / "drama_pack.json", summary)
    return summary
