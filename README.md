<div align="center">

# NovelWriter Studio

**Commercial Serial Novel Engine · Multi-Character Audiobook Studio (`.mp3`) · AI-Canvas Native Pre-Production Workbench**

English | [简体中文](./README.zh-CN.md)

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](./LICENSE)
[![Version](https://img.shields.io/badge/version-0.4.0-emerald.svg)](./pyproject.toml)
[![Desktop](https://img.shields.io/badge/Desktop-Tauri%202%20%2B%20Rust%20%2B%20React%2019-orange.svg)](./desktop)
[![Python](https://img.shields.io/badge/CLI-Python%203.11%2B-3776AB.svg)](./pyproject.toml)

</div>

---

NovelWriter is an open-source, local-first **serial fiction writing engine**, **multi-character audiobook studio**, and **AI video pre-production compiler**, available as both a native **Tauri 2 Desktop App** (`macOS Apple Silicon`, `macOS Intel`, `Windows MSI & EXE`) and an **Agent-First Python CLI (`nw`)**.

Unlike generic "prompt-wrapper" novel generators that suffer from AI clichés, exposition dumps, continuity amnesia, and voice convergence across genres, NovelWriter enforces a strict engineering philosophy:

> **Subtract from the writer prompt. Verify downstream. Guard with zero-cost deterministic code.**

---

## What's New in v0.4.0

- **⑤ Multi-Character Audiobook Studio (Pure `.mp3` Pipeline)**
  - **Full Unabridged Novel Mode (Default) & 60s Teaser Mode**: Deterministic verbatim parser preserves 100% of every character in your chapter while cleanly splitting narration, dialogue, inner monologue (`内心独白`), standalone onomatopoeia SFX replacement (`咚。`), and character micro-reactions (`她"啊"了一声`).
  - **4 TTS Engines Built-In**: **Fish Audio** (default, `$0` `s3-pro-free` + online Chinese voice dropdown + ID lookup + custom alias global favorites), **Volcengine Doubao Seed-TTS 3.0** (direct China access, zero proxy), **Alibaba DashScope Qwen TTS**, and **Custom OpenAI `/v1/audio/speech` Compatible TTS** (CosyVoice / IndexTTS / Kokoro / SiliconFlow).
  - **LLM Semantic Casting Director + Global Saved Voices**: Automatically matches voices by genre, gender, age, persona, and sample lines while prioritizing your cross-project saved favorites (`⭐ 我的收藏音色`) with 1-click voice preview.
  - **Interactive Script Polish & Anti-AI-Voice Mixing**: Cursor-based line splitting (`✂️ 拆分`), insert/merge/delete, per-line & chapter-wide speed control (`0.85x–1.25x`), 18-tag bilingual fuzzy-search emotion picker + custom tags, 1.5s silent auto-save, collapsible focus mode, subtle room-tone bed (no digital vacuum gaps), `-48dB` cutoff-safe silence trim, and optional 1-round Blind Audio QA (with 64kbps compression & retry).
  - **Curated Foley SFX & One-Click BGM / Theme Song Import**: Manifest-driven Foley SFX engine (`sfx_library/manifest.json`) with top overview bar, inline 0-cost SFX preview, `句首 / 句尾 / 纯音效` placement, one-click custom SFX upload, and one-click BGM / theme song import into `bgm_library/`.
- **Multi-Protocol 5-Role LLM Routing & Global Network Proxy**
  - Configure **Prose / Reasoning / Fast / Asset Review / Decision** independently across **4 native protocols** (`OpenAI Chat`, `OpenAI Responses`, `Anthropic Messages`, `Google Gemini Native`) with per-role thinking toggle (`off` / `auto` / `on`).
  - Unified **Global Proxy** with automatic domestic China bypass (`volces.com`, `aliyuncs.com`, `deepseek.com`, `localhost`), plus configurable **Projects Save Directory** (`projectsDir`).
- **Native `AI-Canvas` Direct Sync & Refreshed Desktop Polish**
  - Direct local project sync with [`AI-Canvas-tauri`](https://github.com/Tenney95/AI-Canvas-tauri) (`archive_v4` revision chain + recovery) alongside native `.aicanvas` / `.aicassets` bundle export.
  - Brand-new NovelWriter Studio application icons and narrow-window adaptive header toolbar.

---

## Screenshots

### 1. Collapsible Serial Reader & Audit Stage
![NovelWriter Studio Reader Stage](./docs/screenshots/reader-stage.png)

### 2. 2×2 Premise Studio & 3-Tier High-Concept Cards
![NovelWriter Studio Premise Studio](./docs/screenshots/premise-studio.png)

### 3. Unified Multi-Role LLM, Proxy & Audio Settings
![NovelWriter Studio LLM Settings](./docs/screenshots/llm-settings.png)

---

## Core Writing & Pre-Production Features

- **Dual-Axis Narrative Routing (`Engine DNA × Opening Curve`)**
  - **5 Distinct Narrative Engines**: `COMEDY_MISUNDERSTANDING_GROWTH`, `SLICE_COMEDY_RULE`, `SPECTACLE_ACTION`, `MYSTERY_RULE_HORROR`, `EMOTION_COUNTERATTACK`.
  - **4 Opening Pacing Curves**: `NOVICE_AWAKENING_GROWTH`, `SLICE_COMEDY_DISCOVERY`, `SLICE_MANAGEMENT`, `VETERAN_DIRECT_ACTION`.
  - Shared single source of truth ([`shared/writing_rules/`](./shared/writing_rules/)) powering both Python CLI and Rust Desktop with zero drift.
- **2×2 Premise Studio & Silent Red-Team Logic Pre-Check**
  - Turns a 1-sentence spark into 3 differentiated pitch cards (`Steady`, `Golden Mutation`, `Breakthrough`) and runs a 5-point logic red-team audit before Chapter 1.
- **Downstream Continuity & Readability Guardrails**
  - **Zero-Token Static Linter** + **Atomic `rule_assertions` Flash Continuity Auditor** + **Protected-Beat Surgical Polish** fix logic holes without destroying comedy, emotion, or chapter hooks.
- **One-Click Pre-Production & `AI-Canvas` Direct Sync**
  - Compiles novel chapters into dehydrated episode scripts, 15s multi-cut shotlists, 4:5 5-panel character turnarounds, 4-view scene anchors, `#808080` neutral-gray props, TTS voice casting, and dual-direction BGM packs.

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

Open **Settings (top-right)** → configure your **Model Roles**, **Audio TTS & Optional QA**, and **Global Proxy / Projects Directory** (stored locally with `0600` permissions; API keys never leave Rust).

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

# Rust unit tests & binary check
cargo test --manifest-path desktop/src-tauri/Cargo.toml --lib
cargo check --manifest-path desktop/src-tauri/Cargo.toml --bins

# Desktop code standards (<= 350 lines/file, ESLint 0 warnings, TypeScript strict) & build
cd desktop && npm run check && npm run build
```

See [`ARCHITECTURE.md`](./ARCHITECTURE.md) and [`AGENTS.md`](./AGENTS.md) for deep architectural notes and Agent-First CLI contracts.

---

## License

Released under the [MIT License](./LICENSE).
