"""Unit and mocked integration tests for NovelWriter v3.1 Writing Engine & 2x2 Premise Studio."""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any

import pytest

from novel_writer.auditor import (
    filter_self_contradictory_bugs,
    normalize_cn_quotes,
    scan_readability,
    surgical_polish_v31,
)
from novel_writer.cli import main as cli_main
from novel_writer.llm import extract_json_payload
from novel_writer.premise_studio import check_reference_familiarity, route_premise_2d, run_premise_studio_session
from novel_writer.storage import init_project_dir
from novel_writer.writing_rules import (
    build_tone_and_payoff_contract,
    check_slot_quality_warnings,
    get_engine_playbook,
    get_opening_curve,
    infer_engine_dna,
    infer_opening_curve,
    resolve_seed_domain,
    sanitize_bible_spoilers,
)
from novel_writer.rewriter import (
    backup_chapter_snapshot,
    list_chapter_revisions,
    restore_chapter_revision,
)
from novel_writer.studio import build_lean_prose_sys, rank_candidate_v31


class MockV31Client:
    def __init__(self, decision_preset: dict[str, Any] | None = None):
        self.decision_preset = decision_preset or {}
        self.calls: list[tuple[str, str]] = []

    def decide(self, step: str, context_text: str, questions: dict[str, dict[str, Any]]) -> dict[str, Any]:
        self.calls.append(("decide", step))
        if step in self.decision_preset:
            return {"provider": "mock", "model": "mock-dec", "answers": self.decision_preset[step]}
        answers: dict[str, Any] = {}
        for k, q in questions.items():
            if q["type"] == "score":
                answers[k] = {"score": self.decision_preset.get(k, 0.5)}
            elif q["type"] == "noul":
                answers[k] = {"noul": self.decision_preset.get(k, 0.2)}
            else:
                answers[k] = {"choice": self.decision_preset.get(k, "unknown_or_ambiguous")}
        return {"provider": "mock", "model": "mock-dec", "answers": answers}

    def call_json(self, slot: str, step: str, system_prompt: str, user_prompt: str, **kwargs: Any) -> Any:
        self.calls.append((slot, step))
        if step.startswith("ref_dna_"):
            return {
                "ref_title": "哈利波特",
                "confirm_one_liner": "平凡少年闯入秘境学院并肩破局",
                "extracted_dna": ["平凡与隐藏天赋反差", "铁三角互补友情", "单元悬念递进"],
                "anti_copy_guard": "禁用霍格沃茨与魔杖专名",
            }
        return {
            "detected_emotional_core": "小人物借规则反杀",
            "friendly_opening_note": "已为你定制三档不撞车方案",
            "cards": [
                {
                    "tier": "A_STEADY",
                    "tier_label": "稳健精修",
                    "recommended": False,
                    "working_title": "修伞摊",
                    "engine_dna": "SLICE_COMEDY_RULE",
                    "one_line_irony": "给鬼修伞挡眼泪",
                    "protagonist_job_and_plight": "城中村修伞匠",
                    "rule_teeth_and_loophole": "收现金折寿，旧伞骨免除",
                    "iceberg_secret_do_not_dump_early": "伞谱末页封着身世",
                    "opening_150_scene_slice": "陆拾叁蹲在桥洞底下捋第三根伞骨，水珠是咸的。",
                    "future_3_distinct_cases": ["婚纱伞", "共享雨伞", "拆迁通知"],
                },
                {
                    "tier": "B_GOLDEN_MUTATION",
                    "tier_label": "黄金异化",
                    "recommended": True,
                    "working_title": "凶宅估价员",
                    "engine_dna": "SPECTACLE_ACTION",
                    "one_line_irony": "红线外给遗物开票",
                    "protagonist_job_and_plight": "法拍清场估价员",
                    "rule_teeth_and_loophole": "越线成遗物",
                    "iceberg_secret_do_not_dump_early": "父亲字迹",
                    "opening_150_scene_slice": "秦落锤推开防盗门，地板红线亮起。",
                    "future_3_distinct_cases": ["钢琴", "双面签收", "自己的房间"],
                },
                {
                    "tier": "C_BREAKTHROUGH",
                    "tier_label": "脑洞破圈",
                    "recommended": False,
                    "working_title": "真话维修工",
                    "engine_dna": "SLICE_COMEDY_RULE",
                    "one_line_irony": "修好鬼水管爆真话",
                    "protagonist_job_and_plight": "夜班物业电工",
                    "rule_teeth_and_loophole": "没人听见就挂账",
                    "iceberg_secret_do_not_dump_early": "地下配电柜",
                    "opening_150_scene_slice": "郝建拧紧水龙头，大喊出了暗恋对象。",
                    "future_3_distinct_cases": ["十四层", "业主大会", "静音模式"],
                },
            ],
        }

    def call_text(self, slot: str, step: str, system_prompt: str, user_prompt: str, **kwargs: Any) -> str:
        self.calls.append((slot, step))
        return "“修干净了。”陆执契把账本揣进怀里，转身走出巷口。" * 85


def test_relay_multi_chunk_string_list_unwrapping() -> None:
    chunks = ['{"series_title": "万器', '诡驿", "chapters_plan": [{"chapter_num": 1}]}']
    parsed = extract_json_payload(json.dumps(chunks, ensure_ascii=False))
    assert parsed["series_title"] == "万器诡驿"
    assert parsed["chapters_plan"][0]["chapter_num"] == 1


def test_spoiler_sanitizer_filters_long_sentences_and_active_characters() -> None:
    bible = {
        "characters": [
            {"name": "陆执契", "first_appear_ch": 1},
            {"name": "温时晷", "aliases": ["老温"], "first_appear_ch": 3},
            {"name": "幕后仙帝", "first_appear_ch": 9},
        ],
        "forbidden_premature_spoilers": [
            "温时晷",
            "老温",
            "幕后仙帝",
            "购天一道",
            "这是一整句超过十个字的大后期剧情描述不能当字面禁词",
            "单",
        ],
        "ch1_opening_forbidden_terms": ["陆执契", "温时晷", "天道账本"],
    }
    cleaned = sanitize_bible_spoilers(bible, max_chapter_in_batch=3)
    assert "温时晷" not in cleaned["forbidden_premature_spoilers"]
    assert "老温" not in cleaned["forbidden_premature_spoilers"]
    assert "幕后仙帝" in cleaned["forbidden_premature_spoilers"]
    assert "购天一道" in cleaned["forbidden_premature_spoilers"]
    assert all(2 <= len(x) <= 10 for x in cleaned["forbidden_premature_spoilers"])
    # 第1章禁抛词剔除第1章主角，但保留第3章才登场的角色名或后期术语
    assert "陆执契" not in cleaned["ch1_opening_forbidden_terms"]
    assert "天道账本" in cleaned["ch1_opening_forbidden_terms"]


def test_v31_linter_catches_micro_action_tics_announcer_and_negation_pivots() -> None:
    raw = normalize_cn_quotes(
        '"先别动。"\n\n'
        "裁云娘。\n\n"
        "青铜小兽。\n\n"
        "这不是普通的风，而是带着铁锈味的煞气。那不是雨声——是无数指甲挠门的声音。\n\n"
        "他指甲死死掐进掌心，胃里一阵干呕泛起酸水；下一秒他又把指甲抠着桌面，再次干呕起来。\n\n"
        "心里：这单肯定亏本。嘴上：加钱就行。\n心里：赶紧跑路。嘴上：您慢走。"
    )
    assert "“先别动。”" in raw
    scan = scan_readability(raw)
    assert scan["announcer_line_count"] == 2
    assert len(scan["negation_pivot_excess"]) >= 1
    assert scan["mind_mouth_tic_count"] == 2
    assert scan["action_tic_excess"]["nail_finger_tic"] == 2
    assert scan["action_tic_excess"]["stomach_misery_tic"] >= 2
    assert scan["all_clean"] is False

    client = MockV31Client()
    polished, new_scan = surgical_polish_v31(
        client,
        "fix_ch01",
        raw,
        scan,
        {"high_bugs": [{"severity": "high", "category": "姓名漏引入", "quote_or_loc": "直呼全名", "fix_suggestion": "补工牌"}]},
        {},
        is_chapter_1=True,
    )
    assert new_scan["all_clean"] is True
    assert ("prose", "fix_ch01") in client.calls
    assert "修干净了" in polished


def test_premise_studio_reference_gate_2d_quadrants_and_seed_refresh(tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    obscure_client = MockV31Client({"truly_well_known_ip": "unknown_or_ambiguous"})
    r_obs = check_reference_familiarity(obscure_client, "最强武者")
    assert r_obs["known"] is False
    assert len(r_obs["suggested_flavor_menu"]) >= 7

    famous_client = MockV31Client({"truly_well_known_ip": "well_known_canonical"})
    r_fam = check_reference_familiarity(famous_client, "哈利波特")
    assert r_fam["known"] is True
    assert len(r_fam["extracted_dna"]) == 3

    q2_client = MockV31Client({"completeness": 1.9, "cliche_mass_market_prob": 0.96, "distinctive_spark_score": 0.2})
    assert route_premise_2d(q2_client, "u2", "废脉退婚戒指老爷爷")["quadrant"] == "Q2_CLICHE_MUTATE"

    q4_client = MockV31Client({"completeness": 2.6, "cliche_mass_market_prob": 0.02, "distinctive_spark_score": 2.7})
    assert route_premise_2d(q4_client, "u4", "高原创长设定")["quadrant"] == "Q4_PRESERVE_ORIGINAL"

    proj_dir = init_project_dir("premise_demo", projects_root=tmp_path)
    s1 = run_premise_studio_session(q2_client, proj_dir, "废脉退婚修仙", domain_or_genre="xianxia")
    assert s1["status"] == "CARDS_READY"
    first_jobs = set(s1["cards_pack"]["sampled_jobs"])

    s2 = run_premise_studio_session(
        q2_client,
        proj_dir,
        "",
        domain_or_genre="xianxia",
        refresh_cards=True,
        refresh_feedback="上一批太沉重，想要更轻喜搞笑",
    )
    second_jobs = set(s2["cards_pack"]["sampled_jobs"])
    # 换一批传入空 raw_input 应自动继承上次原稿并保存新调整意见，同时与第 1 批种子完全不重叠
    assert "废脉退婚修仙" in s2["raw_input"]
    assert s2["last_refresh_feedback"] == "上一批太沉重，想要更轻喜搞笑"
    assert first_jobs.isdisjoint(second_jobs)

    assert check_slot_quality_warnings("google:gemini-2.5-pro", "openai:gpt-4.1") == []
    warnings = check_slot_quality_warnings("google:gemini-2.5-flash", "openai:gpt-4o-mini")
    assert len(warnings) == 2 and "REASONING" in warnings[0] and "PROSE" in warnings[1]

    rc = cli_main(["--json", "--projects-dir", str(tmp_path), "premise", "cli_prem", "--flavors", "rule_bug_underdog", "--dry-run"])
    assert rc == 0
    out = json.loads(capsys.readouterr().out)
    assert out["ok"] is True and out["action"] == "premise"


def test_domain_routing_campus_vs_scifi_tone_contract_and_zero_bug_rank() -> None:
    dom_campus, bank_campus = resolve_seed_domain("urban_folklore", "校园异能，大二男主惩戒恶霸，帮校花和警花")
    assert dom_campus == "modern_urban_campus"
    assert "废土机甲" in bank_campus["cliche_blacklist"]

    dom_scifi, _ = resolve_seed_domain("auto", "废土机甲深空异世界求生")
    assert dom_scifi == "scifi_fantasy"

    contract = build_tone_and_payoff_contract(["misunderstanding_comedy"], "扮猪吃老虎")
    assert "永久致残" in contract and "第 1～2 章必须完整兑现" in contract and "1～2 个场景地点" in contract

    clean_rank = rank_candidate_v31(
        {"living_voice_and_immersion": 2.4, "unpredictability_and_logic": 2.3, "page_turner_hook_pull": 2.4, "formulaic_or_loredump_risk": 0.1, "verdict": "pass"},
        {"error_weight": 0.0},
        {"has_high_bugs": False, "high_bugs": []},
    )
    buggy_rank = rank_candidate_v31(
        {"living_voice_and_immersion": 2.9, "unpredictability_and_logic": 2.9, "page_turner_hook_pull": 2.9, "formulaic_or_loredump_risk": 0.02, "verdict": "pass"},
        {"error_weight": 0.0},
        {"has_high_bugs": True, "high_bugs": [{"severity": "high"}]},
    )
    assert clean_rank > buggy_rank


def test_rewriter_snapshot_backup_restore_and_cli_dry_run(tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    proj = init_project_dir("rw_demo", projects_root=tmp_path)
    ch1 = proj / "chapters" / "ch_001.md"
    ch1.write_text("第一版正文内容测试\n", encoding="utf-8")

    snap = backup_chapter_snapshot(proj, 1)
    assert snap is not None and snap.startswith("ch_001_") and snap.endswith(".md")
    revs = list_chapter_revisions(proj, 1)
    assert len(revs) == 1 and revs[0]["file_name"] == snap

    ch1.write_text("第二版重写正文\n", encoding="utf-8")
    with pytest.raises(ValueError):
        restore_chapter_revision(proj, 1, "../ch_001.md")

    restore_chapter_revision(proj, 1, snap)
    assert "第一版正文内容测试" in ch1.read_text(encoding="utf-8")

    rc = cli_main(["--json", "--projects-dir", str(tmp_path), "rewrite", "rw_demo", "--chapter", "1", "--cascade", "--dry-run"])
    assert rc == 0
    out = json.loads(capsys.readouterr().out)
    assert out["ok"] is True and out["action"] == "rewrite" and out["cascade"] is True


def test_v32_dual_axis_routing_announcer_narrowing_and_flash_filter() -> None:
    # 1. 双维分流：校园说真话异能 → COMEDY_MISUNDERSTANDING_GROWTH × NOVICE_AWAKENING_GROWTH
    idea_truth = "大二校园异能，说真话武器，初阶1级笨拙觉醒升级，错位迪化"
    dna_truth = infer_engine_dna(idea_truth, flavor_ids=["misunderstanding_comedy"])
    assert dna_truth == "COMEDY_MISUNDERSTANDING_GROWTH"
    assert infer_opening_curve(idea_truth, flavor_ids=["misunderstanding_comedy"], engine_dna=dna_truth) == "NOVICE_AWAKENING_GROWTH"

    # 2. 跨题材分流：规则怪谈悬疑（即使含否定词“严禁轻喜/严禁觉醒”）也绝不误路由到轻喜初阶曲线
    idea_horror = "深夜冷库守夜人遭遇规则怪谈，监控跳帧与多出的一双鞋，悬疑推演，严禁轻喜穷鬼腔，严禁超能力觉醒"
    dna_horror = infer_engine_dna(idea_horror)
    assert dna_horror == "MYSTERY_RULE_HORROR"
    assert infer_opening_curve(idea_horror, engine_dna=dna_horror) == "VETERAN_DIRECT_ACTION"
    assert infer_opening_curve({"engine_dna": "MYSTERY_RULE_HORROR", "opening_curve": "UNKNOWN_CUSTOM", "genre_and_tone": "严禁轻喜", "core_ability_and_upgrade_anchor": "严禁觉醒"}) == "VETERAN_DIRECT_ACTION"

    # 3. 报幕段正则收窄：放行正常短促动作句，保留拦截纯名词报幕段
    prose = "信封动了。\n\n她没有笑。\n\n教室门关上了。\n\n裁云娘。\n\n青铜小兽。"
    scan = scan_readability(prose)
    assert scan["announcer_lines"] == ["裁云娘。", "青铜小兽。"]
    assert scan["announcer_line_count"] == 2

    # 4. Flash 自相矛盾误报过滤
    filtered = filter_self_contradictory_bugs(
        [
            {"severity": "high", "fix_suggestion": "此条不构成bug，应删除此条误报"},
            {"severity": "high", "fix_suggestion": "修正未验收试睡费误算进余额"},
        ]
    )
    assert len(filtered) == 1 and "试睡费" in filtered[0]["fix_suggestion"]

    # 5. 精简主笔提示词减负验证 + rule_assertions 注入
    bible = {
        "genre_and_tone": "校园轻喜异能",
        "narrative_voice_guide": "鲜活普通大学生视角",
        "rule_assertions": ["仅皮肤直接接触发声，离手即静音"],
        "forbidden_premature_spoilers": [],
        "ch1_opening_forbidden_terms": [],
    }
    sys_p = build_lean_prose_sys(bible, get_engine_playbook(dna_truth), get_opening_curve("NOVICE_AWAKENING_GROWTH"))
    assert "仅皮肤直接接触发声" in sys_p
    assert len(sys_p) < 1100
