# NovelWriter v3.2 Architecture

> **Positioning**: A standalone, zero-cognitive-load commercial serial novel writing engine and pre-production compiler (`Python CLI + Tauri 2 Desktop Studio`), bridged natively with `AI-Canvas-tauri` (`.aicanvas` & `.aicassets`).

---

## 1. Core Architectural Pillars (v3.2)

1. **Dual-Axis Narrative Routing (`engine_dna × opening_curve`)**
   - Shared single source of truth in `shared/writing_rules/engine_playbooks.json` & `linter_rules.json` loaded by both Python and Rust.
   - **5 Narrative Engines**: `COMEDY_MISUNDERSTANDING_GROWTH`, `SLICE_COMEDY_RULE`, `SPECTACLE_ACTION`, `MYSTERY_RULE_HORROR`, `EMOTION_COUNTERATTACK`.
   - **4 Opening Curves**: `NOVICE_AWAKENING_GROWTH`, `SLICE_COMEDY_DISCOVERY`, `SLICE_MANAGEMENT`, `VETERAN_DIRECT_ACTION`.
   - Negated-clause stripping prevents negative user instructions (e.g., "no comedy") from misrouting horror/thriller projects.

2. **2×2 Premise Studio & Red-Team Pre-Check (`premise_studio.py` / `premise_studio.rs`)**
   - Evaluates input completeness × originality × trope risk to route between Q1–Q4.
   - Anti-mode-collapse cross-domain seed bank (`shared/writing_rules/seed_bank.json`) with batch exclusion on refresh.
   - Silent 5-point logic red-team pre-check feeding directly into the Story Bible.

3. **Lean Writer Prompt + Downstream Verification ("创作做减法，校验放下游")**
   - **Upstream Story Bible & Blueprint Audit**: Compiles `core_ability_and_upgrade_anchor` + 3–5 atomic `rule_assertions` + 11-key chapter plans, then runs a pre-write Flash blueprint audit with non-truncating repair and post-repair re-audit.
   - **Lean Prose Prompt**: Injects only the 1 matched engine voice, 1 opening curve hint, compact `rule_assertions`, and 4 clean bottom lines — never bloating the writer prompt with dozens of negative rules.
   - **Zero-Token Static Readability Linter**: Catches AI slop, wiki-lecture exposition, stray English, camera jargon, repeated micro-action tics, and pure-noun announcer lines (while sparing normal short action beats).
   - **Downstream Flash Continuity Auditor**: Checks every `rule_assertion`, physical/spatial consistency, contract & pending-money arithmetic, cross-chapter noun drift, and sidekick gag repetition, with a backstory whitelist and self-contradiction filter.
   - **Protected-Beat Surgical Polish**: Fixes logic/lint issues while locking core comedic/emotional beats and chapter-end hooks via `PROTECTED_STORY_BEATS`.

4. **Unified OpenAI-Compatible Provider Layer (`llm.py` / `config.rs` / `model_discovery.rs`)**
   - Standard `LLM_BASE_URL` + `LLM_API_KEY` + plain model IDs (`SLOT_REASONING`, `SLOT_PROSE`, `SLOT_FAST`), working out-of-the-box with OpenAI, DeepSeek, Qwen (DashScope), Google Gemini OpenAI-compat, OpenRouter, Ollama, and custom gateways.
   - Desktop UI includes 1-click provider presets, Rust-side `/models` auto-discovery (`fetch_provider_models_cmd`), `0600` local credential isolation, and optional multi-provider failover (`provider:model`).
   - Optional `SLOT_DECISION` gracefully degrades when unset.

5. **Pre-Production Compiler & AI-Canvas Bridge (`drama_compiler`, `asset_stylist`, `voice_director`, `music_director`, `exporter`)**
   - Compiles novel chapters into dehydrated episode scripts, 15s multi-cut shotlists, 4:5 5-panel character turnarounds, 4-view scenes, neutral-gray props, dual-platform TTS casting, and dual-direction BGM packs.
   - Exports native `.aicanvas` (`formatVersion: 4` / `2`) and `.aicassets` bundles for zero-touch import into `AI-Canvas-tauri`.

6. **Pure `.mp3` Multi-Character Audiobook Studio v0.4 (`src/novel_writer/audiobook/` & `desktop/src-tauri/src/audiobook/`)**
   - Shared cross-language presets in `shared/audio_studio/voice_presets.json` with strict Fish Audio model allowlist (`s3-pro-free` / `s2.1-pro-free` / `drama-3` / `s2.1-pro`) and verified Doubao Seed-TTS 3.0 (`_v3_uranus_bigtts`) voice roster.
   - Dual-primary TTS engine switching (**Fish Audio `$0`** with optional proxy vs **Doubao Seed-TTS 3.0** direct domestic China), built-in Anti-Breath Guard (zero narrator tags, `<= 22` char clause splitting, `100Hz highpass` + pre-compressor `agate`), local zero-cost `bgm_library/` mood matching + script cue mastering, and optional 1-round Gemini multimodal blind Audio QA (`gemini-3.5-flash-lite`).

---

## 2. Repository Layout

```text
NovelWriter/
├── pyproject.toml                   # Python package & `nw` CLI entrypoint (v0.3.2)
├── .env.example                     # Unified OpenAI-compatible env template
├── LICENSE                          # MIT License
├── README.md / README.zh-CN.md      # English & Simplified Chinese docs
├── ARCHITECTURE.md                  # This architecture overview
├── AGENTS.md                        # Agent-first CLI & AI-Canvas contract
├── shared/writing_rules/            # Cross-language JSON playbooks, seeds & linter rules
├── src/novel_writer/                # Python v3.2 writing engine & `nw` CLI
├── tests/                           # Python unit & mocked integration tests
├── desktop/                         # Tauri 2 + Rust + React 19 Desktop Studio
│   ├── src/                         # React + Zustand frontend (strict <= 350 lines/file)
│   └── src-tauri/                   # Rust v3.2 engine, 0600 secret store & packager
├── examples/                        # Sanitized v3.2 showcase sample
└── .github/workflows/               # CI & 3-platform release (Win MSI/EXE, macOS ARM64/x64)
```
