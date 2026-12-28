"""Automated unit, schema-compatibility, and mocked end-to-end tests for NovelWriter & AI-Canvas Bridge 2.0."""

from __future__ import annotations

import json
import tarfile
from pathlib import Path
from typing import Any

import pytest

from novel_writer.asset_stylist import compile_styled_assets, needs_neutral_gray_backdrop
from novel_writer.auditor import scan_readability, strip_chapter_heading
from novel_writer.cli import main as cli_main
from novel_writer.drama_compiler import aicanvas_episode_script_fingerprint, compile_episodes_and_shotlists
from novel_writer.exceptions import InputValidationError
from novel_writer.exporter import _AIC_BASE_KEYS, _AIC_CHAR_KEYS, _AIC_PROP_KEYS, _AIC_SCENE_KEYS, export_ai_canvas_bundle
from novel_writer.greenlight import run_express_flow
from novel_writer.llm import extract_json_payload
from novel_writer.music_director import compile_music_pack, sanitize_copyright_text
from novel_writer.rolling import run_rolling_batch
from novel_writer.storage import (
    atomic_write_json,
    atomic_write_text,
    init_project_dir,
    rebuild_manuscripts,
    validate_project_slug,
)
from novel_writer.voice_director import compile_voice_cast, enforce_silence_lock, format_vocal_performance_line


class FakeLLMClient:
    """Deterministic zero-network mock LLM + Decision client for pipeline regression tests."""

    def __init__(self, log_dir: Path | None = None):
        self.log_dir = log_dir
        self.calls: list[str] = []

    def clone_with_overrides(self, overrides: dict[str, str]) -> "FakeLLMClient":
        return self

    def decide(self, step: str, context_text: str, questions: dict[str, dict[str, Any]]) -> dict[str, Any]:
        self.calls.append(f"decide:{step}")
        answers: dict[str, Any] = {}
        for k, q in questions.items():
            qtype = q.get("type")
            if qtype == "score":
                answers[k] = {"score": 2.85}
            elif qtype == "noul":
                answers[k] = {"noul": 0.03}
            elif qtype == "choice":
                if "pass" in (q.get("criteria") or {}):
                    answers[k] = {"choice": "pass", "probabilities": {"pass": 0.95, "revise": 0.04, "reject": 0.01}}
                elif "full_compile" in (q.get("criteria") or {}):
                    answers[k] = {"choice": "full_compile", "probabilities": {"full_compile": 0.9, "light_align": 0.08, "preserve_original": 0.02}}
                else:
                    answers[k] = {"choice": "X", "probabilities": {"X": 0.72, "Y": 0.28}}
        return {"provider": "mock", "model": "mock-decision-1", "answers": answers, "usage": {}}

    def call_json(self, slot: str, step: str, system_prompt: str, user_prompt: str, **kwargs: Any) -> Any:
        self.calls.append(f"json:{step}")
        if "extract_ledger" in step:
            return {
                "exact_last_ending_moment": "第1章结尾，男主蹲在老座钟前听见敲门声。",
                "hard_continuity_facts": ["余额47.8元", "裸手摸老家具才触发"],
                "character_voice_anchors": [{"name": "陆拾", "voice_and_habit": "碎碎念算账"}],
                "used_gags_and_plots_blacklist": ["马桶圈东北腔播报钓鱼直播"],
            }
        if "plan_pivot" in step or "plan_continue" in step:
            return {
                "series_title": "测试轻喜剧",
                "genre_and_tone": "都市市井轻喜剧",
                "narrative_voice_guide": "短句、接地气",
                "forbidden_premature_spoilers": ["终极秘密"],
                "show_dont_tell_playbook": [{"rule_name": "测试规则", "forbid_wiki_tell": "禁科普", "must_act_out_as": "演出来"}],
                "characters": [{"name": "陆拾", "role": "主角", "vivid_traits": "抠门", "speech_style": "短句"}],
                "chapters_plan": [
                    {
                        "chapter_num": 2,
                        "title": "新搭档进门",
                        "scene_1_detail": "新搭档踹门进来。",
                        "scene_2_detail": "撞翻老家具。",
                        "comedy_and_payoff_highlight": "相克笑点",
                        "chapter_end_hook": "门外响起新敲门声。",
                    }
                ],
            }
        return {
            "series_title": "测试轻喜剧",
            "genre_and_tone": "都市市井轻喜剧",
            "narrative_voice_guide": "短句、接地气",
            "logline": "穷鬼试睡员听家具吐槽。",
            "ch1_opening_forbidden_terms": ["禁抛词一"],
            "forbidden_premature_spoilers": ["终极秘密"],
            "show_dont_tell_playbook": [{"rule_name": "手套隔绝", "forbid_wiki_tell": "禁科普", "must_act_out_as": "戴摘手套测试"}],
            "characters": [{"name": "陆拾", "role": "主角", "vivid_traits": "抠门", "speech_style": "短句"}],
            "chapters_plan": [
                {
                    "chapter_num": 1,
                    "title": "四十七块八",
                    "Allowed_new_concepts_max2": ["试睡员", "老家具吐槽"],
                    "scene_1_detail": "门口看余额。",
                    "scene_2_detail": "座钟开口吐槽。",
                    "comedy_and_payoff_highlight": "座钟冷评",
                    "chapter_end_hook": "走廊尽头门反锁。",
                }
            ],
        }

    def call_text(self, slot: str, step: str, system_prompt: str, user_prompt: str, **kwargs: Any) -> str:
        self.calls.append(f"text:{step}")
        if step.startswith("ic_"):
            return "## 第零步\n试睡员替房东住凶宅。\n## 第一步\n余额47.8元，带保温杯和洗碗手套。"
        para = "陆拾蹲在门口划了两下手机屏幕，余额还是四十七块八。钥匙拧开门锁，老座钟当的一声响，沙哑嗓子冷评了一句又来一个。"
        return "\n\n".join([para] * 35)


def test_input_hardening_rejects_traversal_and_injection() -> None:
    assert extract_json_payload('[{"visual_style_anchor": "ok", "scenes": []}]') == {
        "visual_style_anchor": "ok",
        "scenes": [],
    }
    assert validate_project_slug("chaosheng_fishshop_v1") == "chaosheng_fishshop_v1"
    for bad in ("../etc/passwd", "a/b", "foo%2ebar", "book?x=1", "book#frag", "bad slug", ""):
        with pytest.raises(InputValidationError):
            validate_project_slug(bad)


def test_readability_scanner_catches_slop_wiki_spoilers_and_english() -> None:
    bad_text = (
        "## 第一章 《测试》\n\n"
        "他嘴角微勾起一抹冷笑，眼神中闪过一丝寒芒，不由得深吸一口气。\n"
        "原理跟做生意一样，所谓灵气，就是商品。他用 bare 手摸了一下，镜头拉远。\n"
        "这里提前剧透了潮汐印，而且他像一阵风又仿佛一只猫一样跳起来。"
    )
    stripped = strip_chapter_heading(bad_text)
    assert not stripped.startswith("## 第一章")
    bible = {"ch1_opening_forbidden_terms": ["潮汐印"], "forbidden_premature_spoilers": ["潮汐印"]}
    scan = scan_readability(stripped, bible=bible, is_chapter_1=True)
    assert scan["ai_slop_count"] >= 3
    assert scan["wiki_lecture_count"] >= 2
    assert scan["cam_jargon_count"] == 1
    assert "潮汐印" in scan["spoiler_hits"]
    assert "潮汐印" in scan["opening_premature_terms"]
    assert scan["dense_simile_para_count"] == 1
    assert "bare" in scan["stray_english_words"]


def test_voice_music_stylist_and_native_archives_full_contract(tmp_path: Path) -> None:
    proj_dir = init_project_dir("haunted_unit", projects_root=tmp_path)
    bible = {
        "series_title": "凶宅试睡员测试剧",
        "genre_and_tone": "都市市井轻喜剧 × 悬疑反转",
        "logline": "欠债外卖员去凶宅试睡，摸老家具听方言八卦。",
        "characters": [
            {"name": "陆拾", "role": "男主·穷鬼外卖试睡员", "vivid_traits": "26岁，带透明玻璃罐和黄色警示胶带", "speech_style": "碎碎念算账"},
            {"name": "蒋小满", "role": "女主·毒舌二手家具贩子", "vivid_traits": "28岁，踹门叉腰算钱", "speech_style": "毒舌短句"},
            {"name": "马桶圈", "role": "东北八卦马桶圈", "vivid_traits": "白色塑料材质，东北大碴子味", "speech_style": "东北大碴子嚷嚷"},
            {"name": "座钟", "role": "客厅老座钟", "vivid_traits": "沙哑老头嗓", "speech_style": "冷评短句"},
        ],
        "chapters_plan": [{"chapter_num": 1, "title": "四十七块八"}],
    }
    atomic_write_json(proj_dir / "story_bible.json", bible)
    atomic_write_json(
        proj_dir / "greenlight_card.json",
        {"signature_props": ["透明玻璃柳枝罐", "黄色施工警示胶带", "红木暗格衣柜"]},
    )
    atomic_write_text(
        proj_dir / "chapters" / "ch_001.md",
        "陆拾看了一眼手机屏幕，余额只剩四十七块八。“先说好，房东没给驱魔费！”他攥紧黄色警示胶带后退半步。\n",
    )

    # 1. 音色选角（字节 Doubao TTS 2.0 + MiniMax Speech 2.8）校验
    vc = compile_voice_cast(client=None, proj_dir=proj_dir, bible=bible)
    by_name = {c["name"]: c for c in vc["characters"]}
    assert by_name["陆拾"]["minimax_speech_2_8"]["voice_id"] == "male-qn-qingse"
    assert by_name["蒋小满"]["minimax_speech_2_8"]["voice_id"] == "female-yujie"
    assert by_name["马桶圈"]["doubao_tts_2_0"]["voice_id"] == "zh_male_dongbeilaotie_mars_bigtts"
    assert by_name["座钟"]["doubao_tts_2_0"]["voice_id"] == "zh_male_yuanboxiaoshu_moon_bigtts"
    assert format_vocal_performance_line("陆拾", "倒吸凉气尾音发颤", "谁在说话？") == "（人声倒吸凉气尾音发颤）陆拾说：“谁在说话？”"
    assert enforce_silence_lock("木门吱呀声") == "无台词，仅有木门吱呀声。"

    # 2. 三大造型资产（4:5 五格无头全身裁切 + 透明物 #808080 灰底 + 四视图场景）校验
    assert needs_neutral_gray_backdrop("透明玻璃柳枝罐", "装清水的透明瓶") is True
    styled = compile_styled_assets(
        client=None,
        proj_dir=proj_dir,
        bible=bible,
        voice_cast=vc,
        greenlight_card={"signature_props": ["透明玻璃柳枝罐", "黄色施工警示胶带"]},
    )
    lushi_sheet = next(c for c in styled["character_sheets"] if c["name"] == "陆拾")
    assert "neck-down body crops" in lushi_sheet["primary_sheet_prompt"]
    assert lushi_sheet["aspect_ratio"] == "4:5"
    glass_prop = next(p for p in styled["prop_sheets"] if "玻璃" in p["name"])
    assert glass_prop["neutral_gray_808080_required"] is True
    assert "#808080" in glass_prop["image_generation_prompt"]

    # 3. 剧本、UTF-16 指纹、StoryGraph 与 15s 多切块校验
    drama = compile_episodes_and_shotlists(client=None, proj_dir=proj_dir, bible=bible, styled_assets=styled, voice_cast=vc)
    assert drama["episode_count"] == 1
    ep1 = drama["episodes"][0]
    assert len(ep1["video_15s_blocks"]) == 6
    first_prompt = ep1["video_15s_blocks"][0]["prompt"]
    assert first_prompt.startswith("无字幕，无BGM。")
    assert "@drama{char-001:陆拾}" in first_prompt
    assert "无台词，仅有" in first_prompt
    fp = aicanvas_episode_script_fingerprint(ep1["episode_script"])
    assert ep1["episode_asset_roster"]["sourceFingerprints"]["character"] == fp
    ev_nodes = [n for n in drama["story_graph"]["nodes"] if n["kind"] == "event"]
    assert ev_nodes and ev_nodes[0]["evidence"]
    ev0 = ev_nodes[0]["evidence"][0]
    assert ev0["end"] - ev0["start"] == len(ev0["quote"].encode("utf-16-le")) // 2

    # 4. Suno + MiniMax Music 双协议 × 双方向 + 角色音色演唱曲 + 版权词清洗校验
    cleaned_ost, ost_hits = sanitize_copyright_text("像久石让和火影忍者一样的战斗配乐")
    assert ost_hits and "久石让" not in cleaned_ost and "火影忍者" not in cleaned_ost
    music = compile_music_pack(
        client=None,
        proj_dir=proj_dir,
        bible=bible,
        episodes_meta=[{"episode_num": 1, "title": "四十七块八"}],
        voice_cast=vc,
    )
    assert len(music["directions"]) == 2
    for d in music["directions"]:
        assert d["pure_instrumental_beds"][0]["minimax_music_api"]["payload"]["is_instrumental"] is True
        assert d["pure_instrumental_beds"][0]["suno_api"]["payload"]["instrumental"] is True
        song = d["character_vocal_songs"][0]
        assert song["minimax_music_api"]["payload"]["is_instrumental"] is False
        assert song["minimax_music_api"]["payload"]["refer_voice"] == "male-qn-qingse"
        assert song["suno_api"]["payload"]["personaName"] == "陆拾"

    # 5. `.aicassets` 与 `.aicanvas` 原生 tar.gz 归档结构与白名单校验
    bundle = export_ai_canvas_bundle(proj_dir)
    aicassets_p = Path(bundle["aicassets_archive"])
    aicanvas_p = Path(bundle["aicanvas_archive"])
    assert aicassets_p.is_file() and aicanvas_p.is_file()

    with tarfile.open(aicassets_p, "r:gz") as tar:
        names = tar.getnames()
        assert "manifest.json" in names
        doc = json.loads(tar.extractfile("manifest.json").read().decode("utf-8"))  # type: ignore[union-attr]
        assert doc["format"] == "ai-canvas-creative-assets"
        assert doc["version"] == 1
        for asset in doc["assets"]:
            allowed = set(_AIC_BASE_KEYS) | set(
                _AIC_CHAR_KEYS if asset["kind"] == "character" else (_AIC_SCENE_KEYS if asset["kind"] == "scene" else _AIC_PROP_KEYS)
            )
            assert set(asset.keys()) <= allowed

    with tarfile.open(aicanvas_p, "r:gz") as tar:
        names = set(tar.getnames())
        assert {"manifest.json", "project.json", "contents.json", "exchange.json", "canvases.json", "episodes.json", "assets/manuscripts/原文.txt"} <= names
        p_manifest = json.loads(tar.extractfile("manifest.json").read().decode("utf-8"))  # type: ignore[union-attr]
        p_root = json.loads(tar.extractfile("project.json").read().decode("utf-8"))  # type: ignore[union-attr]
        p_eps = json.loads(tar.extractfile("episodes.json").read().decode("utf-8"))  # type: ignore[union-attr]
        assert p_manifest["formatVersion"] == 4
        assert p_manifest["projectId"] == p_root["id"]
        assert p_manifest["episodeCount"] == len(p_eps)
        assert bundle["episode_count"] == 1
        ep = next(entry for entry in p_eps if entry.get("displayNo") == 1)
        canvases = json.load(tar.extractfile("canvases.json"))
        ep_canvas_nodes = next(c["nodes"] for c in canvases if c["id"] == ep["canvasId"])
        node_types = {n["type"] for n in ep_canvas_nodes}
        assert {"source-text", "ai-shotlist", "ai-video", "ai-audio"} <= node_types


def test_express_pivot_and_export_end_to_end_mocked(tmp_path: Path) -> None:
    proj_dir = init_project_dir("mock_book", projects_root=tmp_path)
    fake = FakeLLMClient(log_dir=proj_dir / "logs")

    exp_res = run_express_flow(fake, proj_dir, raw_idea="凶宅试睡员听老家具吐槽", num_chapters=1)
    assert exp_res["mode"] == "express_intent_compiled"
    assert (proj_dir / "chapters" / "ch_001.md").exists()
    assert (proj_dir / "manuscripts" / "原文.txt").exists()

    piv_res = run_rolling_batch(fake, proj_dir, mode="pivot", num_new_chapters=1, user_brief="加入二手贩子搭档")
    assert piv_res["intent_compile_used"] is True
    assert (proj_dir / "chapters" / "ch_002.md").exists()
    assert (proj_dir / "manuscripts" / "全本_第1至2章.txt").exists()

    bundle = export_ai_canvas_bundle(proj_dir)
    manifest = json.loads(Path(bundle["manifest_path"]).read_text(encoding="utf-8"))
    assert manifest["chapter_count"] == 2
    assert manifest["episode_count"] == 2
    assert manifest["schema_version"] == "ai-canvas-bridge/2.0"
    assert len(manifest["bgm_directions"]) == 2


def test_cli_schema_drama_dry_run_and_status_json(tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    rc = cli_main(["--json", "schema", "drama"])
    assert rc == 0
    out = json.loads(capsys.readouterr().out)
    assert out["ok"] is True
    assert out["command"] == "drama"

    rc_dry = cli_main(["--json", "--projects-dir", str(tmp_path), "express", "demo_book", "--idea", "测试脑洞", "--dry-run"])
    assert rc_dry == 0
    dry_out = json.loads(capsys.readouterr().out)
    assert dry_out["dry_run"] is True
    assert dry_out["project"] == "demo_book"

    proj_dir = init_project_dir("demo_status", projects_root=tmp_path)
    atomic_write_json(proj_dir / "story_bible.json", {"series_title": "演示书", "chapters_plan": [{"chapter_num": 1, "title": "开篇"}]})
    atomic_write_text(proj_dir / "chapters" / "ch_001.md", "陆拾摸了摸口袋，只剩四十七块八。\n")
    rebuild_manuscripts(proj_dir)

    rc_drm = cli_main(["drama", "demo_status", "--offline", "--projects-dir", str(tmp_path), "--json"])
    assert rc_drm == 0
    drm_out = json.loads(capsys.readouterr().out)
    assert drm_out["ok"] is True
    assert Path(drm_out["aicanvas_archive"]).exists()
    assert Path(drm_out["aicassets_archive"]).exists()

    rc_st = cli_main(["--json", "--projects-dir", str(tmp_path), "status", "demo_status", "--fields", "series_title,chapter_count"])
    assert rc_st == 0
    st_out = json.loads(capsys.readouterr().out)
    assert st_out == {"ok": True, "series_title": "演示书", "chapter_count": 1}

    rc_bad = cli_main(["--json", "--projects-dir", str(tmp_path), "status", "../escape"])
    assert rc_bad == 2
    bad_out = json.loads(capsys.readouterr().out)
    assert bad_out["ok"] is False
    assert bad_out["error"]["code"] == "INVALID_INPUT"
