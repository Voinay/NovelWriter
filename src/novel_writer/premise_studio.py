"""
premise_studio.py
普通人 2×2 设定工坊（Premise Studio）：
1. 零压力三合一入口：去书名化「爽感配方菜单」+ 零幻觉对标熟知度自检 + 自由脑洞/长原稿；
2. Decision 二维诊断路由（完整度 × 俗套度 × 独创火花）自动分流四象限；
3. 反模式坍塌「共享跨界种子池 + 四齿轮 3 档设定卡」（支持“换一批”自动排除上一批已用种子，支持跨卡混搭）；
4. 选卡后 1 步静默「红队 5 毒刺逻辑排雷」，将漏洞补丁与前置契诃夫伏笔直通 v3.1 Story Bible。
"""

from __future__ import annotations

import json
import random
from pathlib import Path
from typing import Any

from novel_writer.llm import LLMClient
from novel_writer.storage import atomic_write_json, atomic_write_text, read_json
from novel_writer.writing_rules import build_tone_and_payoff_contract, get_flavor_menu, resolve_seed_domain


def check_reference_familiarity(client: LLMClient, ref_title: str) -> dict[str, Any]:
    """零幻觉对标作品熟知度自检：知名大 IP 抽底层爽感基因，冷门/重名短剧坦诚拒绝瞎编。"""
    clean_ref = ref_title.strip().strip("《》")
    dec_q = {
        "truly_well_known_ip": {
            "type": "choice",
            "instructions": (
                f"用户提到想对标作品《{clean_ref}》。请极度诚实地判断：这部作品是否是广为人知、有唯一公认原作剧情与核心设定的知名经典/现象级作品（如《哈利波特》《变形金刚》《盗墓笔记》《诡秘之主》《凡人修仙传》）？"
                "如果是网文/短剧里重名泛滥、冷门、新出或你无法100%确认唯一剧情的作品（如《最强武者》《巷口杂货铺》），必须选 `unknown_or_ambiguous`，严禁幻觉瞎编！"
            ),
            "criteria": {
                "well_known_canonical": "广为人知且剧情唯一明确，可准确拆解其核心爽感基因",
                "unknown_or_ambiguous": "冷门、近期新剧、泛称重名或无法确证原著剧情，必须向用户坦白并请其补充简介/喜欢的桥段",
            },
        }
    }
    try:
        dec = client.decide(f"ref_check_{clean_ref[:12]}", f"待对标作品名：《{clean_ref}》", dec_q)
        choice = str(((dec.get("answers") or {}).get("truly_well_known_ip") or {}).get("choice", "unknown_or_ambiguous"))
    except Exception:
        choice = "unknown_or_ambiguous"

    if choice != "well_known_canonical":
        return {
            "ref_title": clean_ref,
            "known": False,
            "honest_reply": (
                f"我这边没有读过《{clean_ref}》的原著（或该片名/书名存在多个不同版本），为了不瞎编跑偏，"
                "你可以把它的 100～300 字简介贴进来，或者用大白话告诉我它最让你上头的 1～2 个桥段；"
                "也可以直接从下面的「爽感配方标签」里点 1～2 个你最爱的味道！"
            ),
            "suggested_flavor_menu": get_flavor_menu(),
        }

    sys_p = (
        "请只提取该知名作品最让人上头的底层叙事与情绪爽感基因（严禁照搬其专有名词/角色名/学校名），"
        '输出 JSON Object：{"ref_title": str, "confirm_one_liner": str, "extracted_dna": [str, str, str], "anti_copy_guard": str}'
    )
    dna = client.call_json("fast", f"ref_dna_{clean_ref[:12]}", sys_p, f"作品：《{clean_ref}》", max_tokens=800)
    return {"ref_title": clean_ref, "known": True, **(dna if isinstance(dna, dict) else {})}


def route_premise_2d(client: LLMClient, tag: str, raw_input: str) -> dict[str, Any]:
    """二维设定诊断路由（完整度 × 俗套度 × 独创度），分流 Q1~Q4 四象限。"""
    questions = {
        "completeness": {
            "type": "score",
            "instructions": "评估这份输入的【具象完整度】：是否已经写出鲜活主角处境、具体第1场戏画面、清晰规则案例与多章推进脉络？",
            "criteria": [
                "极简模糊想法或仅几个标签，缺少具体人物与第一场戏",
                "有初步方向或单点脑洞，但缺少具体搭档/规则边界/分章事件",
                "有较完整人物与剧情主干，局部细节可加深",
                "极其完整丰满，自带鲜活名场面、具体规则案例与长线脉络",
            ],
        },
        "cliche_mass_market_prob": {
            "type": "noul",
            "instructions": (
                "这份设定是否高度落入网文大基数平庸套路（例如：废脉退婚+戒指老爷爷+炼气筑基境界表、无脑签到系统、冷酷龙傲天装逼、缺乏独特反差机制或生活质感）？"
                "注意：哪怕写了几百上千字，只要全是烂大街模板和境界堆砌，此风险也应极高！若设定自带独特反差规则与鲜活烟火细节，此风险应极低。"
            ),
        },
        "distinctive_spark_score": {
            "type": "score",
            "instructions": "这份输入里是否已经存在让人眼前一亮的【独创反差机制或记忆点场景】？",
            "criteria": [
                "纯大基数常见套路或空泛题材词，无独特记忆点",
                "略有小亮点但整体仍偏常规",
                "有清晰好玩的核心反差机制或高辨识度切入点",
                "极具辨识度的爆款级原创戏核（如独特的跨界交易规则、极具烟火气的奇绝反差）",
            ],
        },
    }
    try:
        res = client.decide(f"premise_2d_{tag}", raw_input, questions)
        ans = res.get("answers") or {}
        comp = round(float((ans.get("completeness") or {}).get("score", 0)), 3)
        cliche = round(float((ans.get("cliche_mass_market_prob") or {}).get("noul", 0.5)), 3)
        spark = round(float((ans.get("distinctive_spark_score") or {}).get("score", 0)), 3)
        degraded = False
    except Exception:
        n_chars = len(raw_input.strip())
        comp = 2.3 if n_chars >= 900 else (1.6 if n_chars >= 260 else 0.6)
        cliche = 0.65 if any(w in raw_input for w in ("退婚", "废脉", "签到系统", "龙傲天")) else 0.25
        spark = 2.2 if n_chars >= 900 and cliche < 0.35 else 1.2
        degraded = True

    if comp >= 2.1 and cliche < 0.30 and spark >= 2.0:
        quadrant = "Q4_PRESERVE_ORIGINAL"
    elif comp >= 1.5 and (cliche >= 0.45 or spark < 1.6):
        quadrant = "Q2_CLICHE_MUTATE"
    elif comp < 1.5 and spark >= 1.8 and cliche < 0.35:
        quadrant = "Q3_SHARP_SPARK_EXPAND"
    else:
        quadrant = "Q1_VAGUE_GENERATE"

    return {
        "degraded": degraded,
        "completeness": comp,
        "cliche_mass_market_prob": cliche,
        "distinctive_spark_score": spark,
        "quadrant": quadrant,
    }


def _sample_fresh_seeds(pool: list[str], excluded: set[str], count: int, rng: random.Random) -> list[str]:
    avail = [x for x in pool if x not in excluded]
    if len(avail) < count:
        avail = list(pool)
    return rng.sample(avail, min(count, len(avail)))


def generate_3tier_premise_cards(
    client: LLMClient,
    tag: str,
    raw_input: str,
    domain_or_genre: str,
    route_info: dict[str, Any],
    flavor_ids: list[str] | None = None,
    excluded_jobs: list[str] | None = None,
    excluded_teeth: list[str] | None = None,
    seed_offset: int = 0,
    prev_card_summaries: list[str] | None = None,
    refresh_feedback: str = "",
) -> dict[str, Any]:
    """生成 A（原味精修）/ B（黄金异化·主推）/ C（脑洞破圈）3 档 10 秒直觉验货设定卡。"""
    domain_key, bank = resolve_seed_domain(domain_or_genre, raw_input)
    rng = random.Random(42 + seed_offset)
    jobs = _sample_fresh_seeds(bank["jobs"], set(excluded_jobs or []), 4, rng)
    teeth = _sample_fresh_seeds(bank["rule_teeth"], set(excluded_teeth or []), 4, rng)
    while len(jobs) < 4:
        jobs.append(bank["jobs"][len(jobs) % len(bank["jobs"])])
    while len(teeth) < 4:
        teeth.append(bank["rule_teeth"][len(teeth) % len(bank["rule_teeth"])])

    flavor_map = {f["id"]: f["label"] for f in get_flavor_menu()}
    picked_flavors = [flavor_map.get(fid, fid) for fid in (flavor_ids or []) if fid]
    flavor_note = f"\n【用户点选的爽感配方标签】：{' + '.join(picked_flavors)}" if picked_flavors else ""
    tone_contract = build_tone_and_payoff_contract(flavor_ids, raw_input)

    quadrant = route_info.get("quadrant", "Q1_VAGUE_GENERATE")
    quadrant_hint = {
        "Q1_VAGUE_GENERATE": "用户给的是极泛方向/爽感标签，请用完全不同的机制造出 3 个风格梯度鲜明的爆款候选！",
        "Q2_CLICHE_MUTATE": (
            "用户给了一份偏传统大基数套路的设定（如传统修仙废脉退婚）。**绝不贬低否定用户的爽感偏好！**"
            "请先精准提炼用户真正想看的【情感爽感母核】，然后：卡A做100%原味防踩坑精修（不改核心元素但去百科腔、加智商博弈）；"
            "卡B做【80%保核 + 20%黄金异化】（保留用户爱看的关系与打脸爽感，只把核心外挂/身份拧出奇绝职业与规则牙齿）；"
            "卡C做【底层世界观高概念颠覆】。"
        ),
        "Q3_SHARP_SPARK_EXPAND": "用户给了一句很亮眼的核心脑洞，3张卡全部100%锁死该脑洞核心，但在切入风味（轻喜/悬疑/暗黑规则博弈）上拉开明显差异。",
    }.get(quadrant, "")

    sys_p = (
        "你是身兼起点/番茄白金总编与顶级剧集策划的「高概念设定工坊总监」。\n"
        f"当前路由象限：{quadrant}\n{quadrant_hint}\n{tone_contract}\n\n"
        "【每张设定卡必须咬死「四齿轮模型」】：\n"
        "1. 齿轮①（贴合身份的日常指纹）：主角必须有接地气、贴合用户设定身份（如学生就写校内/周边日常兼职）的操作细节，绝不硬焊违和职业；\n"
        "2. 齿轮②（带牙齿+死角的规则）：奇绝规则 + 战术型/可逆/带反差的硬限制 + 能靠脑子卡的死角；\n"
        "3. 齿轮③（不断粮发动机）：能轻松衍生出 30+ 个不重样单元/副本；\n"
        "4. 齿轮④（冰山大盲盒）：前 3 章绝不说破、只靠物件露出一角的底层悬念。\n\n"
        "【反模式坍塌与本土化兼容指令】：\n"
        f"- 严禁使用本领域高频撞车黑名单元素：{json.dumps(bank['cliche_blacklist'], ensure_ascii=False)}\n"
        f"- 参考种子（卡B）：职业=[{jobs[0]} / {jobs[1]}]，规则牙齿=[{teeth[0]} / {teeth[1]}]\n"
        f"- 参考种子（卡C）：职业=[{jobs[2]} / {jobs[3]}]，规则牙齿=[{teeth[2]} / {teeth[3]}]\n"
        "- **种子本土化兼容铁律**：若种子职业与用户明确指定的身份/场景冲突（如大学生/校园），必须将其自然改造成贴合该身份的校内/周边日常兼职，严禁把殡仪馆/星港等违和职业硬焊到大学生身上！\n"
        "- 每张卡的 `opening_150_scene_slice` **必须直接发生在第 1 章主冲突现场**（150~200 字极具活人味、零AI套话、一秒进戏，严禁拍 MV 式校外无关过场）。\n\n"
        "严格输出单个 JSON Object：\n"
        "{\n"
        '  "detected_emotional_core": str,\n'
        '  "friendly_opening_note": str,\n'
        '  "cards": [\n'
        "    {\n"
        '      "tier": "A_STEADY" | "B_GOLDEN_MUTATION" | "C_BREAKTHROUGH",\n'
        '      "tier_label": str,\n'
        '      "recommended": bool,\n'
        '      "working_title": str,\n'
        '      "engine_dna": "COMEDY_MISUNDERSTANDING_GROWTH" | "SLICE_COMEDY_RULE" | "SPECTACLE_ACTION" | "MYSTERY_RULE_HORROR" | "EMOTION_COUNTERATTACK",\n'
        '      "one_line_irony": str,\n'
        '      "protagonist_job_and_plight": str,\n'
        '      "rule_teeth_and_loophole": str,\n'
        '      "iceberg_secret_do_not_dump_early": str,\n'
        '      "opening_150_scene_slice": str,\n'
        '      "future_3_distinct_cases": [str, str, str]\n'
        "    }\n"
        "  ]\n"
        "}"
    )
    prev_block = (
        "\n\n【上一批已看过但想换掉的方案（严禁重复相同职业/机制/书名）】：\n" + "\n".join(prev_card_summaries)
        if prev_card_summaries
        else ""
    )
    fb_block = (
        f"\n\n【创作者对下一批的明确调整意见（务必重点响应）】：\n{refresh_feedback.strip()}"
        if refresh_feedback.strip()
        else ""
    )
    user_p = (
        f"【用户原始输入】：\n{raw_input}{flavor_note}{prev_block}{fb_block}\n\n"
        "请生成 3 张全新且梯度分明、10 秒可直觉验货的高概念设定卡 JSON Object："
    )
    try:
        res = client.call_json("reasoning", f"premise_cards_{tag}", sys_p, user_p, max_tokens=5500)
    except Exception:
        res = None
    if not (isinstance(res, dict) and res.get("cards")):
        res = client.call_json("prose", f"premise_cards_fix_{tag}", sys_p, user_p, max_tokens=5500)

    out = dict(res) if isinstance(res, dict) else {"cards": []}
    out["domain"] = domain_key
    out["sampled_jobs"] = jobs
    out["sampled_rule_teeth"] = teeth
    return out


def run_logic_red_team(
    client: LLMClient,
    tag: str,
    selected_card: dict[str, Any],
    raw_input: str,
    flavor_ids: list[str] | None = None,
) -> dict[str, Any]:
    """后台静默「红队杠精 5 毒刺排雷」：将逻辑漏洞修补成带感灰产、规则限制与前置契诃夫伏笔（严守口味防虐主合同）。"""
    tone_contract = build_tone_and_payoff_contract(flavor_ids, raw_input)
    sys_p = (
        "你是极其毒舌但专业的「故事逻辑红队审计官（Logic Red-Team）」。\n"
        f"{tone_contract}\n\n"
        "创作者选定了下面这张高概念设定卡，请你在严格守护核心爽感与用户口味的前提下，找出最容易写崩的 **5 个致命逻辑漏洞**，"
        "并直接把每个漏洞修补成**更带感的世界观生态、战术级可逆规则限制、反派智商动机或前置伏笔**：\n"
        "1. 暴富/躺赢漏洞（主角为什么不能直接靠这规则无脑发财躺平？）\n"
        "2. 战力/规则通胀漏洞（第 10 章如何防止一招鲜吃遍天或战力崩坏？）\n"
        "3. 反派智商与黑市生态（如果反派/势力不傻，为什么不直接拍死主角？别人会怎么钻这套规则的空子？）\n"
        "4. 契诃夫前置埋线（前 3 章高潮要用到的核心规则/道具，必须提前在哪个不起眼的日常细节里先自然演过一次，绝不事后断言？）\n"
        "5. 冰山吝啬红线（哪些大设定前 3 章严禁用遗书/长对白直接倒给读者，必须只露物件碎片？）\n\n"
        "严格输出单个 JSON Object：\n"
        "{\n"
        '  "logic_patches": [{"attack_type": str, "sharp_question": str, "dramatic_patch": str}],\n'
        '  "mandatory_chekhov_setups": [str, str, str],\n'
        '  "world_gray_market_hook": str,\n'
        '  "information_withhold_lock": [str, str]\n'
        "}"
    )
    user_p = f"【用户原始输入】：{raw_input}\n\n【选定的高概念设定卡】：\n{json.dumps(selected_card, ensure_ascii=False, indent=2)}"
    try:
        res = client.call_json("reasoning", f"redteam_{tag}", sys_p, user_p, max_tokens=2800)
    except Exception:
        res = None
    if not (isinstance(res, dict) and res.get("logic_patches")):
        res = client.call_json("prose", f"redteam_fix_{tag}", sys_p, user_p, max_tokens=2800)
    return res if isinstance(res, dict) else {"logic_patches": [], "mandatory_chekhov_setups": [], "information_withhold_lock": []}


def run_premise_studio_session(
    client: LLMClient,
    proj_dir: Path,
    raw_input: str,
    domain_or_genre: str = "modern_folklore",
    flavor_ids: list[str] | None = None,
    ref_title: str = "",
    refresh_cards: bool = False,
    refresh_feedback: str = "",
) -> dict[str, Any]:
    """执行设定工坊诊断与抽卡（换一批自动继承上次输入，并吸收用户调整意见与排除已用种子）。"""
    session_path = proj_dir / "premise_session.json"
    prev = read_json(session_path) if (refresh_cards and session_path.exists()) else {}
    used_jobs = list(prev.get("used_jobs") or [])
    used_teeth = list(prev.get("used_rule_teeth") or [])
    batch_no = int(prev.get("batch_no", 0)) + 1

    base_idea = raw_input.strip() or str(prev.get("original_raw_idea") or prev.get("raw_input") or "").strip()
    eff_flavors = list(flavor_ids) if flavor_ids else list(prev.get("flavor_ids") or [])
    flavor_labels = [f["label"] for f in get_flavor_menu() if f["id"] in set(eff_flavors)]
    effective_input = base_idea
    if flavor_labels and "【点选爽感配方：" not in effective_input:
        effective_input = (
            f"爽感配方：{' + '.join(flavor_labels)}"
            if not effective_input
            else f"【点选爽感配方：{' + '.join(flavor_labels)}】\n{effective_input}"
        )

    if ref_title.strip():
        ref_check = check_reference_familiarity(client, ref_title)
        if ref_check.get("known") and "爽感基因（禁照搬专有名词）" not in effective_input:
            effective_input += f"\n\n【对标作品《{ref_check['ref_title']}》爽感基因（禁照搬专有名词）】：{ref_check.get('extracted_dna')}"
    else:
        ref_check = prev.get("reference_check")

    atomic_write_text(proj_dir / "raw_input.txt", effective_input + "\n")
    route = route_premise_2d(client, proj_dir.name, effective_input)

    if route["quadrant"] == "Q4_PRESERVE_ORIGINAL" and not refresh_cards:
        session = {
            "status": "PRESERVE_READY",
            "original_raw_idea": base_idea,
            "raw_input": effective_input,
            "flavor_ids": eff_flavors,
            "reference_check": ref_check,
            "route": route,
            "batch_no": batch_no,
            "cards_pack": None,
            "used_jobs": used_jobs,
            "used_rule_teeth": used_teeth,
        }
        atomic_write_json(session_path, session)
        return session

    prev_cards = ((prev.get("cards_pack") or {}).get("cards")) or []
    prev_summaries = [
        f"《{c.get('working_title', '')}》（{c.get('one_line_irony', '')}）"
        for c in prev_cards
        if isinstance(c, dict) and c.get("working_title")
    ]
    cards_pack = generate_3tier_premise_cards(
        client,
        f"{proj_dir.name}_b{batch_no}",
        effective_input,
        domain_or_genre,
        route,
        flavor_ids=eff_flavors,
        excluded_jobs=used_jobs,
        excluded_teeth=used_teeth,
        seed_offset=batch_no,
        prev_card_summaries=prev_summaries,
        refresh_feedback=refresh_feedback,
    )
    used_jobs.extend(x for x in (cards_pack.get("sampled_jobs") or []) if x not in used_jobs)
    used_teeth.extend(x for x in (cards_pack.get("sampled_rule_teeth") or []) if x not in used_teeth)

    session = {
        "status": "CARDS_READY",
        "original_raw_idea": base_idea,
        "raw_input": effective_input,
        "domain": cards_pack.get("domain"),
        "flavor_ids": eff_flavors,
        "reference_check": ref_check,
        "route": route,
        "batch_no": batch_no,
        "last_refresh_feedback": refresh_feedback.strip(),
        "cards_pack": cards_pack,
        "used_jobs": used_jobs,
        "used_rule_teeth": used_teeth,
    }
    atomic_write_json(session_path, session)
    return session


def build_combined_premise_brief(
    session: dict[str, Any],
    selected_tier: str,
    mix_note: str = "",
    redteam: dict[str, Any] | None = None,
) -> tuple[str, str]:
    """根据用户选定的档位（`A` / `B` / `C` / `ORIGINAL`）组装注入 `compile_pilot_bible` 的完整输入与 `engine_dna`。"""
    raw_input = str(session.get("raw_input") or "").strip()
    tier_u = selected_tier.strip().upper()
    cards = ((session.get("cards_pack") or {}).get("cards")) or []
    picked = None
    if tier_u != "ORIGINAL" and cards:
        picked = next((c for c in cards if str(c.get("tier", "")).upper().startswith(tier_u[:1])), cards[min(1, len(cards) - 1)])

    if not picked:
        brief = raw_input
        if mix_note.strip():
            brief += f"\n\n【创作者补充混搭/微调指令】：\n{mix_note.strip()}"
        return brief, ""

    parts = [
        f"【用户原始创意与爽感偏好】：\n{raw_input}",
        f"【用户拍板选定的高概念设定卡（{picked.get('tier')} · 《{picked.get('working_title')}》）】：\n{json.dumps(picked, ensure_ascii=False, indent=2)}",
    ]
    if mix_note.strip():
        parts.append(f"【创作者跨卡混搭/微调要求】：\n{mix_note.strip()}")
    if redteam:
        parts.append(f"【红队 5 毒刺排雷补丁与必埋契诃夫伏笔】：\n{json.dumps(redteam, ensure_ascii=False, indent=2)}")
    return "\n\n".join(parts), str(picked.get("engine_dna") or "")
