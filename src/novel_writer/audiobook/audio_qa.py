"""
audio_qa.py
可选 1 轮盲听多模态 Audio QA 闭环（Gemini 原生听 `.mp3` 抓错读/重呼吸/混音失衡 → 定向重录 <=3 句 + 微调混音）。
"""

from __future__ import annotations

import base64
import json
import re
from pathlib import Path
from typing import Any

import httpx
from json_repair import repair_json

from novel_writer.audiobook.config import AudioStudioConfig
from novel_writer.audiobook.script_compiler import format_tts_text, is_narrator, sanitize_line_tags
from novel_writer.audiobook.config import load_audio_presets

PASS_SCORE_THRESHOLD = 8.5


def run_blind_audio_judge(
    config: AudioStudioConfig,
    mp3_path: Path,
    lines_meta: list[dict[str, Any]],
    current_mix: dict[str, Any],
    timeout_sec: float = 90.0,
) -> dict[str, Any]:
    """让多模态 Gemini 盲听成品 `.mp3`，返回结构化评分与定向修复建议（不做任何暗示）。"""
    if not config.google_api_key:
        return {
            "skipped": True,
            "reason": "未配置 GOOGLE_API_KEY，已自动跳过盲听 Audio QA。",
        }

    mp3_b64 = base64.b64encode(mp3_path.read_bytes()).decode("ascii")
    compact_lines = [
        {
            "index": i,
            "scene": ln.get("scene", 1),
            "speaker": ln.get("speaker", "旁白"),
            "text": ln.get("text", ""),
            "tags": ln.get("tags", []),
            "bgm_cue": ln.get("bgm_cue", "normal"),
        }
        for i, ln in enumerate(lines_meta)
    ]

    prompt = f"""你是顶级商业有声剧终审听觉质检导演（Audio QA Judge）。
请认真从头到尾盲听这段 `.mp3` 音频，逐字对照下方剧本，仅汇报真正影响听感的问题：
1. 读音与多音字错误（是否有错读、吞字、口糊、漏字？若有，在 line_repairs 里改写为不会错读的自然口语词）；
2. 重呼吸与气口瑕疵（特别是旁白是否出现刺耳吸气/叹气声？旁白修复严禁添加任何情感标签）；
3. 节奏停顿、情绪张力与 BGM 混音平衡（当前参数：{json.dumps(current_mix, ensure_ascii=False)}）。

剧本台词列表（0-based index）：
{json.dumps(compact_lines, ensure_ascii=False, indent=2)}

严格输出 JSON（最多只重录 3 句最影响听感的问题行；若整体已达到商业可发布水准，overall_score >= 8.5 且 verdict 为 PASS，line_repairs 为空）：
{{
  "overall_score": 8.8,
  "verdict": "PASS 或 REPAIR",
  "summary": "2~3 句简明听觉总评",
  "detected_issues": [
    {{"line_index": 0, "category": "pronunciation|breath|pacing|emotion|bgm_mix", "severity": "high|medium|low", "detail": "具体听到的瑕疵"}}
  ],
  "line_repairs": [
    {{"index": 0, "reason": "重录原因", "new_text": "修改后的干净台词文本（不含标签）", "new_tags": []}}
  ],
  "mix_repairs": {{
    "bgm_volume": 0.38,
    "scene_gap_ms": 850,
    "mute_pad_after_ms": 320
  }}
}}"""

    proxy = config.global_proxy or None
    if config.audio_qa_protocol == "openai_chat":
        url = f"{config.audio_qa_base_url.rstrip('/')}/chat/completions"
        payload = {
            "model": config.audio_qa_model,
            "temperature": 0.2,
            "messages": [
                {
                    "role": "user",
                    "content": [
                        {"type": "text", "text": prompt},
                        {"type": "input_audio", "input_audio": {"data": mp3_b64, "format": "mp3"}},
                    ],
                }
            ],
        }
        headers = {"Authorization": f"Bearer {config.google_api_key}", "Content-Type": "application/json"}
    else:
        base = config.audio_qa_base_url.rstrip("/").removesuffix("/openai")
        url = f"{base}/models/{config.audio_qa_model}:generateContent?key={config.google_api_key}"
        payload = {
            "contents": [
                {
                    "parts": [
                        {"text": prompt},
                        {"inlineData": {"mimeType": "audio/mp3", "data": mp3_b64}},
                    ]
                }
            ],
            "generationConfig": {
                "responseMimeType": "application/json",
                "temperature": 0.2,
                "thinkingConfig": {"thinkingBudget": 1024},
            },
        }
        headers = {"Content-Type": "application/json"}

    with httpx.Client(proxy=proxy, timeout=timeout_sec) as client:
        resp = client.post(url, json=payload, headers=headers)
    if resp.status_code != 200:
        return {
            "skipped": True,
            "reason": f"Audio QA 接口返回 HTTP {resp.status_code}，保留初版成品。",
        }

    data = resp.json()
    if config.audio_qa_protocol == "openai_chat":
        raw_txt = data.get("choices", [{}])[0].get("message", {}).get("content", "")
    else:
        raw_txt = (
            data.get("candidates", [{}])[0]
            .get("content", {})
            .get("parts", [{}])[0]
            .get("text", "")
        )
    match = re.search(r"\{.*\}", raw_txt, re.S)
    parsed = json.loads(repair_json(match.group(0) if match else raw_txt))
    if not isinstance(parsed, dict):
        return {"skipped": True, "reason": "Audio QA 返回非 JSON 对象，保留初版成品。"}
    return parsed


def sanitize_repair_line(
    speaker: str,
    repair_item: dict[str, Any],
    provider: str,
    workspace_root: Path | None = None,
) -> tuple[str, list[str], str]:
    """确保 QA 自动修复后的文本依然严格遵守去重呼吸铁律（旁白零标签）。"""
    presets = load_audio_presets(workspace_root)
    rules = presets.get("anti_breath_rules", {})
    banned = {str(t).lower() for t in rules.get("banned_narrator_tags", [])}
    allowed = {str(t).lower() for t in rules.get("allowed_character_tags", [])}

    raw_text = str(repair_item.get("new_text") or repair_item.get("new_tts_text") or "").strip()
    raw_tags = repair_item.get("new_tags") if isinstance(repair_item.get("new_tags"), list) else []
    plain, clean_tags = sanitize_line_tags(speaker, raw_text, raw_tags, banned, allowed)
    if is_narrator(speaker):
        clean_tags = []
    tts_text = format_tts_text(plain, clean_tags, provider=provider, speaker=speaker)
    return plain, clean_tags, tts_text
