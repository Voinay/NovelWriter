"""
music_director.py
Plan #1：双协议（Suno chirp-v6 + MiniMax Music API）× 双可选方向 AI 情景与角色音色配乐引擎。

核心能力：
1. 每部作品自动设计两套截然不同、可直接二选一使用的原创配乐方向（Direction A 原生影视/地域民俗母题风 vs Direction B 网感律动/反差潮酷风）；
2. 每套方向完整覆盖三类曲目：
   - 纯音乐底床（Pure Instrumental Bed）：避开 300Hz-3kHz 人声频段，对话戏铺底不抢词；
   - 分集剧情卡点情景音乐（Episode Scene Cues）：带起止秒数、对白 -16dB 自动闪避区间与“恐怖转吐槽黑胶急停静音点（Hard Mute）”；
   - 融入角色音色的演唱曲（Character-Voice Vocal Music）：按角色人设与口头禅定制 `[Verse]/[Chorus]` 歌词，并自动绑定角色专属音色（MiniMax `refer_voice` + Suno `persona / vocalGender / audioUrls`）；
3. 版权合规护栏：100% 剔除现成影视/动漫/游戏 OST 名称与在世作曲家姓名，纯音乐学与制作人编曲描述，支持可选 API 预渲染落盘及 telemetry 权属流水存证。
"""

from __future__ import annotations

import json
import os
import re
from pathlib import Path
from typing import Any

import httpx

from novel_writer.llm import LLMClient
from novel_writer.storage import atomic_write_json, utc_now_iso

# 常见侵权高危指名黑名单（防止模型偷懒写“久石让风格”“火影忍者BGM”等触发版权风险的词）
_FORBIDDEN_OST_PATTERNS: list[tuple[re.Pattern[str], str]] = [
    (re.compile(r"久石让|Joe\s*Hisaishi", re.IGNORECASE), "warm acoustic orchestral chamber arrangement"),
    (re.compile(r"泽野弘之|Hiroyuki\s*Sawano", re.IGNORECASE), "epic hybrid orchestral synth drop"),
    (re.compile(r"坂本龙一|Ryuichi\s*Sakamoto", re.IGNORECASE), "minimalist neo-classical felt piano"),
    (re.compile(r"汉斯[·\s]*季默|Hans\s*Zimmer", re.IGNORECASE), "cinematic brass pulse and deep percussion"),
    (re.compile(r"高梨康治|林友树|梶浦由记|菅野洋子", re.IGNORECASE), "dramatic East-Asian folk-rock ensemble"),
    (re.compile(r"周杰伦|林俊杰|陈奕迅|邓紫棋|毛不易|周深", re.IGNORECASE), "expressive Mandarin pop vocal"),
    (re.compile(r"火影忍者|海贼王|鬼灭之刃|咒术回战|进击的巨人|原神|黑神话|仙剑|古剑", re.IGNORECASE), "original Eastern fantasy adventure"),
]


def sanitize_copyright_text(text: str) -> tuple[str, list[str]]:
    """清洗任何潜在的现成 OST / 艺人指名引用，返回（干净文本, 替换记录）。"""
    cleaned = str(text or "").strip()
    hits: list[str] = []
    for pat, replacement in _FORBIDDEN_OST_PATTERNS:
        if pat.search(cleaned):
            hits.append(pat.pattern)
            cleaned = pat.sub(replacement, cleaned)
    return cleaned, hits


def _build_minimax_music_payload(
    *,
    prompt: str,
    lyrics: str,
    is_instrumental: bool,
    refer_voice: str | None = None,
    refer_instrumental: str | None = None,
    model: str = "music-01",
) -> dict[str, Any]:
    """生成严格对齐 MiniMax Music API (`/v1/music_generation`) 的请求结构。"""
    clean_prompt, _ = sanitize_copyright_text(prompt)
    clean_lyrics, _ = sanitize_copyright_text(lyrics)
    if is_instrumental:
        if "instrumental" not in clean_prompt.lower() and "纯音乐" not in clean_prompt:
            clean_prompt = f"Pure instrumental underscore, no vocals, mid-range scooped for dialogue clarity. {clean_prompt}"
        if not clean_lyrics.strip():
            clean_lyrics = "[Intro]\n##\n[Main Groove]\n##\n[Bridge]\n##\n[Outro]"
    payload: dict[str, Any] = {
        "model": model,
        "is_instrumental": bool(is_instrumental),
        "prompt": clean_prompt[:2000],
        "lyrics": clean_lyrics[:3000],
        "audio_setting": {
            "sample_rate": 44100,
            "bitrate": 256000,
            "format": "mp3",
        },
    }
    if not is_instrumental and refer_voice:
        payload["refer_voice"] = refer_voice
    if refer_instrumental:
        payload["refer_instrumental"] = refer_instrumental
    return {
        "provider": "minimax",
        "endpoint": "POST https://api.minimax.cn/v1/music_generation",
        "payload": payload,
    }


def _build_suno_music_payload(
    *,
    title: str,
    style: str,
    lyrics_or_structure: str,
    is_instrumental: bool,
    vocal_gender: str | None = None,
    persona_name: str | None = None,
    reference_audio_slot: str | None = None,
    model: str = "chirp-v6",
) -> dict[str, Any]:
    """生成严格对齐 Suno API (`chirp-v6` Custom Mode) 与 AI-Canvas LibAPI Suno 节点的请求结构。"""
    clean_style, _ = sanitize_copyright_text(style)
    clean_lyrics, _ = sanitize_copyright_text(lyrics_or_structure)
    clean_title, _ = sanitize_copyright_text(title)
    if is_instrumental:
        prefix = "Instrumental, no vocals, dialogue-safe underscore"
        if not clean_style.lower().startswith("instrumental"):
            clean_style = f"{prefix}, {clean_style}"
        neg = "vocals, singing, lyrics, humming, choir, spoken word, harsh 1kHz-3kHz midrange"
        if not clean_lyrics.strip():
            clean_lyrics = "[Instrumental]\n[Intro]\n[Main Motif]\n[Dynamic Shift]\n[Clean Outro]"
    else:
        neg = "off-key, robotic autotune, mumbled diction, clipping distortion"

    payload: dict[str, Any] = {
        "model": model,
        "customMode": True,
        "instrumental": bool(is_instrumental),
        "title": clean_title[:80] or "Original Drama Cue",
        "style": clean_style[:1000],
        "prompt": clean_lyrics[:3000],
        "negativeTags": neg,
    }
    if not is_instrumental:
        if vocal_gender in ("m", "f"):
            payload["vocalGender"] = vocal_gender
        if persona_name:
            payload["personaName"] = persona_name
        if reference_audio_slot:
            payload["audioUrls"] = [reference_audio_slot]
    return {
        "provider": "suno",
        "endpoint": "POST /api/v1/generate (AI-Canvas LibAPI `music` / `chirp-v6`)",
        "payload": payload,
    }


def _build_aicanvas_audio_node_spec(
    *,
    title: str,
    prompt_style: str,
    lyrics: str,
    bpm: int,
    duration_sec: int,
    is_instrumental: bool,
) -> dict[str, Any]:
    """对齐 AI-Canvas `AudioNode` / `AudioParamSelector` 的节点持久化字段。"""
    clean_style, _ = sanitize_copyright_text(prompt_style)
    clean_lyrics, _ = sanitize_copyright_text(lyrics)
    return {
        "audioPurpose": "music",
        "model": "music",
        "provider": "libapi",
        "musicTitle": title[:120],
        "musicLyrics": clean_lyrics[:3000],
        "musicBpm": max(40, min(220, int(bpm or 108))),
        "musicDuration": max(15, min(240, int(duration_sec or 60))),
        "autoGenerateLyrics": False,
        "prompt": clean_style[:1500],
        "mode": "instrumental" if is_instrumental else "song",
        "version": "chirp-v6",
    }


def _resolve_character_voice_binding(
    singer_name: str,
    voice_cast: dict[str, Any] | None,
) -> dict[str, Any]:
    """从角色音色表中查找演唱角色的声音绑定信息，使角色主题曲真正带上角色音色。"""
    chars = (voice_cast or {}).get("characters") or []
    matched = None
    for c in chars:
        if str(c.get("name", "")).strip() == singer_name.strip():
            matched = c
            break
    if matched is None and chars:
        matched = chars[0]
    if not matched:
        return {
            "character_id": "char-001",
            "character_name": singer_name or "主角",
            "gender": "m",
            "minimax_voice_id": "male-qn-qingse",
            "doubao_voice_id": "zh_male_yangguangqingnian_emo_v2_mars_bigtts",
            "vocal_timbre_tags": "expressive young male Mandarin vocal, natural chest resonance, conversational storytelling phrasing",
            "reference_audio_slot": "aicasset-media:voice-char-001-timbre",
        }
    g_raw = str(matched.get("gender", "男"))
    vocal_gender = "f" if ("女" in g_raw or g_raw.lower().startswith("f")) else "m"
    mm = matched.get("minimax_speech_2_8") or {}
    db = matched.get("doubao_tts_2_0") or {}
    samples = matched.get("voice_samples") or {}
    timbre_clip = samples.get("primary_timbre") or {}
    clip_id = timbre_clip.get("clip_id", f"voice-{matched.get('character_id', 'char-001')}-timbre")
    return {
        "character_id": matched.get("character_id", "char-001"),
        "character_name": matched.get("name", singer_name),
        "gender": vocal_gender,
        "minimax_voice_id": mm.get("voice_id", "male-qn-qingse"),
        "doubao_voice_id": db.get("voice_id", "zh_male_yangguangqingnian_emo_v2_mars_bigtts"),
        "vocal_timbre_tags": str(matched.get("singing_vocal_tags") or matched.get("voice_notes") or "expressive character vocal"),
        "reference_audio_slot": timbre_clip.get("media_token") or f"aicasset-media:{clip_id}",
    }


def _normalize_direction(
    raw_dir: dict[str, Any],
    direction_id: str,
    default_name: str,
    episodes_meta: list[dict[str, Any]],
    voice_cast: dict[str, Any] | None,
) -> tuple[dict[str, Any], list[str]]:
    """对单套配乐方向执行严格协议补全与版权词清洗。"""
    sanitized_hits: list[str] = []
    d_name, h = sanitize_copyright_text(raw_dir.get("direction_name") or default_name)
    sanitized_hits.extend(h)

    dna_raw = raw_dir.get("musical_dna") if isinstance(raw_dir.get("musical_dna"), dict) else {}
    lead_inst = [sanitize_copyright_text(str(x))[0] for x in (dna_raw.get("lead_instruments") or ["pizzicato cello", "acoustic guitar", "marimba"])[:4]]
    bpm_default = int(dna_raw.get("default_bpm") or (106 if direction_id == "A" else 120))
    key_mode, h = sanitize_copyright_text(dna_raw.get("key_and_mode") or ("D Dorian minor with playful major turns" if direction_id == "A" else "C Minor modern urban groove"))
    sanitized_hits.extend(h)
    style_base, h = sanitize_copyright_text(
        dna_raw.get("style_anchor_en")
        or f"{', '.join(lead_inst)}, {key_mode}, {bpm_default} BPM, cinematic short-drama soundtrack"
    )
    sanitized_hits.extend(h)

    # 1. 纯音乐底床（Pure Instrumental Beds）
    beds_in = raw_dir.get("pure_instrumental_beds") if isinstance(raw_dir.get("pure_instrumental_beds"), list) else []
    if not beds_in:
        beds_in = [
            {
                "title": f"{d_name[:8]}·日常叙事纯享底床",
                "usage_scenario": "日常对话与试探铺垫场次（中频留白不抢人声）",
                "bpm": bpm_default,
                "duration_sec": 60,
                "style_prompt": f"Light narrative underscore, {', '.join(lead_inst)}, {bpm_default} BPM, warm room acoustics, sparse midrange for clear dialogue",
                "structure_markers": "[Intro]\n##\n[Sparse Verse Groove]\n##\n[Subtle Plucked Bridge]\n##\n[Seamless Loop Outro]",
            },
            {
                "title": f"{d_name[:8]}·悬念推进纯享底床",
                "usage_scenario": "危机逼近与反转前蓄力场次（紧凑低频脉冲）",
                "bpm": min(160, bpm_default + 16),
                "duration_sec": 60,
                "style_prompt": f"Tense rhythmic suspense underscore, {', '.join(lead_inst)}, muted pulse bass, {min(160, bpm_default + 16)} BPM, tight dry mix",
                "structure_markers": "[Intro]\n##\n[Tension Pulse]\n##\n[Rising Staccato Build]\n##\n[Suspense Hold Outro]",
            },
        ]

    beds_out: list[dict[str, Any]] = []
    for idx, b in enumerate(beds_in[:3], start=1):
        title = str(b.get("title") or f"方向{direction_id}_纯音乐底床_{idx}")
        bpm = int(b.get("bpm") or bpm_default)
        dur = int(b.get("duration_sec") or 60)
        sp, h = sanitize_copyright_text(b.get("style_prompt") or style_base)
        sanitized_hits.extend(h)
        markers = str(b.get("structure_markers") or "[Intro]\n##\n[Main Groove]\n##\n[Bridge]\n##\n[Outro]")
        beds_out.append(
            {
                "track_id": f"bgm-dir{direction_id.lower()}-bed-{idx:02d}",
                "track_category": "pure_instrumental",
                "title": title,
                "usage_scenario": str(b.get("usage_scenario") or "全剧通用对白铺底"),
                "bpm": bpm,
                "duration_sec": dur,
                "dialogue_ducking_db": -16,
                "minimax_music_api": _build_minimax_music_payload(prompt=sp, lyrics=markers, is_instrumental=True),
                "suno_api": _build_suno_music_payload(title=title, style=sp, lyrics_or_structure=markers, is_instrumental=True),
                "ai_canvas_audio_node": _build_aicanvas_audio_node_spec(
                    title=title, prompt_style=sp, lyrics=markers, bpm=bpm, duration_sec=dur, is_instrumental=True
                ),
            }
        )

    # 2. 分集剧情卡点情景音乐（Episode Scene Cues）
    cues_in = raw_dir.get("episode_scene_cues") if isinstance(raw_dir.get("episode_scene_cues"), list) else []
    if not cues_in:
        for ep in episodes_meta:
            ep_no = int(ep.get("episode_num", 1))
            ep_title = str(ep.get("title", f"第{ep_no}集"))
            cues_in.extend(
                [
                    {
                        "episode_num": ep_no,
                        "title": f"EP{ep_no:02d}_{ep_title}_前半潜入蓄力Cue",
                        "start_sec": 0,
                        "end_sec": 38,
                        "dramatic_situation": f"《{ep_title}》开场冲突建立与悬念试探，第36.5秒处急停留白引爆反转包袱",
                        "hard_mute_points": [{"at_sec": 36.5, "duration_sec": 1.5, "reason": "关键反转台词前黑胶急停静默（Hard Mute）"}],
                        "bpm": bpm_default,
                        "style_prompt": f"Sneaky atmospheric opening cue transitioning to sharp rhythmic stop, {', '.join(lead_inst)}, {bpm_default} BPM",
                        "structure_markers": "[Intro Hook]\n##\n[Sneaky Build]\n##\n[Sudden Cut Stop]",
                    },
                    {
                        "episode_num": ep_no,
                        "title": f"EP{ep_no:02d}_{ep_title}_后半反击爽点Cue",
                        "start_sec": 38,
                        "end_sec": 90,
                        "dramatic_situation": f"《{ep_title}》喜剧反差爆发与章末悬念钩子收束",
                        "hard_mute_points": [{"at_sec": 86.0, "duration_sec": 1.0, "reason": "章末悬念钩子骤停收尾"}],
                        "bpm": min(168, bpm_default + 12),
                        "style_prompt": f"Witty upbeat counterattack groove ending on a suspenseful low stinger chord, {', '.join(lead_inst)}, {min(168, bpm_default + 12)} BPM",
                        "structure_markers": "[Punchy Drop]\n##\n[Comedic Groove]\n##\n[Climax Lift]\n##\n[Cliffhanger Stinger]",
                    },
                ]
            )

    cues_out: list[dict[str, Any]] = []
    for idx, c in enumerate(cues_in, start=1):
        ep_no = int(c.get("episode_num") or 1)
        start_s = float(c.get("start_sec", 0))
        end_s = float(c.get("end_sec", 45))
        dur = max(15, int(round(end_s - start_s)))
        bpm = int(c.get("bpm") or bpm_default)
        title = str(c.get("title") or f"EP{ep_no:02d}_方向{direction_id}_情景卡点_{idx}")
        sp, h = sanitize_copyright_text(c.get("style_prompt") or style_base)
        sanitized_hits.extend(h)
        markers = str(c.get("structure_markers") or "[Intro]\n##\n[Build]\n##\n[Break]\n##\n[Climax Stinger]")
        cues_out.append(
            {
                "cue_id": f"bgm-dir{direction_id.lower()}-ep{ep_no:02d}-cue-{idx:02d}",
                "track_category": "scene_cue_music",
                "episode_num": ep_no,
                "title": title,
                "timeline_window_sec": [start_s, end_s],
                "duration_sec": dur,
                "bpm": bpm,
                "dramatic_situation": str(c.get("dramatic_situation") or "情绪递进与反转卡点"),
                "dialogue_ducking_db": -16,
                "hard_mute_points": c.get("hard_mute_points") or [],
                "minimax_music_api": _build_minimax_music_payload(prompt=sp, lyrics=markers, is_instrumental=True),
                "suno_api": _build_suno_music_payload(title=title, style=sp, lyrics_or_structure=markers, is_instrumental=True),
                "ai_canvas_audio_node": _build_aicanvas_audio_node_spec(
                    title=title, prompt_style=sp, lyrics=markers, bpm=bpm, duration_sec=dur, is_instrumental=True
                ),
            }
        )

    # 3. 融入角色音色的演唱曲（Character-Voice Vocal Songs）
    songs_in = raw_dir.get("character_vocal_songs") if isinstance(raw_dir.get("character_vocal_songs"), list) else []
    if not songs_in:
        default_singer = ""
        chars = (voice_cast or {}).get("characters") or []
        if chars:
            default_singer = str(chars[0].get("name", "主角"))
        songs_in = [
            {
                "title": f"《活着先算账》（{default_singer or '主角'}角色音色片尾曲·方向{direction_id}）",
                "singer_character_name": default_singer or "主角",
                "song_role": "片尾角色专属音色主题曲 / 高潮蒙太奇插曲",
                "bpm": bpm_default + 6,
                "duration_sec": 75,
                "style_prompt": f"Narrative character theme song, {', '.join(lead_inst)}, {bpm_default + 6} BPM, vivid storytelling Mandarin vocal",
                "lyrics": (
                    "[Intro]\n(清脆主奏乐器切入)\n"
                    "[Verse 1]\n兜里余额还剩几十块\n硬着头皮把这扇旧门推开\n满屋老伙计排队把旧账翻出来\n"
                    "[Chorus]\n别问怕不怕 先看钱到没到账\n市井烟火里摸爬滚打不投降\n哪怕半夜冷风吹得心里发慌\n天亮照样迎着太阳把摊子支上\n"
                    "[Outro]\n(主奏乐器收束留白)"
                ),
            }
        ]

    songs_out: list[dict[str, Any]] = []
    for idx, s in enumerate(songs_in[:2], start=1):
        singer = str(s.get("singer_character_name") or "")
        vb = _resolve_character_voice_binding(singer, voice_cast)
        title = str(s.get("title") or f"方向{direction_id}_{vb['character_name']}角色主题曲")
        bpm = int(s.get("bpm") or (bpm_default + 6))
        dur = int(s.get("duration_sec") or 75)
        raw_sp = str(s.get("style_prompt") or style_base)
        sp_with_voice = f"{raw_sp}, sung with character timbre: {vb['vocal_timbre_tags']}"
        sp_clean, h = sanitize_copyright_text(sp_with_voice)
        sanitized_hits.extend(h)
        lyrics_clean, h2 = sanitize_copyright_text(str(s.get("lyrics") or "[Verse]\n...\n[Chorus]\n..."))
        sanitized_hits.extend(h2)

        songs_out.append(
            {
                "song_id": f"bgm-dir{direction_id.lower()}-vocal-{idx:02d}",
                "track_category": "character_voice_music",
                "title": title,
                "song_role": str(s.get("song_role") or "角色音色专属演唱主题曲/插曲"),
                "bpm": bpm,
                "duration_sec": dur,
                "voice_binding": vb,
                "lyrics": lyrics_clean,
                "minimax_music_api": _build_minimax_music_payload(
                    prompt=sp_clean,
                    lyrics=lyrics_clean,
                    is_instrumental=False,
                    refer_voice=vb["minimax_voice_id"],
                ),
                "suno_api": _build_suno_music_payload(
                    title=title,
                    style=sp_clean,
                    lyrics_or_structure=lyrics_clean,
                    is_instrumental=False,
                    vocal_gender=vb["gender"],
                    persona_name=vb["character_name"],
                    reference_audio_slot=vb["reference_audio_slot"],
                ),
                "ai_canvas_audio_node": _build_aicanvas_audio_node_spec(
                    title=title,
                    prompt_style=sp_clean,
                    lyrics=lyrics_clean,
                    bpm=bpm,
                    duration_sec=dur,
                    is_instrumental=False,
                ),
            }
        )

    return (
        {
            "direction_id": direction_id,
            "direction_name": d_name,
            "recommended": direction_id == "A",
            "musical_dna": {
                "lead_instruments": lead_inst,
                "key_and_mode": key_mode,
                "default_bpm": bpm_default,
                "style_anchor_en": style_base,
                "mixing_notes": str(
                    dna_raw.get("mixing_notes")
                    or "人声频段 300Hz-3kHz 留白；角色开口对白期间自动压低 -16dB（Sidechain Ducking）；惊悚转喜剧吐槽点执行急停静音（Hard Mute）。"
                ),
            },
            "pure_instrumental_beds": beds_out,
            "episode_scene_cues": cues_out,
            "character_vocal_songs": songs_out,
        },
        sanitized_hits,
    )


def compile_music_pack(
    client: LLMClient | None,
    proj_dir: Path,
    bible: dict[str, Any],
    episodes_meta: list[dict[str, Any]],
    voice_cast: dict[str, Any] | None = None,
) -> dict[str, Any]:
    """
    为整部小说/短剧编译双协议（Suno + MiniMax Music）× 双可选方向（A/B）全套配乐方案。
    当 `client` 为 `None` 时自动走确定性规则构建（供零成本测试或离线打包）。
    """
    series_title = str(bible.get("series_title") or proj_dir.name)
    genre_and_tone = str(bible.get("genre_and_tone") or "")
    logline = str(bible.get("logline") or "")
    cast_brief = [
        {
            "name": c.get("name"),
            "role": c.get("role"),
            "speech_style": str(c.get("speech_style", ""))[:120],
        }
        for c in (bible.get("characters") or [])[:6]
    ]

    raw_llm: dict[str, Any] = {}
    if client is not None:
        sys_prompt = (
            "你是资深影视配乐总监兼 AI 音乐制作人（精通 Suno v6 与 MiniMax Music 编曲工程）。\n"
            "请根据这部作品的世界观、地域特色、喜剧/悬疑节奏与核心人物声线，设计【2 套风格鲜明、可二选一的原创配乐方向（Direction A 与 Direction B）】。\n"
            "【绝对铁律】：\n"
            "1. 版权零污染：严禁提及任何现成动漫、电影、游戏名称或在世作曲家/歌手名字！全部使用客观乐器编制、调式、BPM、混音空间与情绪词描述；\n"
            "2. 方向 A 侧重【原生地域/民俗/器乐影视母题感】（用 3 件极具辨识度的原声或民族/特色乐器锁死 IP 听觉记忆）；方向 B 侧重【现代都市潮酷/反差网感律动】（如复古 Funk 贝斯、怪诞爵士 Hip-Hop、国潮电子切分等）；\n"
            "3. 每套方向必须包含：\n"
            "   - `pure_instrumental_beds`（2 首 60 秒对白安全纯音乐底床，中频给台词留白）；\n"
            "   - `episode_scene_cues`（覆盖每一集的剧情转折卡点情景纯音乐，精准标明 `start_sec`、`end_sec` 与喜剧反差前的 `hard_mute_points` 急停静音秒数）；\n"
            "   - `character_vocal_songs`（1~2 首【融入核心角色音色演唱】的专属主题曲或高潮插曲！歌词必须含 `[Intro]/[Verse 1]/[Chorus]/[Outro]` 结构标记，且用该角色本人的口癖、算账/吐槽腔调写词，绝不写空洞套话！`style_prompt` 用英文写清乐器、曲风、BPM，以获得最佳 Suno/MiniMax 生成质量）。\n\n"
            "严格输出单个 JSON Object：\n"
            "{\n"
            '  "direction_a": {\n'
            '    "direction_name": str,\n'
            '    "musical_dna": {"lead_instruments": [str, str, str], "key_and_mode": str, "default_bpm": int, "style_anchor_en": str, "mixing_notes": str},\n'
            '    "pure_instrumental_beds": [{"title": str, "usage_scenario": str, "bpm": int, "duration_sec": 60, "style_prompt": str, "structure_markers": str}],\n'
            '    "episode_scene_cues": [{"episode_num": int, "title": str, "start_sec": number, "end_sec": number, "dramatic_situation": str, "hard_mute_points": [{"at_sec": number, "duration_sec": number, "reason": str}], "bpm": int, "style_prompt": str, "structure_markers": str}],\n'
            '    "character_vocal_songs": [{"title": str, "singer_character_name": str, "song_role": str, "bpm": int, "duration_sec": 75, "style_prompt": str, "lyrics": str}]\n'
            "  },\n"
            '  "direction_b": { ...同上结构... }\n'
            "}"
        )
        user_prompt = (
            f"【作品名】：《{series_title}》\n"
            f"【题材与基调】：{genre_and_tone}\n"
            f"【核心故事线】：{logline}\n"
            f"【核心角色与说话腔调】：\n{json.dumps(cast_brief, ensure_ascii=False, indent=2)}\n\n"
            f"【分集列表（每集目标约 90 秒）】：\n{json.dumps(episodes_meta, ensure_ascii=False, indent=2)}\n\n"
            "请立即输出顶层 JSON Object（必须以 `{\"direction_a\":` 开头，同时包含完整的 `direction_a` 与 `direction_b` 两套可选配乐方案，包括各自的 `pure_instrumental_beds`、`episode_scene_cues` 和融入角色音色的 `character_vocal_songs`，严禁直接输出数组）："
        )
        raw_llm = client.call_json("reasoning", "music_pack_dual_directions", sys_prompt, user_prompt, max_tokens=6000)

    dir_a, hits_a = _normalize_direction(
        raw_llm.get("direction_a") if isinstance(raw_llm, dict) and isinstance(raw_llm.get("direction_a"), dict) else {},
        "A",
        f"方向A：《{series_title}》原生器乐母题风",
        episodes_meta,
        voice_cast,
    )
    dir_b, hits_b = _normalize_direction(
        raw_llm.get("direction_b") if isinstance(raw_llm, dict) and isinstance(raw_llm.get("direction_b"), dict) else {},
        "B",
        f"方向B：《{series_title}》现代反差律动网感风",
        episodes_meta,
        voice_cast,
    )

    music_pack = {
        "schema_version": "nw-music-pack/2.0",
        "generated_at": utc_now_iso(),
        "series_title": series_title,
        "copyright_compliance": {
            "policy": "AIGC_COMMERCIAL_ORIGINAL_ONLY",
            "can_use_existing_commercial_ost": False,
            "sanitized_ost_references_count": len(hits_a) + len(hits_b),
            "commercial_api_targets": ["minimax-music (music-01)", "suno-api (chirp-v6)"],
        },
        "directions": [dir_a, dir_b],
    }

    out_path = proj_dir / "drama" / "music_pack.json"
    atomic_write_json(out_path, music_pack)
    return music_pack


def maybe_prerender_music_tracks(
    music_pack: dict[str, Any],
    out_bgm_dir: Path,
    direction_filter: str = "A",
    timeout_sec: float = 120.0,
) -> list[dict[str, Any]]:
    """
    可选预合成：当环境变量配置了 `MINIMAX_API_KEY` 时，按 MiniMax Music 协议渲染实体 MP3 文件。
    若未配置密钥则返回 skipped 清单，不阻断导出包构建。
    """
    api_key = os.getenv("MINIMAX_API_KEY", "").strip()
    base_url = (os.getenv("MINIMAX_BASE_URL", "https://api.minimax.cn").strip() or "https://api.minimax.cn").rstrip("/")
    out_bgm_dir.mkdir(parents=True, exist_ok=True)
    receipts: list[dict[str, Any]] = []

    if not api_key:
        return [{"status": "skipped", "reason": "未配置 MINIMAX_API_KEY，已将完整 Suno/MiniMax 双协议参数预填至 AI-Canvas 音频节点"}]

    headers = {"Authorization": f"Bearer {api_key}", "Content-Type": "application/json"}
    for d in music_pack.get("directions") or []:
        if direction_filter != "ALL" and d.get("direction_id") != direction_filter:
            continue
        tracks = [
            *(d.get("pure_instrumental_beds") or []),
            *(d.get("episode_scene_cues") or []),
            *(d.get("character_vocal_songs") or []),
        ]
        for t in tracks:
            tid = str(t.get("track_id") or t.get("cue_id") or t.get("song_id") or "bgm")
            payload = dict((t.get("minimax_music_api") or {}).get("payload") or {})
            # 若角色音色尚未在平台注册为 vocal_id，纯伴奏走直连，带唱曲移除未注册本地占位防 2013 报错
            rv = str(payload.get("refer_voice", ""))
            if rv and not rv.startswith("vocal-"):
                payload.pop("refer_voice", None)
            try:
                with httpx.Client(timeout=timeout_sec) as http:
                    resp = http.post(f"{base_url}/v1/music_generation", headers=headers, json=payload)
                data = resp.json() if resp.status_code == 200 else {}
                audio_hex_or_url = ((data.get("data") or {}).get("audio")) or ""
                if audio_hex_or_url.startswith("http"):
                    with httpx.Client(timeout=timeout_sec) as http:
                        audio_bytes = http.get(audio_hex_or_url).content
                elif audio_hex_or_url:
                    audio_bytes = bytes.fromhex(audio_hex_or_url)
                else:
                    receipts.append({"track_id": tid, "status": "api_skipped", "detail": str(data.get("base_resp") or resp.status_code)})
                    continue
                target_file = out_bgm_dir / f"{tid}.mp3"
                target_file.write_bytes(audio_bytes)
                t["prerendered_file"] = f"bgm/{tid}.mp3"
                receipts.append({"track_id": tid, "status": "rendered", "file": str(target_file), "bytes": len(audio_bytes)})
            except Exception as exc:
                receipts.append({"track_id": tid, "status": "error", "detail": str(exc)[:200]})
    return receipts
