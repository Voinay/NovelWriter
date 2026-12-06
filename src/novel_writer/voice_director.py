"""
voice_director.py
Plan #2：字节火山引擎 Doubao TTS 2.0 + MiniMax Speech 2.8 智能音色选角与逐句情绪表演导演模块。

核心解决痛点：
- `AI-Canvas` 的音频节点在 MiniMax Speech 2.8 与 Doubao TTS 2.0 下仅提供裸 `"填写平台提供的音色 ID"` 输入框，无选角目录；
- 本模块内置经核实的双平台官方音色注册表，根据角色年龄、性别、性格底色与地域口音（东北话、川渝话、市井阿姨、沧桑老者、清冷仙道、毒舌御姐、穷鬼青年等）自动匹配精确 `voice_id`；
- 自动为每位角色产出 `1 条主音色基准干声（timbre）+ 3 条核心情绪样本（emotion）` 台词脚本与 `voiceNotes`；
- 提供分镜级物理发声情绪括号格式化器与无台词防胡言乱语静音锁。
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

# 字节火山引擎 Doubao TTS 2.0 (`doubao-tts-2.0` / `bigtts`) 精选角色音色目录
DOUBAO_TTS_2_CATALOG: list[dict[str, Any]] = [
    {
        "voice_id": "zh_male_beijingxiaoye_emo_v2_mars_bigtts",
        "label": "多情感京味市井贫嘴青年男声",
        "gender": "m",
        "archetypes": ["穷鬼男主", "外卖骑手", "打杂青年", "贫嘴吐槽", "试睡员"],
        "dialect": "普通话偏北方市井松弛口语",
    },
    {
        "voice_id": "zh_male_yangguangqingnian_emo_v2_mars_bigtts",
        "label": "多情感清爽青年男声",
        "gender": "m",
        "archetypes": ["渔具店青年", "温和男主", "大学生", "普通青年"],
        "dialect": "标准自然普通话",
    },
    {
        "voice_id": "zh_male_lengkugege_emo_v2_mars_bigtts",
        "label": "多情感清冷克制低沉男声",
        "gender": "m",
        "archetypes": ["木灵", "白龙", "掌眼先生", "冷面高人", "道士"],
        "dialect": "清冷克制标准普通话",
    },
    {
        "voice_id": "zh_male_dongbeilaotie_mars_bigtts",
        "label": "地道东北老铁大碴子男声",
        "gender": "m",
        "archetypes": ["东北吹手", "唢呐匠", "东北马桶圈", "澡堂大哥", "豪爽汉子"],
        "dialect": "东北话（大碴子味）",
    },
    {
        "voice_id": "zh_male_yuanboxiaoshu_moon_bigtts",
        "label": "沧桑沙哑老叔/老者男声",
        "gender": "m",
        "archetypes": ["老座钟", "老掌柜", "风水老先生", "烟嗓老头", "旧家具老辈"],
        "dialect": "低沉沙哑老派口音",
    },
    {
        "voice_id": "zh_male_aojiaobazong_moon_bigtts",
        "label": "油滑傲慢/色厉内荏成年男声",
        "gender": "m",
        "archetypes": ["啃老族反派", "豪门二世祖", "黑心中介", "嚣张主家"],
        "dialect": "都市世故腔",
    },
    {
        "voice_id": "zh_female_shuangkuaisisi_emo_v2_mars_bigtts",
        "label": "多情感爽利毒舌青年女声",
        "gender": "f",
        "archetypes": ["二手家具贩子", "毒舌女主", "精明老板娘", "飒爽打工人"],
        "dialect": "利落干脆普通话",
    },
    {
        "voice_id": "zh_female_popo_mars_bigtts",
        "label": "市井碎嘴阿姨/大妈女声",
        "gender": "f",
        "archetypes": ["晾衣架阿姨", "包租婆", "居委会大妈", "豪门大太太"],
        "dialect": "市井热心碎嘴阿姨腔",
    },
    {
        "voice_id": "zh_female_wanwanxiaohe_moon_bigtts",
        "label": "温婉灵动少女/青年女声",
        "gender": "f",
        "archetypes": ["邻家女孩", "温柔护工", "小师妹", "灵宠少女"],
        "dialect": "柔和自然普通话",
    },
    {
        "voice_id": "zh_female_chuanmeizi_mars_bigtts",
        "label": "麻辣川渝口音女声",
        "gender": "f",
        "archetypes": ["四川话沙发", "川渝泼辣老板娘", "火锅店角色"],
        "dialect": "川渝方言口音",
    },
]

# MiniMax Speech 2.8 (`speech-2.8-hd` / `speech-2.8-turbo` `/v1/t2a_v2`) 官方系统音色目录
MINIMAX_SPEECH_28_CATALOG: list[dict[str, Any]] = [
    {
        "voice_id": "male-qn-qingse",
        "label": "青涩接地气青年男声（AI-Canvas 默认兼容 ID）",
        "gender": "m",
        "archetypes": ["穷鬼男主", "外卖骑手", "打杂小弟", "年轻试睡员"],
    },
    {
        "voice_id": "male-qn-jingying",
        "label": "沉稳冷峻青年男声",
        "gender": "m",
        "archetypes": ["掌眼先生", "木灵", "白龙", "冷静店主"],
    },
    {
        "voice_id": "male-qn-badao",
        "label": "张扬强势/反派男声",
        "gender": "m",
        "archetypes": ["嚣张反派", "啃老族", "富二代", "暴躁雇主"],
    },
    {
        "voice_id": "audiobook_male_2",
        "label": "浑厚沧桑烟嗓老者/东北豪爽男声",
        "gender": "m",
        "archetypes": ["老座钟", "东北吹手", "马桶圈", "风水先生", "废品站大爷"],
    },
    {
        "voice_id": "female-yujie",
        "label": "干练毒舌御姐音",
        "gender": "f",
        "archetypes": ["二手家具贩子", "毒舌女主", "强势女高管"],
    },
    {
        "voice_id": "female-chengshu",
        "label": "成熟市井阿姨/主母女声",
        "gender": "f",
        "archetypes": ["晾衣架阿姨", "包租婆", "护工大姐", "豪门太太"],
    },
    {
        "voice_id": "female-shaonv",
        "label": "清脆灵动少女音",
        "gender": "f",
        "archetypes": ["年轻女配", "古灵精怪少女"],
    },
]

VALID_DOUBAO_IDS = {v["voice_id"] for v in DOUBAO_TTS_2_CATALOG}
VALID_MINIMAX_IDS = {v["voice_id"] for v in MINIMAX_SPEECH_28_CATALOG}
VALID_MINIMAX_EMOTIONS = {"neutral", "happy", "sad", "angry", "fearful", "disgusted", "surprised"}


def _heuristic_pick_voices(char_info: dict[str, Any]) -> tuple[dict[str, Any], dict[str, Any]]:
    """确定性关键词兜底选角器：确保即使模型输出了不存在的 ID，也能回落到最贴合人设的真实官方音色。"""
    blob = " ".join(
        str(char_info.get(k, ""))
        for k in ("name", "role", "vivid_traits", "speech_style", "personality", "identity")
    )
    is_female = any(w in blob for w in ("女主", "女孩", "少女", "阿姨", "大妈", "太太", "老板娘", "王姐", "小满", "她", "女"))

    if is_female:
        if any(w in blob for w in ("四川", "川渝", "火锅")):
            db = next(v for v in DOUBAO_TTS_2_CATALOG if v["voice_id"] == "zh_female_chuanmeizi_mars_bigtts")
            mm = next(v for v in MINIMAX_SPEECH_28_CATALOG if v["voice_id"] == "female-chengshu")
        elif any(w in blob for w in ("阿姨", "大妈", "婆婆", "包租", "太太", "护工", "碎嘴")):
            db = next(v for v in DOUBAO_TTS_2_CATALOG if v["voice_id"] == "zh_female_popo_mars_bigtts")
            mm = next(v for v in MINIMAX_SPEECH_28_CATALOG if v["voice_id"] == "female-chengshu")
        elif any(w in blob for w in ("毒舌", "贩子", "踹门", "算钱", "老板娘", "御姐")):
            db = next(v for v in DOUBAO_TTS_2_CATALOG if v["voice_id"] == "zh_female_shuangkuaisisi_emo_v2_mars_bigtts")
            mm = next(v for v in MINIMAX_SPEECH_28_CATALOG if v["voice_id"] == "female-yujie")
        else:
            db = next(v for v in DOUBAO_TTS_2_CATALOG if v["voice_id"] == "zh_female_wanwanxiaohe_moon_bigtts")
            mm = next(v for v in MINIMAX_SPEECH_28_CATALOG if v["voice_id"] == "female-shaonv")
    else:
        if any(w in blob for w in ("东北", "大碴子", "唢呐", "吹手", "老铁", "马桶")):
            db = next(v for v in DOUBAO_TTS_2_CATALOG if v["voice_id"] == "zh_male_dongbeilaotie_mars_bigtts")
            mm = next(v for v in MINIMAX_SPEECH_28_CATALOG if v["voice_id"] == "audiobook_male_2")
        elif any(w in blob for w in ("老头", "沙哑", "苍老", "座钟", "大爷", "老先生", "罗盘")):
            db = next(v for v in DOUBAO_TTS_2_CATALOG if v["voice_id"] == "zh_male_yuanboxiaoshu_moon_bigtts")
            mm = next(v for v in MINIMAX_SPEECH_28_CATALOG if v["voice_id"] == "audiobook_male_2")
        elif any(w in blob for w in ("木灵", "白龙", "白庚", "甲生", "掌眼", "清冷", "道观")):
            db = next(v for v in DOUBAO_TTS_2_CATALOG if v["voice_id"] == "zh_male_lengkugege_emo_v2_mars_bigtts")
            mm = next(v for v in MINIMAX_SPEECH_28_CATALOG if v["voice_id"] == "male-qn-jingying")
        elif any(w in blob for w in ("啃老", "反派", "心虚", "富二代", "赵磊")):
            db = next(v for v in DOUBAO_TTS_2_CATALOG if v["voice_id"] == "zh_male_aojiaobazong_moon_bigtts")
            mm = next(v for v in MINIMAX_SPEECH_28_CATALOG if v["voice_id"] == "male-qn-badao")
        elif any(w in blob for w in ("穷", "外卖", "试睡", "碎碎念", "打杂")):
            db = next(v for v in DOUBAO_TTS_2_CATALOG if v["voice_id"] == "zh_male_beijingxiaoye_emo_v2_mars_bigtts")
            mm = next(v for v in MINIMAX_SPEECH_28_CATALOG if v["voice_id"] == "male-qn-qingse")
        else:
            db = next(v for v in DOUBAO_TTS_2_CATALOG if v["voice_id"] == "zh_male_yangguangqingnian_emo_v2_mars_bigtts")
            mm = next(v for v in MINIMAX_SPEECH_28_CATALOG if v["voice_id"] == "male-qn-qingse")

    return db, mm


def format_vocal_performance_line(character_name: str, vocal_bracket: str, line_text: str) -> str:
    """
    将角色对白格式化为 Seedance 2.5 / MiniMax H3 识别度最高的【物理发声括号 + 说话人 + 引号台词】格式。
    示例：（人声倒吸凉气，压低嗓门尾音发颤）陆拾说：“先说好，房东没付驱魔费！”
    """
    b = str(vocal_bracket or "").strip()
    if not b:
        b = "（人声自然清晰，贴合动作节奏）"
    if not b.startswith("（"):
        b = f"（{b.strip('()（）')}）"
    if not b.startswith("（人声"):
        b = "（人声" + b[1:]
    clean_line = str(line_text or "").strip().strip("“”\"'")
    return f"{b}{character_name}说：“{clean_line}”"


def enforce_silence_lock(ambient_sfx: str) -> str:
    """为无对白子镜头强制注入静音防幻觉锁，根治视频模型让闭嘴角色乱说外星语的通病。"""
    sfx = str(ambient_sfx or "").strip().rstrip("。；;")
    if not sfx:
        sfx = "细微衣料摩擦声与室内环境底噪"
    if "无台词" in sfx:
        return f"{sfx}。"
    return f"无台词，仅有{sfx}。"


def compile_voice_cast(
    client: LLMClient | None,
    proj_dir: Path,
    bible: dict[str, Any],
    extra_characters: list[dict[str, Any]] | None = None,
) -> dict[str, Any]:
    """
    为项目全角色生成字节 Doubao TTS 2.0 + MiniMax Speech 2.8 双平台音色选角表与 1+3 声音样本卡。
    """
    raw_chars = list(bible.get("characters") or [])
    existing_names = {str(c.get("name", "")).strip() for c in raw_chars}
    for ec in extra_characters or []:
        nm = str(ec.get("name", "")).strip()
        if nm and nm not in existing_names:
            raw_chars.append(ec)
            existing_names.add(nm)

    llm_by_name: dict[str, dict[str, Any]] = {}
    if client is not None and raw_chars:
        sys_prompt = (
            "你是资深动画与短剧配音导演（精通字节火山引擎 Doubao TTS 2.0 与 MiniMax Speech 2.8 声音指导）。\n"
            "请从下方给定的【官方真实音色 ID 白名单】中，为每位角色（含会说话的家具/器灵）选配最贴脸的字节 `doubao_voice_id` 与 MiniMax `minimax_voice_id`，"
            "并撰写该角色的：\n"
            "1. `voice_design_prompt`（20~42 字 Breeze-TTS-2 自然选角句：如「一位声音清脆明亮的年轻女性，使用标准普通话，语速轻快，语气亲切自然。」；全用正面听感形容词，严禁否定词、棚录术语、剧情梗、引号台词或双重冲突情绪）；\n"
            "2. `singing_vocal_tags`（英文逗号标签，供角色主题曲演唱绑定声线质感）；\n"
            "3. `primary_timbre_line`（1 句 18~28 字角色直接开口说出的纯口语试音台词，严禁写话术总结、设定说明或括号动作）；\n"
            "4. `emotion_samples`（3 档核心情绪台词：常态算账/冷幽默、惊恐破音/急促、爆发怒怼/镇场，每条含 `label`、`minimax_emotion`、`vocal_bracket` 物理发声括号、`transcript`）。\n\n"
            f"【字节 Doubao TTS 2.0 可选音色库】：\n{json.dumps(DOUBAO_TTS_2_CATALOG, ensure_ascii=False)}\n\n"
            f"【MiniMax Speech 2.8 可选音色库】：\n{json.dumps(MINIMAX_SPEECH_28_CATALOG, ensure_ascii=False)}\n\n"
            "严格输出 JSON Object：\n"
            "{\n"
            '  "characters": [\n'
            "    {\n"
            '      "name": str,\n'
            '      "gender": "男|女",\n'
            '      "age_band": str,\n'
            '      "dialect_tag": str,\n'
            '      "doubao_voice_id": str,\n'
            '      "minimax_voice_id": str,\n'
            '      "default_speed": number,\n'
            '      "voice_design_prompt": str,\n'
            '      "singing_vocal_tags": str,\n'
            '      "primary_timbre_line": str,\n'
            '      "emotion_samples": [\n'
            '        {"label": str, "minimax_emotion": "neutral|happy|sad|angry|fearful|disgusted|surprised", "vocal_bracket": str, "transcript": str}\n'
            "      ]\n"
            "    }\n"
            "  ]\n"
            "}"
        )
        user_prompt = (
            f"【作品】：《{bible.get('series_title', proj_dir.name)}》\n"
            f"【角色设定表】：\n{json.dumps(raw_chars, ensure_ascii=False, indent=2)}"
        )
        res = client.call_json("fast", "voice_director_casting", sys_prompt, user_prompt, max_tokens=5000)
        for item in (res.get("characters") if isinstance(res, dict) else None) or []:
            if isinstance(item, dict) and item.get("name"):
                llm_by_name[str(item["name"]).strip()] = item

    cast_out: list[dict[str, Any]] = []
    for idx, ch in enumerate(raw_chars, start=1):
        cid = f"char-{idx:03d}"
        name = str(ch.get("name") or f"角色{idx}").strip()
        fb_db, fb_mm = _heuristic_pick_voices(ch)
        picked = llm_by_name.get(name, {})

        db_id = str(picked.get("doubao_voice_id") or "")
        if db_id not in VALID_DOUBAO_IDS:
            db_id = fb_db["voice_id"]
        db_meta = next((v for v in DOUBAO_TTS_2_CATALOG if v["voice_id"] == db_id), fb_db)

        mm_id = str(picked.get("minimax_voice_id") or "")
        if mm_id not in VALID_MINIMAX_IDS:
            mm_id = fb_mm["voice_id"]
        mm_meta = next((v for v in MINIMAX_SPEECH_28_CATALOG if v["voice_id"] == mm_id), fb_mm)

        raw_speed = picked.get("default_speed", 1.05)
        try:
            speed = round(max(0.75, min(1.5, float(raw_speed))), 2)
        except (TypeError, ValueError):
            speed = 1.0

        gender = str(picked.get("gender") or ("女" if db_meta["gender"] == "f" else "男"))
        age_band = str(picked.get("age_band") or "青年")
        dialect = str(picked.get("dialect_tag") or db_meta["dialect"])
        raw_design = str(picked.get("voice_design_prompt") or "").strip()
        if not raw_design or any(k in raw_design for k in ("话术", "吐槽", "批注体", "口头禅", "不说话", "触手拼字")):
            clean_dialect = "使用标准普通话" if "普通话" in dialect else f"带有{dialect}口音"
            if gender == "女":
                design_prompt = f"一位声音清脆明亮的年轻女性，{clean_dialect}，语速轻快，语气自然亲切。"
            else:
                design_prompt = f"一位声音清晰沉稳的年轻男性，{clean_dialect}，语速适中，语气自然真诚。"
        else:
            design_prompt = raw_design
        singing_tags = str(
            picked.get("singing_vocal_tags")
            or ("clear expressive Mandarin female vocal, crisp diction" if gender == "女" else "vivid Mandarin male storytelling vocal, natural chest tone")
        )

        voice_notes = (
            f"【音色锁定】MiniMax Speech 2.8: `{mm_id}` ({mm_meta['label']}) | "
            f"字节 Doubao TTS 2.0: `{db_id}` ({db_meta['label']}) | 语速 `{speed}x` | 口音：{dialect}。"
            f"声线特征：{design_prompt[:140]}"
        )

        raw_primary = str(picked.get("primary_timbre_line") or "").strip()
        if not raw_primary or any(k in raw_primary for k in ("话术", "吐槽", "批注体", "口头禅", "不说话", "触手拼字")):
            primary_line = f"这事咱们先不急，把来龙去脉理清楚，该怎么算就怎么算。"
        else:
            primary_line = raw_primary
        raw_emos = picked.get("emotion_samples") if isinstance(picked.get("emotion_samples"), list) else []
        if len(raw_emos) < 3:
            raw_emos = [
                {
                    "label": "常态冷幽默/算账",
                    "minimax_emotion": "neutral",
                    "vocal_bracket": f"（人声{dialect}自然松弛，带冷幽默停顿）",
                    "transcript": primary_line,
                },
                {
                    "label": "突发惊吓/急促破音",
                    "minimax_emotion": "fearful",
                    "vocal_bracket": "（人声倒抽一口凉气，语速陡然加快尾音发颤）",
                    "transcript": "等会儿等会儿！刚才那动静真是从里头传出来的？！",
                },
                {
                    "label": "高能反击/拍板镇场",
                    "minimax_emotion": "angry",
                    "vocal_bracket": "（人声中气猛地提起，咬字短促有力掷地有声）",
                    "transcript": "少来这套虚的，今天把规矩摆桌面上讲清楚！",
                },
            ]

        emo_clips: list[dict[str, Any]] = []
        for e_idx, emo in enumerate(raw_emos[:3], start=1):
            m_emo = str(emo.get("minimax_emotion") or "neutral").lower()
            if m_emo not in VALID_MINIMAX_EMOTIONS:
                m_emo = "neutral"
            tr = str(emo.get("transcript") or primary_line).strip()
            emo_clips.append(
                {
                    "clip_id": f"voice-{cid}-emo-{e_idx}",
                    "kind": "emotion",
                    "label": str(emo.get("label") or f"情绪参考{e_idx}"),
                    "minimax_emotion": m_emo,
                    "vocal_bracket": str(emo.get("vocal_bracket") or "（人声情绪饱满）"),
                    "transcript": tr,
                    "duration_sec": round(max(2.5, len(tr) / 3.8), 1),
                }
            )

        cast_out.append(
            {
                "character_id": cid,
                "name": name,
                "role": str(ch.get("role") or ""),
                "gender": gender,
                "age_band": age_band,
                "dialect_tag": dialect,
                "voice_notes": voice_notes,
                "singing_vocal_tags": singing_tags,
                "doubao_tts_2_0": {
                    "provider": "libapi/volcengine",
                    "model": "doubao-tts-2.0",
                    "voice_id": db_id,
                    "voice_label": db_meta["label"],
                    "speed": speed,
                    "response_format": "mp3",
                },
                "minimax_speech_2_8": {
                    "provider": "minimax",
                    "model": "speech-2.8-hd",
                    "endpoint": "POST https://api.minimax.cn/v1/t2a_v2",
                    "voice_id": mm_id,
                    "voice_label": mm_meta["label"],
                    "speed": speed,
                    "format": "mp3",
                    "voice_design_prompt": design_prompt,
                },
                "voice_samples": {
                    "primary_timbre": {
                        "clip_id": f"voice-{cid}-timbre",
                        "kind": "timbre",
                        "label": f"{name}·主音色干声",
                        "minimax_emotion": "neutral",
                        "vocal_bracket": f"（人声{dialect}，吐字清晰干净无底噪）",
                        "transcript": primary_line,
                        "duration_sec": round(max(3.0, len(primary_line) / 3.8), 1),
                    },
                    "emotion_clips": emo_clips,
                },
            }
        )

    payload = {
        "schema_version": "nw-voice-cast/2.0",
        "generated_at": utc_now_iso(),
        "series_title": str(bible.get("series_title") or proj_dir.name),
        "characters": cast_out,
    }
    atomic_write_json(proj_dir / "drama" / "voice_casting.json", payload)
    return payload


def maybe_prerender_voice_clips(
    voice_cast: dict[str, Any],
    out_voice_dir: Path,
    timeout_sec: float = 45.0,
) -> list[dict[str, Any]]:
    """
    可选预合成：若配置了 `MINIMAX_API_KEY`，调用 MiniMax `speech-2.8-hd` (`/v1/t2a_v2`)
    预生成每位角色的主音色干声与 3 档情绪音频，使 `.aicassets` 与 `.aicanvas` 角色卡自带真实可播音频。
    """
    api_key = os.getenv("MINIMAX_API_KEY", "").strip()
    base_url = (os.getenv("MINIMAX_BASE_URL", "https://api.minimax.cn").strip() or "https://api.minimax.cn").rstrip("/")
    out_voice_dir.mkdir(parents=True, exist_ok=True)
    if not api_key:
        return [{"status": "skipped", "reason": "未配置 MINIMAX_API_KEY，已将精确音色 ID 与试音词预填至 AI-Canvas 角色卡与 TTS 节点"}]

    headers = {"Authorization": f"Bearer {api_key}", "Content-Type": "application/json"}
    receipts: list[dict[str, Any]] = []
    for ch in voice_cast.get("characters") or []:
        mm = ch.get("minimax_speech_2_8") or {}
        samples = ch.get("voice_samples") or {}
        all_clips = [samples.get("primary_timbre"), *(samples.get("emotion_clips") or [])]
        for clip in [c for c in all_clips if isinstance(c, dict)]:
            cid = str(clip.get("clip_id") or "voice")
            req_body = {
                "model": mm.get("model", "speech-2.8-hd"),
                "text": str(clip.get("transcript") or ""),
                "stream": False,
                "output_format": "hex",
                "voice_setting": {
                    "voice_id": mm.get("voice_id", "male-qn-qingse"),
                    "speed": float(mm.get("speed", 1.0)),
                    "emotion": str(clip.get("minimax_emotion") or "neutral"),
                },
                "audio_setting": {"format": "mp3", "sample_rate": 32000, "bitrate": 128000},
            }
            try:
                with httpx.Client(timeout=timeout_sec) as http:
                    resp = http.post(f"{base_url}/v1/t2a_v2", headers=headers, json=req_body)
                data = resp.json() if resp.status_code == 200 else {}
                audio_hex = ((data.get("data") or {}).get("audio")) or ""
                if not audio_hex:
                    receipts.append({"clip_id": cid, "status": "api_skipped", "detail": str(data.get("base_resp") or resp.status_code)})
                    continue
                audio_bytes = bytes.fromhex(audio_hex)
                fp = out_voice_dir / f"{cid}.mp3"
                fp.write_bytes(audio_bytes)
                clip["prerendered_file"] = str(fp)
                receipts.append({"clip_id": cid, "status": "rendered", "file": str(fp), "bytes": len(audio_bytes)})
            except Exception as exc:
                receipts.append({"clip_id": cid, "status": "error", "detail": str(exc)[:200]})
    return receipts
