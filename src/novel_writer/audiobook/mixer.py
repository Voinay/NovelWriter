"""
mixer.py
纯 `.mp3` 有声读物母带混音器（内置 Demo 06/07 验证通过的去重呼吸链 + 剧本联动 BGM 进退与 2:1 轻闪避）。
"""

from __future__ import annotations

import subprocess
from pathlib import Path
from typing import Any

from novel_writer.audiobook.tts_providers import probe_duration_ms
from novel_writer.exceptions import LLMExecutionError

DEFAULT_MIX_CONFIG: dict[str, Any] = {
    "bgm_volume": 0.38,
    "scene_gap_ms": 850,
    "default_line_gap_ms": 220,
    "climax_gap_after_ms": 420,
    "mute_pad_before_ms": 180,
    "mute_pad_after_ms": 320,
    "debreath_highpass_hz": 100,
    "debreath_gate_threshold": 0.018,
    "debreath_gate_ratio": 3.5,
    "master_lufs": -14.0,
}


def compute_timeline(
    line_paths: list[Path],
    lines_meta: list[dict[str, Any]],
    mix_cfg: dict[str, Any] | None = None,
) -> dict[str, Any]:
    """根据每句真实时长、场景切换与 `bgm_cue` 计算精确毫秒时间轴与 BGM 进退节点。"""
    cfg = {**DEFAULT_MIX_CONFIG, **(mix_cfg or {})}
    scene_gap_ms = max(450, min(1600, int(cfg.get("scene_gap_ms", 850))))
    default_gap = max(100, min(900, int(cfg.get("default_line_gap_ms", 220))))
    climax_gap = max(200, min(1200, int(cfg.get("climax_gap_after_ms", 420))))
    pad_before = max(80, min(400, int(cfg.get("mute_pad_before_ms", 180))))
    pad_after = max(150, min(800, int(cfg.get("mute_pad_after_ms", 320))))
    gap_overrides = {
        int(k): max(100, min(1400, int(v)))
        for k, v in (cfg.get("gap_overrides") or {}).items()
    }

    placed: list[dict[str, Any]] = []
    cursor_ms = 350
    prev_scene: int | None = None
    climax_window: tuple[float, float] | None = None
    silence_start_sec: float | None = None
    ending_return_sec: float | None = None

    for idx, (path, ln) in enumerate(zip(line_paths, lines_meta)):
        scene = int(ln.get("scene") or 1)
        if prev_scene is not None and scene != prev_scene:
            cursor_ms += scene_gap_ms
            if silence_start_sec is None:
                silence_start_sec = max(0.2, (cursor_ms - scene_gap_ms + 150) / 1000.0)
        prev_scene = scene

        dur_ms = probe_duration_ms(path)
        start_ms = cursor_ms
        end_ms = start_ms + dur_ms
        cue = str(ln.get("bgm_cue") or "normal")

        if cue == "climax_mute" and climax_window is None:
            climax_window = (
                max(0.0, (start_ms - pad_before) / 1000.0),
                (end_ms + pad_after) / 1000.0,
            )
        elif cue == "scene_break_silence" and silence_start_sec is None:
            silence_start_sec = max(0.0, (start_ms - 150) / 1000.0)
        elif cue == "ending_return" and ending_return_sec is None:
            ending_return_sec = max(0.0, (start_ms - 120) / 1000.0)

        line_gap = int(ln.get("gap_after_ms") or default_gap)
        if cue == "climax_mute":
            line_gap = max(line_gap, climax_gap)
        line_gap = gap_overrides.get(idx, line_gap)

        placed.append(
            {
                "index": idx,
                "path": str(path),
                "speaker": ln.get("speaker", "旁白"),
                "scene": scene,
                "bgm_cue": cue,
                "start_ms": start_ms,
                "end_ms": end_ms,
                "duration_ms": dur_ms,
            }
        )
        cursor_ms = end_ms + (0 if idx == len(lines_meta) - 1 else line_gap)

    total_sec = (cursor_ms + 1500) / 1000.0
    return {
        "placed": placed,
        "total_sec": round(total_sec, 3),
        "climax_window": climax_window,
        "silence_start_sec": silence_start_sec,
        "ending_return_sec": ending_return_sec,
    }


def _build_bgm_volume_expr(timeline: dict[str, Any], is_short_track: bool = False, bgm_dur_sec: float = 15.0) -> str:
    """构建 ffmpeg 逐帧 BGM 音量包络；短素材采用首尾呼应模式避免机械死循环。"""
    climax = timeline.get("climax_window")
    s_break = timeline.get("silence_start_sec")
    e_ret = timeline.get("ending_return_sec")
    total_sec = float(timeline.get("total_sec") or 50.0)

    if is_short_track:
        intro_end = max(6.0, min(s_break or 15.0, max(8.0, bgm_dur_sec) - 0.5, total_sec * 0.35))
        intro_fade_st = max(1.5, intro_end - 2.2)
        tail_st = e_ret or max(intro_end + 3.0, total_sec - min(15.0, bgm_dur_sec))
        return (
            f"if(lt(t,0.5), t/0.5, "
            f"if(lt(t,{intro_fade_st:.3f}), 1, "
            f"if(lt(t,{intro_end:.3f}), max(0,({intro_end:.3f}-t)/2.2), "
            f"if(lt(t,{tail_st:.3f}), 0, "
            f"min(1,(t-{tail_st:.3f})/1.0)))))"
        )

    # 完整四段剧情包络（与 Demo 06 / 07 一致）
    if climax and s_break and e_ret and climax[1] < s_break < e_ret:
        m_st, m_en = climax
        return (
            f"if(lt(t,{m_st:.3f}), min(1,t/0.4), "
            f"if(lt(t,{m_en:.3f}), 0, "
            f"if(lt(t,{s_break:.3f}), min(1,(t-{m_en:.3f})/0.35), "
            f"if(lt(t,{e_ret:.3f}), 0, "
            f"min(1,(t-{e_ret:.3f})/0.6)))))"
        )
    if climax:
        m_st, m_en = climax
        return (
            f"if(lt(t,{m_st:.3f}), min(1,t/0.4), "
            f"if(lt(t,{m_en:.3f}), 0, "
            f"min(1,(t-{m_en:.3f})/0.35)))"
        )
    if s_break and e_ret and s_break < e_ret:
        return (
            f"if(lt(t,{s_break:.3f}), min(1,t/0.4), "
            f"if(lt(t,{e_ret:.3f}), 0, "
            f"min(1,(t-{e_ret:.3f})/0.6)))"
        )
    return "min(1,t/0.5)"


def render_audiobook_mix(
    line_paths: list[Path],
    lines_meta: list[dict[str, Any]],
    out_mp3: Path,
    bgm_src: Path | None = None,
    mix_cfg: dict[str, Any] | None = None,
) -> dict[str, Any]:
    """执行去重呼吸人声总线 + 可选剧本联动 BGM 混音并输出 192kbps 纯 `.mp3`。"""
    if not line_paths:
        raise LLMExecutionError("没有可混音的台词音频片段。")

    cfg = {**DEFAULT_MIX_CONFIG, **(mix_cfg or {})}
    timeline = compute_timeline(line_paths, lines_meta, cfg)
    total_sec = float(timeline["total_sec"])
    placed = timeline["placed"]

    hp_hz = max(60, min(160, int(cfg.get("debreath_highpass_hz", 100))))
    gate_th = max(0.008, min(0.05, float(cfg.get("debreath_gate_threshold", 0.018))))
    gate_ratio = max(1.5, min(6.0, float(cfg.get("debreath_gate_ratio", 3.5))))
    bgm_vol = max(0.18, min(0.55, float(cfg.get("bgm_volume", 0.38))))
    master_lufs = max(-18.0, min(-12.0, float(cfg.get("master_lufs", -14.0))))

    inputs: list[str] = []
    filters: list[str] = []
    dlabels: list[str] = []

    for i, item in enumerate(placed):
        inputs.extend(["-i", item["path"]])
        st_ms = item["start_ms"]
        # 压缩器前先做 100Hz highpass + agate 去气口，彻底消除重呼吸被压缩器放大
        filters.append(
            f"[{i}:a]aformat=sample_rates=48000:channel_layouts=stereo,"
            f"highpass=f={hp_hz},agate=threshold={gate_th:.4f}:ratio={gate_ratio:.1f}:attack=8:release=90,"
            f"adelay={st_ms}|{st_ms},apad=whole_dur={total_sec:.3f}[d{i}]"
        )
        dlabels.append(f"[d{i}]")

    if bgm_src and bgm_src.is_file():
        filters.append(
            "".join(dlabels)
            + f"amix=inputs={len(dlabels)}:duration=first:normalize=0,"
            "acompressor=threshold=-14dB:ratio=1.8:attack=12:release=140,"
            "loudnorm=I=-15:TP=-1.5:LRA=9,asplit=2[vo_main][vo_sc]"
        )
        bgm_dur_sec = probe_duration_ms(bgm_src) / 1000.0
        is_short = bgm_dur_sec < total_sec * 0.75
        bgm_i = len(placed)
        inputs.extend(["-stream_loop", "-1", "-i", str(bgm_src)])
        vol_expr = _build_bgm_volume_expr(timeline, is_short_track=is_short, bgm_dur_sec=bgm_dur_sec)
        fade_out_st = max(1.0, total_sec - 2.0)
        filters.append(
            f"[{bgm_i}:a]aformat=sample_rates=48000:channel_layouts=stereo,atrim=0:{total_sec:.3f},"
            "loudnorm=I=-15:TP=-1.5:LRA=9,"
            "equalizer=f=2000:t=q:w=1.2:g=-3,"
            f"volume={bgm_vol:.2f},"
            f"volume='{vol_expr}':eval=frame,"
            f"afade=t=out:st={fade_out_st:.3f}:d=2.0[bgm_cued]"
        )
        filters.append(
            "[bgm_cued][vo_sc]sidechaincompress=threshold=0.06:ratio=2.0:attack=25:release=350:makeup=1[bgm_ducked]"
        )
        filters.append(
            f"[vo_main][bgm_ducked]amix=inputs=2:duration=first:normalize=0,"
            f"loudnorm=I={master_lufs:.1f}:TP=-1.5:LRA=9[master]"
        )
    else:
        filters.append(
            "".join(dlabels)
            + f"amix=inputs={len(dlabels)}:duration=first:normalize=0,"
            "acompressor=threshold=-14dB:ratio=1.8:attack=12:release=140,"
            f"loudnorm=I={master_lufs:.1f}:TP=-1.5:LRA=9[master]"
        )

    out_mp3.parent.mkdir(parents=True, exist_ok=True)
    proc = subprocess.run(
        [
            "ffmpeg",
            "-y",
            *inputs,
            "-filter_complex",
            ";".join(filters),
            "-map",
            "[master]",
            "-c:a",
            "libmp3lame",
            "-b:a",
            "192k",
            str(out_mp3),
        ],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.PIPE,
        text=True,
    )
    if proc.returncode != 0 or not out_mp3.is_file():
        raise LLMExecutionError(f"ffmpeg 混音失败：{(proc.stderr or '')[-400:]}")

    final_ms = probe_duration_ms(out_mp3)
    timeline["final_duration_sec"] = round(final_ms / 1000.0, 2)
    timeline["bgm_used"] = str(bgm_src) if (bgm_src and bgm_src.is_file()) else None
    timeline["output_mp3"] = str(out_mp3)
    return timeline
