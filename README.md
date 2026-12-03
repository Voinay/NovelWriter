<div align="center">

# NovelWriter Studio

**Dual-Axis Commercial Serial Novel Engine & Pre-Production Compiler for AI Video / Drama Pipelines**

English | [简体中文](./README.zh-CN.md)

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](./LICENSE)
[![Version](https://img.shields.io/badge/version-0.3.2-emerald.svg)](./pyproject.toml)
[![Desktop](https://img.shields.io/badge/Desktop-Tauri%202%20%2B%20Rust%20%2B%20React%2019-orange.svg)](./desktop)
[![Python](https://img.shields.io/badge/CLI-Python%203.11%2B-3776AB.svg)](./pyproject.toml)

</div>

---

NovelWriter is an open-source, local-first **serial fiction writing engine** and **pre-production studio** available as both a native **Tauri 2 Desktop App** (`macOS Apple Silicon`, `macOS Intel`, `Windows MSI & EXE`) and an **Agent-First Python CLI (`nw`)**.

Unlike generic "prompt-wrapper" novel generators that suffer from AI clichés, exposition dumps, continuity amnesia, and voice convergence across genres, NovelWriter v3.2 enforces a strict engineering philosophy:

> **Subtract from the writer prompt. Verify downstream. Guard with zero-cost deterministic code.**

---

## Screenshots

### 1. Collapsible Serial Reader & Audit Stage
![NovelWriter Studio Reader Stage](./docs/screenshots/reader-stage.png)

### 2. 2×2 Premise Studio & 3-Tier High-Concept Cards
![NovelWriter Studio Premise Studio](./docs/screenshots/premise-studio.png)

### 3. Unified OpenAI-Compatible LLM Connection (`Base URL` + `API Key` + `/models` Auto-Discovery)
![NovelWriter Studio LLM Settings](./docs/screenshots/llm-settings.png)

---

## Key Features

- **v3.2 Dual-Axis Narrative Routing (`Engine DNA × Opening Curve`)**
  - **5 Distinct Narrative Engines**: `COMEDY_MISUNDERSTANDING_GROWTH`, `SLICE_COMEDY_RULE`, `SPECTACLE_ACTION`, `MYSTERY_RULE_HORROR`, `EMOTION_COUNTERATTACK`.
  - **4 Opening Pacing Curves**: `NOVICE_AWAKENING_GROWTH`, `SLICE_COMEDY_DISCOVERY`, `SLICE_MANAGEMENT`, `VETERAN_DIRECT_ACTION`.
  - Shared single source of truth ([`shared/writing_rules/`](./shared/writing_rules/)) powering both Python CLI and Rust Desktop with zero drift.
- **2×2 Premise Studio & Silent Red-Team Logic Pre-Check**
  - Turns a 1-sentence spark into 3 differentiated pitch cards (`Steady`, `Golden Mutation`, `Breakthrough`) using an anti-mode-collapse cross-domain seed bank.
  - Runs a 5-point logic red-team audit before writing Chapter 1.
- **Downstream Continuity & Readability Guardrails**
  - **Zero-Token Static Linter**: Catches AI clichés, wiki-lecture exposition, stray English, camera jargon, and repeated micro-action tics without punishing crisp action prose.
  - **Atomic `rule_assertions` + Flash Continuity Auditor**: Verifies ability rules, spatial/physical causality, contract & pending-money arithmetic, cross-chapter noun consistency, and sidekick gag repetition.
  - **Protected-Beat Surgical Polish**: Fixes logic holes while preserving core comedic/emotional highlights and chapter hooks.
- **Unified OpenAI-Compatible LLM Setup**
  - Works out of the box with **OpenAI, DeepSeek, Qwen (DashScope), Google Gemini, OpenRouter, Ollama, vLLM, OneAPI / NewAPI**, or any custom OpenAI-compatible gateway using a single `Base URL` + `API Key` + model IDs.
  - Includes 1-click provider presets, Rust-side `/models` auto-discovery, and `0600` local credential isolation (API keys never leave Rust).
- **One-Click Pre-Production & `AI-Canvas` Export**
  - Compiles novel chapters into dehydrated episode scripts, 15s multi-cut shotlists, 4:5 5-panel character turnarounds, 4-view scene anchors, neutral-gray props, TTS voice casting, and dual-direction BGM packs.
  - Exports native `.aicanvas` and `.aicassets` bundles ready for zero-touch import into [`AI-Canvas-tauri`](https://github.com/Tenney95/AI-Canvas-tauri).

---

## Showcase Sample

Read an unedited 3-chapter sample generated end-to-end by the v3.2 Dual-Axis Engine (0 high-severity continuity bugs, 3/3 blind-reader `pass`):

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

### Option B: Run Desktop Studio from Source

Requirements: **Node.js 22+**, **Rust (stable)**, and Tauri 2 OS prerequisites.

```bash
cd desktop
npm install
npm run tauri dev
```

Open **Settings (top-right gear)** → click a provider preset (OpenAI / DeepSeek / Qwen / Gemini / OpenRouter / Ollama) → paste your `API Key` → click **Fetch Models** → Save.

### Option C: Run the Python CLI (`nw`)

Requirements: **Python 3.11+** and [`uv`](https://docs.astral.sh/uv/).

```bash
# 1. Install dependencies
uv sync --extra dev

# 2. Configure unified OpenAI-compatible credentials
cp .env.example .env
# Edit .env and set LLM_BASE_URL, LLM_API_KEY, SLOT_REASONING, SLOT_PROSE, SLOT_FAST

# 3. Inspect CLI schema (agent-first JSON output)
uv run nw schema

# 4. Generate a 3-chapter pilot from a 1-sentence spark
uv run nw express my_novel --idea "A timid night-shift security guard discovers the building's furniture gossips about previous tenants." --chapters 3

# 5. Continue, rewrite, audit, or export to AI-Canvas
uv run nw continue my_novel --chapters 3
uv run nw rewrite my_novel --chapter 2 --brief "Tighten the confrontation pacing"
uv run nw audit my_novel
uv run nw export my_novel
```

---

## Configuration (`.env`)

NovelWriter uses a unified OpenAI-compatible standard shared seamlessly between the CLI and Desktop Studio:

```dotenv
LLM_BASE_URL=https://api.openai.com/v1
LLM_API_KEY=sk-your-api-key-here

SLOT_REASONING=gpt-4.1
SLOT_PROSE=gpt-4.1
SLOT_FAST=gpt-4.1-mini
```

You can also mix providers per slot with comma-separated failover chains (e.g., `openai:gpt-4.1,deepseek:deepseek-chat`). See [`.env.example`](./.env.example) for all options.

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
