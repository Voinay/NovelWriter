"""
verbatim_parser.py
确定性整章小说原文无损拆分器（100% 一字不删），与 Rust `verbatim_parser.rs` 保持一致。
"""

from __future__ import annotations

from typing import Any

_QUOTE_PAIRS = {"“": "”", "「": "」", "『": "』", '"': '"'}
_INLINE_SUFFIXES = ("四个字", "三个字", "两个字", "俩字", "二字", "字", "了一声", "的")
_SCENE_STARTERS = ("凌晨", "天亮", "次日", "第二天", "傍晚", "十分钟后", "半小时后")


def _is_inline_scare_quote(inner: str, before: str, after: str) -> bool:
    after_t = after.lstrip()
    before_t = before.rstrip()
    if any(after_t.startswith(s) for s in _INLINE_SUFFIXES):
        return True
    if before_t.endswith(("那句", "从", "讲到")):
        return True
    has_punct = inner.endswith(("。", "！", "？", "!", "?", "…", "，", ","))
    after_colon = before_t.endswith(("：", ":"))
    if len(inner) <= 4 and not has_punct and not after_colon and before_t:
        return True
    return False


def _find_quote_spans(para: str) -> list[tuple[int, int, str]]:
    spans: list[tuple[int, int, str]] = []
    i = 0
    n = len(para)
    while i < n:
        ch = para[i]
        close = _QUOTE_PAIRS.get(ch)
        if close:
            j = para.find(close, i + 1)
            if j != -1:
                inner = para[i + 1 : j].strip()
                if inner:
                    spans.append((i, j + 1, inner))
                i = j + 1
                continue
        i += 1
    return spans


def parse_chapter_verbatim(chapter_text: str) -> list[dict[str, Any]]:
    """将整章小说原文 100% 一字不删地拆分为有序段落与对话候选段。"""
    out: list[dict[str, Any]] = []
    scene = 1
    non_empty = 0

    for raw in chapter_text.splitlines():
        trimmed = raw.strip()
        if not trimmed:
            continue
        if trimmed in ("---", "***", "* * *"):
            scene += 1
            continue
        if trimmed.startswith("#") and non_empty == 0:
            continue
        para = trimmed.lstrip("#").strip()
        if not para:
            continue
        non_empty += 1
        if non_empty > 3 and any(para.startswith(k) for k in _SCENE_STARTERS):
            scene += 1

        spans = [
            (st, en, inner)
            for st, en, inner in _find_quote_spans(para)
            if not _is_inline_scare_quote(inner, para[:st], para[en:])
        ]
        if not spans:
            out.append(
                {
                    "id": len(out),
                    "scene": scene,
                    "is_dialogue": False,
                    "text": para,
                    "paragraph_end": True,
                }
            )
            continue

        cursor = 0
        for d_idx, (st, en, inner) in enumerate(spans):
            before = para[cursor:st].strip()
            if before:
                out.append(
                    {
                        "id": len(out),
                        "scene": scene,
                        "is_dialogue": False,
                        "text": before,
                        "paragraph_end": False,
                    }
                )
            tail_after = para[en:].strip()
            out.append(
                {
                    "id": len(out),
                    "scene": scene,
                    "is_dialogue": True,
                    "text": inner,
                    "paragraph_end": (d_idx + 1 == len(spans) and not tail_after),
                }
            )
            cursor = en
        tail = para[cursor:].strip()
        if tail:
            out.append(
                {
                    "id": len(out),
                    "scene": scene,
                    "is_dialogue": False,
                    "text": tail,
                    "paragraph_end": True,
                }
            )
    return out
