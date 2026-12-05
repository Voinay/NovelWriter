# NovelWriter Agent & AI-Canvas Integration Guide

This repository ships the `nw` CLI (`src/novel_writer/cli.py`), an upstream **IP & Pre-Production Compiler** deeply fused with `AI-Canvas-tauri` for zero-touch import and foolproof one-click video generation.

## Agent-First Usage Invariants

1. **Discover schema at runtime**: Run `uv run nw schema` or `uv run nw schema <command>` to inspect exact command parameters as JSON.
2. **Always prefer `--json` and `--fields`**: Non-TTY piped invocations automatically emit structured JSON (`{"ok": true, ...}` or `{"ok": false, "error": {...}}`). Use `--fields` on `status` and `audit` to minimize context window consumption.
3. **Validate before mutating**: All LLM-invoking commands (`diagnose`, `answer`, `express`, `continue`, `pivot`, `drama`) support `--dry-run` to validate project slugs, input files, and chapter ranges with zero API cost.
4. **Input hardening**: Project slugs must match `^[A-Za-z0-9][A-Za-z0-9_-]{0,63}$` (no `../`, `/`, `%2e`, `?`, or control chars). Export paths via `--out` are sandboxed inside the workspace root.
5. **Headless auth**: Configure credentials via `.env` (or `prototype/.env`); never require interactive browser logins.

## Audiobook Studio v0.4 (`nw audiobook` — Pure `.mp3` Multi-Character Pipeline)

1. **Dry-run pre-flight check (zero API cost)**:
   `uv run nw audiobook <project> --chapter 1 --provider fish --fish-model s3-pro-free --dry-run --json`
2. **One-click pure `.mp3` generation**:
   - **Fish Audio (`$0` free tier `s3-pro-free`, strict model allowlist, optional `--proxy`)**: `uv run nw audiobook <project> --chapter 1 --provider fish --proxy http://127.0.0.1:7897 --json`
   - **Volcengine Doubao Seed-TTS 3.0 (direct domestic China, no proxy)**: `uv run nw audiobook <project> --chapter 1 --provider doubao --qa --json`
   - Built-in **Anti-Breath Guard** (strips narrator breath/emotion tags, splits narrator clauses `<= 22` CJK chars, `100Hz highpass` + pre-compressor `agate`), zero-cost local `bgm_library/` mood matching with script cues (`climax_mute`, `scene_break_silence`, `ending_return`), and optional 1-round Gemini blind Audio QA repair (`--qa`).

## AI-Canvas Zero-Touch Import Contract (`ai-canvas-bridge/2.0`)

1. **Compile full pre-production pack (LLM-powered)**:
   `uv run nw drama <project> --json` compiles:
   - **ByteDance `doubao-tts-2.0` + MiniMax `speech-2.8-hd` Voice Casting** (`drama/voice_casting.json`) + per-line physical vocal brackets & silence locks;
   - **4:5 5-Panel Character Turnarounds + 4-View Scene Anchors + `#808080` Neutral-Gray Props** (`drama/styled_assets.json`);
   - **Dehydrated Episode Scripts, `StoryGraph`, and 15s Native Multi-Cut Shotlists** (`drama/drama_pack.json`);
   - **2 Selectable BGM Creative Directions (Direction A & B) in Dual `Suno (chirp-v6)` + `MiniMax Music` API Formats**, covering Pure Instrumental Beds, Timed Scene Cues (with `-16dB` ducking & comedic hard-mutes), and Character-Voice Theme Songs (`drama/music_pack.json`).
2. **Export native `AI-Canvas` bundles**:
   `uv run nw export <project> --json` generates `projects/<project>/exports/ai_canvas/`:
   - `<project>.aicanvas` (`formatVersion: 2` native `tar.gz`): Import on `AI-Canvas` Startup Page to restore the entire series (`原文.txt`, `EP001..N.txt`, `storyGraph`, `dramaAssets`, and pre-wired canvases with asset generators, `ai-shotlist`, `15s` `@drama` video nodes, and Direction A/B BGM nodes).
   - `<project>.aicassets` (`ai-canvas-creative-assets v1` native `tar.gz`): Import into `AI-Canvas` Project or Global Asset Library.
   - Human/agent-readable JSON & TXT manifests (`assets_manifest.json`, `bgm_suno_minimax_pack.json`, `voice_casting.json`, `manuscripts/`, `episodes/`).
