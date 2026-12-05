"""
script_compiler.py
小说章节 -> 多角色有声读物剧本编译器 + 去重呼吸铁律后处理器（Anti-Breath Guard）。

核心不变量：
1. 严禁给旁白（Narrator）注入 `[serious]` / `[fearful]` / `[slow]` / `[sigh]` 等重呼吸标签；
2. 旁白单句自动按自然标点切分为 `<= 22` 字短句，彻底杜绝长句吸气声；
3. 角色台词保留情绪演技标签，并自动映射为 Doubao 3.0 与 Fish Audio 均兼容的标准方括号标签。
"""

from __future__ import annotations

import json
import re
from pathlib import Path
from typing import Any

from novel_writer.audiobook.config import load_audio_presets
from novel_writer.audiobook.verbatim_parser import parse_chapter_verbatim
from novel_writer.llm import LLMClient
from novel_writer.storage import read_json

VERBATIM_TAGGER_PROMPT = """你是商业多人有声小说配音导演。下面是一整章已编号的原著文本，绝不能删减或改写原文，只输出 JSON：
1) mood（suspense_tension | urban_light | comedy_quirky | warm_emotional | epic_action | none）
2) characters（所有开口角色，含旁白，含 name/gender/role/persona）
3) dialogue_cast（仅针对 is_dialogue=true 的 id，给 {"speaker": "角色名", "tags": ["calm"]}；若其实是书信/招牌转述则 speaker="旁白"）
4) sfx_cues（2~6 处物理动作编号映射到简短中文词，如 {"15": "木门打开"}）
严格输出 JSON Object：{"title":"...","mood":"...","characters":[...],"dialogue_cast":{...},"sfx_cues":{...}}"""

NARRATOR_ALIASES = {"旁白", "叙述", "叙述者", "解说", "narrator", "narration"}
_BRACKET_TAG_RE = re.compile(r"\[([^\]]+)\]")
_CJK_OR_WORD_RE = re.compile(r"[\u4e00-\u9fffA-Za-z0-9]")

SYSTEM_PROMPT = """你是顶级商业多人有声小说导演（喜马拉雅 / 微信听书精品有声书标准），负责把小说章节改编为“闭着眼睛也能 100% 听懂画面与人物关系”的纯音频多人有声读物（不要写成无铺垫的干瘪剧本！）。

必须严格遵守以下五大有声小说铁律：
1. 【耳朵就是镜头 · 严禁无铺垫空降台词】听众看不到画面！凡是新角色首次开口，或场景/说话人切换时，旁白必须先自然交代“谁、长什么样/在干什么、对着谁说话”，再引出对白！
2. 【聚焦 1~2 场戏肉 · 严控角色 <= 4 个】50~70 秒精华版必须聚焦本章最核心、最好玩的 1~2 场戏，全篇发声角色严格 <= 4 个（含旁白），果断删掉一闪而过的过场龙套；设定里不会说话的角色由旁白叙述。
3. 【旁白与去呼吸铁律】旁白（speaker 固定叫 "旁白"）占比 50%~60%，保留原著叙事韵味与幽默感；旁白绝对禁止任何情感/气口标签（不要写 [serious]/[fearful]/[slow]/[sigh]/[whisper]），且每条旁白正文严格 <= 22 个汉字。
4. 【角色演技与听觉避坑】角色对话可加 1~2 个英文方括号表演标签：[shouting], [nervous], [whispering], [soft tone], [excited], [angry], [laughing], [calm], [surprised], [sad]。避免易错读生僻多音字。
5. 【物理动作音效 sfx_cue + BGM 剧情弧 bgm_cue】
   - sfx_cue：仅在发生真实物理动作/环境切场的 2~4 处填简短中文动作词（如 "海浪"、"木门打开"、"关门"、"落水"、"翻书"、"撕纸"、"夜晚"），其余填 ""。
   - bgm_cue：必须标出全集唯一 1 处最强爆发/金句为 "climax_mute"、转场留白段为 "scene_break_silence"、结尾悬念钩子为 "ending_return"，其余为 "normal"。

严格输出 JSON，不要包含 Markdown 围栏以外的多余解释：
{
  "title": "本集有声书标题",
  "mood": "suspense_tension | urban_light | comedy_quirky | warm_emotional | epic_action | none",
  "characters": [
    {"name": "旁白", "gender": "male", "role": "narrator", "persona": "温和沉稳的有声书讲书人"},
    {"name": "角色名", "gender": "male | female", "role": "protagonist | supporting", "persona": "年龄、身份与声线气质"}
  ],
  "lines": [
    {
      "scene": 1,
      "speaker": "旁白",
      "text": "纯文本（无标签）",
      "tags": [],
      "bgm_cue": "normal",
      "sfx_cue": "海浪",
      "gap_after_ms": 240
    }
  ]
}"""


def is_narrator(speaker: str) -> bool:
    return (speaker or "").strip().lower() in NARRATOR_ALIASES


def _count_spoken_chars(text: str) -> int:
    clean = _BRACKET_TAG_RE.sub("", text or "")
    return len(_CJK_OR_WORD_RE.findall(clean))


def split_narrator_text(text: str, max_chars: int = 22) -> list[str]:
    """将超长旁白按自然标点切分为 `<= max_chars` 字的干脆短句，避免 TTS 长句换气。"""
    clean = re.sub(r"\s+", " ", _BRACKET_TAG_RE.sub("", text or "")).strip()
    if not clean:
        return []
    if _count_spoken_chars(clean) <= max_chars:
        return [clean]

    # 先按强句末标点切分，再对仍超长的句子按逗号/顿号/分号细分
    raw_clauses = [c.strip() for c in re.split(r"(?<=[。！？!?；;…])", clean) if c.strip()]
    sub_clauses: list[str] = []
    for clause in raw_clauses:
        if _count_spoken_chars(clause) <= max_chars:
            sub_clauses.append(clause)
        else:
            parts = [p.strip() for p in re.split(r"(?<=[，,、：:])", clause) if p.strip()]
            for part in parts:
                if _count_spoken_chars(part) <= max_chars:
                    sub_clauses.append(part)
                else:
                    # 极端无标点长句硬切
                    buf = ""
                    for ch in part:
                        buf += ch
                        if _count_spoken_chars(buf) >= max_chars:
                            sub_clauses.append(buf.strip())
                            buf = ""
                    if buf.strip():
                        sub_clauses.append(buf.strip())

    # 合并过短相邻片段（仍严格 <= max_chars）
    merged: list[str] = []
    for seg in sub_clauses:
        if (
            merged
            and _count_spoken_chars(merged[-1]) + _count_spoken_chars(seg) <= max_chars
            and not merged[-1].endswith(("。", "！", "？", "!", "?"))
        ):
            merged[-1] = merged[-1] + seg
        else:
            merged.append(seg)
    return [m for m in merged if m.strip()]


def sanitize_line_tags(
    speaker: str,
    raw_text: str,
    raw_tags: list[str] | None,
    banned_narrator_tags: set[str],
    allowed_char_tags: set[str],
) -> tuple[str, list[str]]:
    """剥离正文内联标签并按去重呼吸铁律过滤。"""
    inline_tags = [t.strip().lower() for t in _BRACKET_TAG_RE.findall(raw_text or "") if t.strip()]
    plain = re.sub(r"\s+", " ", _BRACKET_TAG_RE.sub("", raw_text or "")).strip()
    all_tags = [str(t).strip().lower() for t in (raw_tags or []) if str(t).strip()] + inline_tags

    if is_narrator(speaker):
        # 旁白彻底剥离一切重呼吸与情绪标签
        return plain, []

    kept: list[str] = []
    for tag in all_tags:
        if tag in allowed_char_tags and tag not in kept:
            kept.append(tag)
        if len(kept) >= 2:
            break
    return plain, kept


def format_tts_text(plain_text: str, tags: list[str], provider: str, speaker: str) -> str:
    """根据目标 TTS 引擎生成最终朗读文本（旁白永远零标签）。"""
    clean = plain_text.strip()
    if is_narrator(speaker) or not tags:
        return clean

    mapped: list[str] = []
    for t in tags:
        tl = t.lower().strip()
        if provider == "doubao":
            if tl == "whispering":
                tl = "whisper"
            elif tl == "laughing":
                tl = "laugh"
            elif tl == "soft tone":
                tl = "calm"
        else:  # fish
            if tl == "whisper":
                tl = "whispering"
            elif tl == "laugh":
                tl = "laughing"
        mapped.append(f"[{tl}]")
    return f"{' '.join(mapped)} {clean}".strip()


def enforce_anti_breath_rules(
    script: dict[str, Any],
    workspace_root: Path | None = None,
) -> dict[str, Any]:
    """对任意剧本执行确定性去重呼吸硬化：旁白零标签 + <=22 字切句 + 规范 bgm_cue。"""
    presets = load_audio_presets(workspace_root)
    rules = presets.get("anti_breath_rules", {})
    max_chars = int(rules.get("max_narrator_clause_chars", 22))
    banned_narrator = {str(t).lower() for t in rules.get("banned_narrator_tags", [])}
    allowed_char = {str(t).lower() for t in rules.get("allowed_character_tags", [])}

    valid_cues = {"normal", "climax_mute", "scene_break_silence", "ending_return"}
    normalized_lines: list[dict[str, Any]] = []
    seen_speakers: list[str] = []

    for raw in script.get("lines") or []:
        if not isinstance(raw, dict):
            continue
        speaker = str(raw.get("speaker") or "旁白").strip() or "旁白"
        if speaker not in seen_speakers:
            seen_speakers.append(speaker)
        scene = max(1, int(raw.get("scene") or 1))
        cue = str(raw.get("bgm_cue") or "normal").strip()
        if cue not in valid_cues:
            cue = "normal"
        gap_ms = max(120, min(1400, int(raw.get("gap_after_ms") or 240)))
        sfx_cue = str(raw.get("sfx_cue") or "").strip()

        plain, clean_tags = sanitize_line_tags(
            speaker,
            str(raw.get("text") or ""),
            raw.get("tags") if isinstance(raw.get("tags"), list) else [],
            banned_narrator,
            allowed_char,
        )
        if not plain:
            continue

        if is_narrator(speaker):
            clauses = split_narrator_text(plain, max_chars=max_chars)
            for idx, clause in enumerate(clauses):
                is_last = idx == len(clauses) - 1
                normalized_lines.append(
                    {
                        "index": len(normalized_lines),
                        "scene": scene,
                        "speaker": "旁白",
                        "text": clause,
                        "tags": [],
                        "bgm_cue": cue if (idx == 0 or cue == "scene_break_silence") else "normal",
                        "sfx_cue": sfx_cue if idx == 0 else "",
                        "gap_after_ms": max(gap_ms, 240) if is_last else 170,
                    }
                )
        else:
            normalized_lines.append(
                {
                    "index": len(normalized_lines),
                    "scene": scene,
                    "speaker": speaker,
                    "text": plain,
                    "tags": clean_tags,
                    "bgm_cue": cue,
                    "sfx_cue": sfx_cue,
                    "gap_after_ms": max(gap_ms, 280),
                }
            )

    if len(normalized_lines) >= 5:
        if not any(ln["bgm_cue"] == "climax_mute" for ln in normalized_lines):
            for ln in normalized_lines:
                if not is_narrator(ln["speaker"]) and (
                    any(t in ("shouting", "angry") for t in ln["tags"]) or "！" in ln["text"]
                ):
                    ln["bgm_cue"] = "climax_mute"
                    ln["gap_after_ms"] = max(ln["gap_after_ms"], 460)
                    break
        if not any(ln["bgm_cue"] == "ending_return" for ln in normalized_lines):
            normalized_lines[-2]["bgm_cue"] = "ending_return"

    # 补全 characters 列表，确保每个出现的 speaker 都在 cast 候选里
    raw_chars = [c for c in (script.get("characters") or []) if isinstance(c, dict) and c.get("name")]
    char_by_name = {str(c["name"]).strip(): dict(c) for c in raw_chars}
    if "旁白" not in char_by_name:
        char_by_name["旁白"] = {
            "name": "旁白",
            "gender": "male",
            "role": "narrator",
            "persona": "沉稳利落的旁白声线",
        }
    for sp in seen_speakers:
        key = "旁白" if is_narrator(sp) else sp
        if key not in char_by_name:
            char_by_name[key] = {
                "name": key,
                "gender": "male",
                "role": "supporting",
                "persona": "自然贴合角色性格的声线",
            }

    out = dict(script)
    out["mood"] = str(script.get("mood") or "suspense_tension")
    out["characters"] = list(char_by_name.values())
    out["lines"] = normalized_lines
    return out


def auto_assign_doubao_voices(
    characters: list[dict[str, Any]],
    workspace_root: Path | None = None,
) -> dict[str, dict[str, str]]:
    """按性别与角色定位为每个角色自动分配互不重复的豆包 Seed-TTS 3.0 官方音色。"""
    presets = load_audio_presets(workspace_root)
    voices = presets.get("doubao_v3_voices", [])
    used_ids: set[str] = set()
    cast: dict[str, dict[str, str]] = {}

    for ch in characters:
        name = str(ch.get("name") or "").strip()
        if not name:
            continue
        gender = str(ch.get("gender") or "male").lower()
        role = str(ch.get("role") or ("narrator" if is_narrator(name) else "supporting")).lower()

        chosen = None
        for v in voices:
            if v["id"] in used_ids:
                continue
            if v.get("gender") == gender and v.get("role") == role:
                chosen = v
                break
        if chosen is None:
            for v in voices:
                if v["id"] not in used_ids and v.get("gender") == gender:
                    chosen = v
                    break
        if chosen is None:
            for v in voices:
                if v["id"] not in used_ids:
                    chosen = v
                    break
        if chosen is None and voices:
            chosen = voices[0]

        if chosen:
            used_ids.add(chosen["id"])
            cast[name] = {
                "voice_id": chosen["id"],
                "voice_name": chosen["name"],
                "provider": "doubao",
            }
    return cast


def compile_chapter_to_audiobook_script(
    proj_dir: Path,
    chapter_num: int,
    llm: LLMClient | None = None,
    target_duration_sec: int = 55,
    workspace_root: Path | None = None,
    mode: str = "full",
) -> dict[str, Any]:
    """读取章节正文：默认 `mode="full"` 100% 保留原文一字不删；`mode="teaser"` 生成精编切片。"""
    ch_path = proj_dir / "chapters" / f"ch_{chapter_num:03d}.md"
    if not ch_path.is_file():
        raise FileNotFoundError(f"找不到章节文件：{ch_path}")
    chapter_text = ch_path.read_text(encoding="utf-8").strip()

    bible_summary = ""
    bible_path = proj_dir / "story_bible.json"
    series_title = proj_dir.name
    if bible_path.is_file():
        bible = read_json(bible_path)
        if isinstance(bible, dict):
            series_title = str(bible.get("series_title") or series_title)
            chars = bible.get("characters") or []
            if chars:
                bible_summary = "角色设定参考：" + json.dumps(chars[:10], ensure_ascii=False)

    client = llm or LLMClient(log_dir=proj_dir / "logs")
    if mode.strip().lower() == "teaser":
        est_lines = max(8, min(28, round(target_duration_sec / 4.0)))
        user_prompt = (
            f"作品名：《{series_title}》第 {chapter_num} 章\n"
            f"目标音频时长：约 {target_duration_sec} 秒（建议总行数 {est_lines} 行左右）\n"
            f"{bible_summary}\n\n"
            f"【小说原文】\n{chapter_text[:6000]}"
        )
        raw = client.chat_json(
            slot="fast",
            step=f"audiobook_compile_ch_{chapter_num:03d}",
            system_prompt=SYSTEM_PROMPT,
            user_prompt=user_prompt,
            temperature=0.35,
        )
        raw["mode"] = "teaser"
    else:
        segments = parse_chapter_verbatim(chapter_text)
        user_prompt = (
            f"作品名：《{series_title}》第 {chapter_num} 章（完整原文一字不删，共 {len(segments)} 段）\n"
            f"{bible_summary}\n\n"
            f"【已编号原文列表】\n{json.dumps(segments, ensure_ascii=False)}"
        )
        tagged = client.chat_json(
            slot="fast",
            step=f"audiobook_verbatim_tag_ch_{chapter_num:03d}",
            system_prompt=VERBATIM_TAGGER_PROMPT,
            user_prompt=user_prompt,
            temperature=0.2,
        )
        # 兼容测试用例里 FakeLLM 直接返回 lines 的场景
        if isinstance(tagged, dict) and tagged.get("lines") and not tagged.get("dialogue_cast"):
            raw = dict(tagged)
        else:
            d_cast = tagged.get("dialogue_cast") if isinstance(tagged.get("dialogue_cast"), dict) else {}
            sfx_map = tagged.get("sfx_cues") if isinstance(tagged.get("sfx_cues"), dict) else {}
            built_lines: list[dict[str, Any]] = []
            for seg in segments:
                sid = str(seg["id"])
                if seg["is_dialogue"]:
                    info = d_cast.get(sid) if isinstance(d_cast.get(sid), dict) else {}
                    sp = str(info.get("speaker") or "旁白").strip() or "旁白"
                    tgs = info.get("tags") if isinstance(info.get("tags"), list) else []
                else:
                    sp, tgs = "旁白", []
                built_lines.append(
                    {
                        "scene": seg["scene"],
                        "speaker": sp,
                        "text": seg["text"],
                        "tags": tgs,
                        "bgm_cue": "normal",
                        "sfx_cue": str(sfx_map.get(sid) or "").strip(),
                        "gap_after_ms": 340 if seg["paragraph_end"] else 200,
                    }
                )
            raw = {
                "title": tagged.get("title") or f"《{series_title}》第{chapter_num}章",
                "mood": tagged.get("mood") or "urban_light",
                "characters": tagged.get("characters") or [],
                "lines": built_lines,
                "mode": "full",
            }

    raw["project_slug"] = proj_dir.name
    raw["chapter_num"] = chapter_num
    raw["series_title"] = series_title
    raw["target_duration_sec"] = target_duration_sec
    if not raw.get("title"):
        raw["title"] = f"《{series_title}》第{chapter_num}章"

    return enforce_anti_breath_rules(raw, workspace_root=workspace_root)
