<div align="center">

# NovelWriter Studio

**Commercial Serial Novel Engine · 15 Categorized Skills & De-AI Loop · Multi-Character Audiobook Studio (`.mp3`) · Zero-Touch `AI-Canvas` Pre-Production Workbench**

[简体中文](./README.md) | English

[![GitHub Stars](https://img.shields.io/github/stars/Voinay/NovelWriter?style=flat&label=Star%20on%20GitHub)](https://github.com/Voinay/NovelWriter/stargazers)
[![Download](https://img.shields.io/badge/Download-Mac%20%26%20Windows%20v0.5.3-2563eb.svg)](https://github.com/Voinay/NovelWriter/releases/latest)
[![License](https://img.shields.io/badge/license-source--available-f59e0b)](./LICENSE)
[![Version](https://img.shields.io/badge/version-0.5.3-emerald.svg)](./pyproject.toml)
[![Desktop](https://img.shields.io/badge/Desktop-Tauri%202%20%2B%20Rust%20%2B%20React%2019-orange.svg)](./desktop)
[![Python](https://img.shields.io/badge/CLI-Python%203.11%2B-3776AB.svg)](./pyproject.toml)

</div>

> ⭐ **Open-Source Plan:** When this project reaches **1,000 (1k) GitHub Stars**, the project's own source code will transition to the **[MIT License](https://opensource.org/license/mit)**, permitting free use, modification, distribution, and commercial use with copyright and license notice retention. Until then, the current terms in [LICENSE](./LICENSE) apply.

---

NovelWriter is a source-available, local-first **commercial serial novel writing engine**, **multi-character audiobook studio**, and **AI video pre-production compiler**, available as both a native **Tauri 2 Desktop App** (`macOS Apple Silicon`, `macOS Intel`, `Windows MSI & EXE`) and an **Agent-First Python CLI (`nw`)**.

Built to eliminate the five classic LLM fiction failures — AI prose clichés, exposition dumps, cross-chapter continuity amnesia, repetitive chapter openings, and tedious manual setup in downstream video editors — NovelWriter follows one core engineering principle:

> **Subtract from the writer prompt. Verify downstream. Guard with zero-cost deterministic code. Export zero-touch.**

---

## Seven Flat Workspaces at a Glance

| Workspace | Role | Key Capabilities |
|---|---|---|
| **① Premise** | 2×2 Premise & Greenlight Studio | 1-sentence spark → 3 differentiated high-concept pitch cards + 5-point silent red-team logic check + Story Bible compiler |
| **② Novel** | Serial Reader, De-AI & Director Stage | Wide distraction-free reader, Decision blind-reader gate, Flash continuity audit, **0–10 AI flavor score, one-click De-AI polish & pre-publish typo/compliance check** |
| **③ Script** | Episode Scripts & Multi-Model Shotlists | Dehydrated audiovisual scripts, adaptive 15s cinematic shotlists, **native prompt outputs for Alibaba HappyWan / MiniMax H3 / Seedance 2.0 & 2.5** |
| **④ Assets** | Cast · Scenes/Props · Voices · Music Studio | 4:5 5-panel turnarounds & likeness-locked outfits, 16:9 4-view scene anchors (`parent_scene_id` continuity), **auto-deduped recurring hero props**, book-tailored narrator & voices, **cloud/local BGM & OST** |
| **⑤ Audiobook** | Multi-Character `.mp3` Audiobook Studio | Verbatim unabridged parser, 5 TTS engines (incl. local Breeze-TTS-2 / Fish Audio / Doubao), single-line reroll & 0-TTS splice, 5-mode smart Foley SFX |
| **⑥ Board** | Master Asset & Voice Production Board | 1:1 preview of the `AI-Canvas` `00` Master Setup Canvas — characters, outfits, scene/prop variants, locked voiceprints & 15s video prompts |
| **⑦ Export** | Standalone Delivery & `AI-Canvas` Sync Hub | 4 loosely-coupled delivery folders + **zero-touch `AI-Canvas` v4 direct sync** (custom app path, one-click launch, `SH01..SH06` shot groups & automatic `@drama` refs) |

---

## Highlights & Capabilities

### 1. Creator Skills Library (15 Categorized Built-Ins + Import + Distill from Novel)
- **15 Curated Built-In Skills across 5 Categories (3 per category)** with source × category filtering and grouped browsing:
  - **Structure (`structure`)**: World Rules & Consequence Chains · Character Depth & Antagonist Ladder · Goldfinger & Upgrade Cap
  - **Plot & Hooks (`plot`)**: Strong Hooks & Cliffhangers · Payoff Loop & Pacing Doctor · Twist & Suspense Evidence Chains
  - **Prose & Craft (`craft`)**: Dialogue Subtext & Voice Fingerprints · Show Emotion & Sensory Scenes · Comedy & Banter Timing
  - **De-AI & Review (`polish`)**: Deep De-AI Humanizer · Pre-Publish Proofread & Compliance · Short-Story Paywall Hooks
  - **Storyboard (`cinema`)**: Cinematic Blocking & Spatial Continuity · Fight Scene Director · Visual Storytelling Beats
- **Zero-Overhead Invariant**: Enable per project or as global new-book defaults (**0 tokens injected when disabled**). Import local Markdown/Skill directories (with `references/*.md`), or **distill custom style skills directly from your best chapters via LLM**.

### 2. Calibrated De-AI Engine & Pre-Publish Proofread Loop
- **Zero-Cost Deterministic AI Flavor Score (`0.0–10.0`)**:
  - **Strips single-line quoted dialogue before scanning narration**, preventing false positives on natural character speech;
  - Covers 7 real-corpus-calibrated high-risk prose patterns (narrative em-dash overuse, voice-contrast clichés, negation parades, reverse `is-A-not-B`, chapter-end trailer summaries, stock body-reaction clustering, report-style reasoning chains);
  - Measures **sentence-length variance**, **3–5 sentence paragraph uniformity**, and includes an **anti-telegraphic over-polish guard** so de-AI passes never chop prose into robotic fragments.
- **One-Click De-AI Humanizer (`Gentle` / `Deep`)**: Auto-backs up chapter snapshots before editing (1-click rollback anytime), protects plot beats/foreshadowing, and displays **Before → After AI flavor score diffs**.
- **Pre-Publish Proofread & Compliance Check**: Tailored for General / Tomato / Qidian / Zhihu platforms; verifies every typo exists verbatim in the chapter with **1-click inline replacement**, plus heuristic sensitive-topic/trademark/format warnings.

### 3. Dual-Axis Serial Engine & Long-Serial Continuity Guards
- **Dual-Axis Narrative Routing (`5 Engines × 4 Opening Curves`)** sharing a single source of truth ([`shared/writing_rules/`](./shared/writing_rules/)) between Python CLI and Rust Desktop.
- **Anti-Repetition Chapter Anchors**: Each chapter plan sets a distinct `chapter_entry_mode`, `pacing_mood`, and 1 memorable `signature_visual_moment`, injected cleanly without bloating writer rules.
- **Overdue Foreshadowing & Payoff-Scale Tracking**: Rolling hard-fact ledger every 3 chapters + `PROTECTED_STORY_BEATS` surgical polish; subsequent batch plans automatically surface **planted loops unresolved for ≥ 4 chapters** and escalate payoff stakes.

### 4. Cloud & Local BGM / Character-Voice OST Studio (`④ Assets · Music`)
- **Dual Creative Directions (Direction A & B)**: Pure instrumental beds, timed scene cues (`-16dB` ducking / comedic hard-mutes), and character-voice theme songs (OST) linked to locked character voiceprints.
- **Cloud + Local Providers**: Configure custom cloud endpoints (Suno `chirp-v6`, MiniMax Music `2.0 / 2.5`) alongside local engines (e.g., ACE-Step), preview adapted prompts, render tracks, and promote directly to the Audiobook BGM library.

### 5. Multi-Character Audiobook Studio (Pure `.mp3`, `⑤ Audiobook`)
- **Unabridged Verbatim Mode (Default) & 60s Teaser Mode** with narration/dialogue/inner-monologue separation and standalone onomatopoeia SFX replacement.
- **5 TTS Engines**: **Local Breeze-TTS-2** (zero cloud cost; Voice Design / `cfg_scale=1.0` zero-drift Pure Clone / gentle direction), **Fish Audio** (`$0` `s3-pro-free` + voice browser + cross-project favorites), **Volcengine Doubao Seed-TTS 3.0**, **DashScope Qwen TTS**, and **Custom OpenAI-Compatible TTS**.
- **Single-Line Audition/Reroll & 5-Mode Smart Foley SFX**: Reroll any line with the same locked voice and splice into the chapter `.mp3` with zero re-synthesis; 18 emotion tags, cursor split/merge, natural breathing mastering, and 5-mode SFX alignment.

### 6. Zero-Touch `AI-Canvas` v4 Direct Sync (`⑥ Board` + `⑦ Export`)
- Deeply fused with [`AI-Canvas-tauri`](https://github.com/Tenney95/AI-Canvas-tauri) for immediate image & video generation upon import:
  - **`00` Master Setup Canvas**: 4:5 5-panel character turnarounds, likeness-anchored outfit variants (opt-in prop refs), 16:9 4-view scene anchors with parent-scene material inheritance & pure-positive 2×2 state variants, deduplicated `#808080` core props (opt-in prop variants to keep the board clean), and locked reference audio nodes;
  - **Ready-to-Run Episode Canvases**: Every 15s video shot is pre-wrapped in standard `SH01..SH06` shot groups with rich shotlist rows (`@drama` visual + speaking-character voice references) and selectable HappyWan / H3 / Seedance prompt dialects;
  - **1→10 Model Center Wizard + True SSE Streaming + One-Click Sync**: Reusable model pool with bidirectional `.env` sync, live execution log drawer, custom `AI Canvas.app` path, and `archive_v4` roster ID preservation.

---

## Screenshots

### 1. Serial Reader Stage — Decision Gate, AI Flavor Score, One-Click De-AI & Proofread (`② Novel`)
![NovelWriter Studio Reader Stage](./docs/screenshots/reader-stage.png)

### 2. Creator Skills Library — 15 Built-In Skills Across 5 Categories, Import & Novel Distillation
![NovelWriter Studio Skills Library](./docs/screenshots/skills-library.png)

### 3. 2×2 Premise Studio & 3-Tier High-Concept Cards (`① Premise`)
![NovelWriter Studio Premise Studio](./docs/screenshots/premise-studio.png)

### 4. Dual-Direction BGM & Character-Voice OST Generation Studio (`④ Assets · Music`)
![NovelWriter Studio BGM & OST Studio](./docs/screenshots/bgm-music-studio.png)

### 5. Multilingual Voice Studio & Local Breeze Reference Locking (`④ Assets · Voices`)
![NovelWriter Studio Voice Studio](./docs/screenshots/voice-studio.png)

### 6. Multi-Character Audiobook Studio — 5 TTS Engines & One-Click `.mp3` (`⑤ Audiobook`)
![NovelWriter Studio Audiobook Studio](./docs/screenshots/audiobook-studio.png)

### 7. Focus Polish Editor — Single-Line Reroll & 5-Mode Smart Foley SFX (`⑤ Focus Mode`)
![NovelWriter Studio Audiobook Editor](./docs/screenshots/audiobook-editor.png)

### 8. Master Asset & Voice Production Board (`⑥ Board` — 1:1 `AI-Canvas` Setup Preview)
![NovelWriter Studio Production Board](./docs/screenshots/production-board.png)

### 9. Standalone Delivery & Zero-Touch `AI-Canvas` Sync Hub (`⑦ Export`)
![NovelWriter Studio Export Hub](./docs/screenshots/export-hub.png)

### 10. Multi-Protocol 5-Role LLM, Audio/Music Engines & Global Proxy Settings
![NovelWriter Studio LLM Settings](./docs/screenshots/llm-settings.png)

---

## Showcase Sample

Read an unedited 3-chapter sample generated end-to-end by the Dual-Axis Engine (0 high-severity continuity bugs, 3/3 blind-reader `pass`):

- [`examples/truth_weapon_sample.md`](./examples/truth_weapon_sample.md) — *Truth Weapon* (`COMEDY_MISUNDERSTANDING_GROWTH × NOVICE_AWAKENING_GROWTH`, 3 chapters)

---

## Quick Start

### Option A: Download Desktop App (macOS & Windows)

Download the pre-built installer from [GitHub Releases](https://github.com/Voinay/NovelWriter/releases):

| Platform | Architecture | Installer |
|---|---|---|
| **macOS** | Apple Silicon (M1/M2/M3/M4) | `*_aarch64.dmg` |
| **macOS** | Intel (x64) | `*_x64.dmg` |
| **Windows** | x64 | `*_x64_en-US.msi` & `*_x64-setup.exe` |

> **macOS Gatekeeper note**: Releases are ad-hoc signed (`APPLE_SIGNING_IDENTITY="-"`). If macOS displays an unidentified developer warning on first launch, run `xattr -cr "/Applications/NovelWriter Studio.app"` or right-click → **Open**.
>
> **Audiobook requirement**: Pure `.mp3` audiobook mixing requires `ffmpeg` (`brew install ffmpeg` on macOS, or `winget install Gyan.FFmpeg` on Windows).

### Option B: Run Desktop Studio from Source

Requirements: **Node.js 22+**, **Rust (stable)**, **ffmpeg** (for Audiobook Studio), and Tauri 2 OS prerequisites.

```bash
cd desktop
npm install
npm run tauri dev
```

Open **Settings (top-right key icon)** → configure **Model Roles**, **Audio TTS & Music Engines**, and **Global Proxy / Projects Directory / Custom AI Canvas Path** (stored locally with `0600` permissions; API keys never leave Rust).

#### Write with a ChatGPT or Google account

1. Open **Settings → Model Center**. ChatGPT requires the official `codex` executable with [App Server](https://learn.chatgpt.com/docs/app-server) support. Google requires the official `agy` executable with [ACP](https://antigravity.google/docs/ide/extensions/acp/) support. If detection fails, add the native executable directory to PATH and restart Studio.
2. Connect the account and authorize in the system browser when prompted. ChatGPT uses a separate NovelWriter login directory. Google can reuse the local agy sign-in. Connecting alone leaves your writing model unchanged.
3. Choose a model and click **用于写作**. Prose, reasoning, fast tasks and asset review use that model until you switch back. Dedicated decision scoring pauses. Writing requests send task text to the selected service and use your account quota. Speech synthesis, music and the Python CLI keep their own settings.

Disconnecting affects only NovelWriter. Disconnection, expired authorization and quota errors never trigger an automatic API key fallback. Choose **切回 API 配置** to resume your previous API role assignments.

### Option C: Run the Python CLI (`nw`)

Requirements: **Python 3.11+**, [`uv`](https://docs.astral.sh/uv/), and `ffmpeg` (for `nw audiobook`).

```bash
# 1. Install dependencies
uv sync --extra dev

# 2. Configure credentials
cp .env.example .env

# 3. Inspect CLI schema (agent-first JSON output)
uv run nw schema

# 4. Generate a 3-chapter pilot from a 1-sentence spark
uv run nw express my_novel --idea "A timid night-shift security guard discovers the building's furniture gossips about previous tenants." --chapters 3

# 5. Continue, rewrite, audit, render audiobook (.mp3), or export to AI-Canvas
uv run nw continue my_novel --chapters 3
uv run nw rewrite my_novel --chapter 2 --brief "Tighten the confrontation pacing"
uv run nw audit my_novel
uv run nw audiobook my_novel --chapter 1 --provider fish --json
uv run nw export my_novel
```

---

## Development & Quality Gates

```bash
# Python unit tests
uv run pytest -q

# Rust unit tests & archive integration tests
cargo test --manifest-path desktop/src-tauri/Cargo.toml --lib
cargo test --manifest-path desktop/src-tauri/Cargo.toml --test aicanvas_voice_export
cargo check --manifest-path desktop/src-tauri/Cargo.toml --bins

# Desktop code standards (<= 360 lines/file, ESLint 0 warnings, TypeScript strict) & build
cd desktop && npm run check && npm run build
```

See [`ARCHITECTURE.md`](./ARCHITECTURE.md) and [`AGENTS.md`](./AGENTS.md) for deep architectural notes and Agent-First CLI contracts.

---

## License

This project is released under the **NovelWriter Studio Source-Available License** — see [LICENSE](./LICENSE) for full terms.

Learning, research, internal use, modification, and integration use are permitted. Unauthorized rebranding for sale, white-label distribution, source-code resale, commercial redistribution, and commercializing the project as a competing product are prohibited.

> ⭐ **Open-Source Plan:** When this project reaches **1,000 (1k) GitHub Stars**, the project's own source code will transition to the **[MIT License](https://opensource.org/license/mit)**, permitting free use, modification, distribution, and commercial use with copyright and license notice retention. Until then, the current terms in [LICENSE](./LICENSE) apply.
