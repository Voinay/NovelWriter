<div align="center">

# NovelWriter Studio

[简体中文](./README.md) | English

[![GitHub Stars](https://img.shields.io/github/stars/Voinay/NovelWriter?style=flat&label=Star%20on%20GitHub)](https://github.com/Voinay/NovelWriter/stargazers)
[![Download](https://img.shields.io/badge/Download-Mac%20%26%20Windows-2563eb.svg)](https://github.com/Voinay/NovelWriter/releases/latest)
[![License](https://img.shields.io/badge/license-source--available-f59e0b)](./LICENSE)
[![Desktop](https://img.shields.io/badge/Desktop-Tauri%202%20%2B%20Rust%20%2B%20React%2019-orange.svg)](./desktop)
[![Python](https://img.shields.io/badge/CLI-Python%203.11%2B-3776AB.svg)](./pyproject.toml)

</div>

**From one spark to serial fiction, standalone short films, audiobooks, and AI-Canvas production packages.**

NovelWriter Studio is a local-first writing and pre-production workspace. Write a full serial novel, launch a zero-chapter **Short Film Studio** directly from a brief (blind pitch review → script → autonomous director storyboarding & multi-state asset wiring → subtitle/audio timelines), or cast recurring actors across projects, then hand off clean `.aicanvas` v4 packages to [AI-Canvas](https://github.com/Tenney95/AI-Canvas-tauri) for media generation.

[Quick start](#quick-start) · [Read a sample in Chinese](./examples/truth_weapon_sample.md) · [Desktop downloads](https://github.com/Voinay/NovelWriter/releases/latest)

> This guide covers the current source tree. Check the release notes for features in a packaged build. The new screenshots use a fictional project, *The Lighthouse Shift*, in the Chinese interface.

![The script workspace pairs three generation tasks with music cues and character voices](./docs/screenshots/script-studio.png)

## Choose a starting point

| Goal | Workspace | Output |
|---|---|---|
| Browse examples & get started fast | **Top bar → Inspiration Gallery** | 6 fictional multi-genre examples with sample previews and one-click setup fill |
| Start a book or continue a serial | ① Setup → ② Novel | Story bible, chapters, blind review, diff revisions and history |
| **Make a standalone short film or brand story** | **① Setup → Short Film Studio (zero-chapter)** | **Single/dual pitches, blind review, script, director storyboard, reference edges & `.aicanvas`** |
| Bring a cast into another story | IP Vault → ① Setup | Acting credits, cross-project casting, fitting room and new roles |
| Plan a holiday short, merchandise story or brand collaboration | ① Setup → Single-IP stories and promotion | Brief, pitches, approved draft or standalone copy |
| Record a multi-voice audiobook & manage music | ④ Assets → ⑤ Audiobook | Voice references, line readings, imported/locked music tracks and chapter MP3s |
| Adapt a serial for the screen | ③ Script → ④ Assets → ⑥ Board → ⑦ Export | Scripts, duration control, shot lists, multi-model prompts and a production project |

## Standalone Short Film Studio: from brief to shoot-ready AI-Canvas handoff

Start a short film without creating novel chapters (or open from an existing IP or commercial brief), completely isolated from the serial-novel pipeline:

- **Pitches & blind selection**: Use your own draft with zero LLM calls, generate a fast single pitch, or compare dual pitches with optional shuffled anonymous recommendation (supporting ties, full rejections, manual overrides, edits, and withdrawals—never silently auto-picking a winner) while preserving source materials and creative scope (`open` / `limited` / `faithful`).
- **Script, runtime & autonomous director references**: Supports `auto`, `reference`, `ceiling`, and `exact` runtime targets; skills filter automatically by role; the director declares core assets and shared-key multi-state variants (e.g. before/after prop changes or day/night lighting) without polluting cast sheets with off-screen voices or background set dressing, backed by instant deterministic local linting. See [short-film references](./docs/short-film-references.md).
- **Visual delivery & mother-image edges**: Supports selectable aspect ratios (`16:9`, `9:16`, etc.), four-tier visual style inheritance and explicit override (override > inherited project style > explicit commission cues > no forced style), truthful asset metadata without fabricated defaults, and automatic `Canvas[0]` mother→variant dependency edges (`right → left` + `@drama` image-to-image anchors).
- **Subtitles, audio timelines & multi-model preflight**: Preserves overlay copy, music cues, and offline preflight for MiniMax H3, Seedance 2.0/2.5, and Alibaba HappyWan, verifying revisions and hashes before publishing.

## Write and revise fiction

Explore several openings from one idea, launch from the built-in **Inspiration Gallery**, or import existing chapters. Keep character notes, world rules and chapter history alongside the manuscript. Run a blind read, check continuity and spot repetitive phrasing before publication.

Select a passage, describe the change and accept individual edits from a diff. Includes **30 general writing skills** plus **28 short-film craft & genre skills** (14 craft + 14 short-work skills, filtered automatically by role), along with custom skill import and distillation.

![Reading a chapter and reviewing prose style](./docs/screenshots/reader-stage.png)

<details>
<summary>Explore opening concepts and writing skills</summary>

![Premise options](./docs/screenshots/premise-studio.png)

![Browsing the skills library by category](./docs/screenshots/skills-library.png)

</details>

## Invite an actor or a character

The bookshelf holds your projects. The **IP Vault** tracks the works and actors you choose to keep. Casting is optional. You can invite several actors from different projects, cast them in existing roles or write new parts for them.

Qinghe plays Jiang Lan in *The Lighthouse Shift*. Invite **Qinghe** to play a ship captain in a new production. Invite **Jiang Lan** for a cameo and she returns as the lighthouse keeper. Choose the look and voice for this production in the [fitting room](./docs/renderlab-lite.md).

![One actor with three credits and separate invitations for each character](./docs/screenshots/actor-profile.png)

## Create another story with the same IP

Choose characters, locations and props. Specify the story facts to keep, the runtime and the sound requirements. A campaign brief can also include product assets, required claims, exclusions and rights limits. Save a draft, compare pitches, request revisions and approve a version. Promotional copy can stand alone. Review rights and claims before publishing.

![Planning a holiday short with an existing cast and props](./docs/screenshots/ip-story.png)

## Direct what the viewer sees

As Xiaoman says “This letter took twenty years to arrive,” cut from her face to the postmark. Then watch Jiang Lan pull out an empty chair. **One video generation task can contain multiple camera shots.** Action and dialogue determine the duration, up to 15 seconds per task or the model’s lower limit.

The script workspace at the top of this page lets you edit each prompt, check continuity between tasks, place music cues and review voice assignments. Check outfits, scene states and props on the production board.

- **Experimental H3 workflow & duration control.** Select MiniMax H3 with native audio and video to enable screenplay-first direction and v2 per-shot assembly (both opt-in), with `auto`, `ceiling`, and `exact` runtime targets, slack-aware timing, and two-tier repair. Optional action timing review makes a separate model request. With v2 repair enabled, validation failures can trigger up to two additional billable calls per episode to the same model. See [screenplay-first direction and H3](./docs/screenplay-first.md) and [duration offline verification](./docs/duration-offline-verification.md).
- **Changing models.** Generate missing prompt variants while keeping the existing main draft. Review references, duration and dialogue for the target model.

![Production board with cast, locations and linked assets](./docs/screenshots/production-board.png)

## Produce multi-voice audiobooks & manage music versions

- **Audiobook Studio**: Assign voices, preview an excerpt or synthesize the full chapter. Rerecord a single line, adjust pauses, place sound effects and mix in music before exporting an MP3. Voice options include local Breeze, Fish Audio, Doubao and Qwen.
- **Local music import & version locking**: Import local `MP3 / WAV / M4A / AAC / FLAC / OGG` tracks (up to 50 MB) or generate tracks with your HappyShrimp website account, audition multiple takes per slot, and **lock the delivery version** (missing or modified locked files halt export safely), including standalone song projects. See [music versions](./docs/music-versions.md) and [HappyShrimp integration](./docs/happyshrimp-integration.md).

![Editing individual performances and placing sound effects](./docs/screenshots/audiobook-editor.png)

<details>
<summary>Explore audiobook, voice and music workspaces</summary>

![Multi-character narration](./docs/screenshots/audiobook-studio.png)

![Voice casting and reference audio](./docs/screenshots/voice-studio.png)

![Score directions and theme songs](./docs/screenshots/bgm-music-studio.png)

</details>

## Hand off to AI-Canvas or another editor

| Format | When to use it |
|---|---|
| Standard package | Send text, shot lists and selected assets to an editor or another tool |
| Local project | Open `project.aicproj` in AI-Canvas on the same computer. Move the entire folder, including the hidden `.aicanvas/project.db` and media. Each export creates an independent copy |
| Archives and sync | Transfer `.aicanvas` and `.aicassets` to another machine. Confirm the linked destination before updating an existing project |

See [local projects and archives](./docs/ai-canvas-native.md). Desktop [automatic post-production](./docs/auto-post.md) is off by default and requires an authorized local MCP connection to AI-Canvas; once clips are ready, it can assemble video, music, natural tails, and silence windows into an empty timeline while respecting manual edits. Heavy file and archive work runs in an asynchronous background queue with subprocess slow-disk probing, streaming archives, and atomic publishing.

![Export options for standalone projects, archives and post-production](./docs/screenshots/export-hub.png)

## Choose writing models & thinking effort

Configure APIs by task, or connect a ChatGPT or Google account and explicitly select it for writing. Configure **thinking effort** per model and per production role (supporting GPT-6.2/6.3, Gemini 4, Claude 4.6, Qwen4-Max, DeepSeek V4, etc.) without silent downgrades or hidden fallbacks—see [thinking effort](./docs/thinking-effort.md). Projects live on your computer. Remote models receive relevant content and may incur charges. Speech, music and the Python CLI have separate settings.

![Writing account connections and API settings](./docs/screenshots/llm-settings.png)

---

## Quick Start

### Option A: Download Desktop App (macOS & Windows)

Download the pre-built installer from [GitHub Releases](https://github.com/Voinay/NovelWriter/releases):

| Platform | Architecture | Installer |
|---|---|---|
| **macOS** | Apple Silicon (M series) | `*_aarch64.dmg` |
| **macOS** | Intel (x64) | `*_x64.dmg` |
| **Windows** | x64 | `*_x64_en-US.msi` & `*_x64-setup.exe` |

> **macOS** Verify where the installer came from and follow system prompts on first launch.
>
> **Audiobook requirement**: Pure `.mp3` audiobook mixing requires `ffmpeg` (`brew install ffmpeg` on macOS, or `winget install Gyan.FFmpeg` on Windows).

### Option B: Run Desktop Studio from Source

Requirements: **Node.js 22+**, **Rust (stable)**, **ffmpeg** (for Audiobook Studio), and Tauri 2 OS prerequisites.

```bash
cd desktop
npm install
npm run tauri dev
```

Open model settings in the top right to configure writing, voice and music providers. Global settings include the proxy, project folder and AI-Canvas path.

#### Write with a ChatGPT or Google account

1. Open **Settings → Model Center**. ChatGPT requires the official `codex` executable with [App Server](https://learn.chatgpt.com/docs/app-server) support. Google requires the official `agy` executable with [ACP](https://antigravity.google/docs/ide/extensions/acp/) support. If detection fails, add the native executable directory to PATH and restart Studio.
2. Connect the account and authorize in the system browser when prompted. ChatGPT uses a separate NovelWriter login directory. Google can reuse the local agy sign-in. Connecting alone leaves your writing model unchanged.
3. Choose a model and click **用于写作**. Prose, reasoning, fast tasks and asset review use that model until you switch back. Dedicated decision scoring pauses. Writing requests send task text to the selected service and use your account quota. Speech synthesis, music and the Python CLI keep their own settings.

Disconnecting affects only NovelWriter. Disconnection, expired authorization and quota errors never trigger an automatic API key fallback. Choose **切回 API 配置** to resume your previous API role assignments.

#### Generate Music with Your HappyShrimp Website Account (Unofficial Integration)

> **Unofficial client disclaimer**: NovelWriter Studio's HappyShrimp integration is an **unofficial client** that uses the same system-browser PKCE loopback authorization flow (`http://127.0.0.1:<port>/callback`) as the official HappyShrimp CLI 0.1.0. It **may break if HappyShrimp updates its website or gateway protocol**. Please comply with the HappyShrimp Terms of Service.

1. Open **Settings → Audio TTS & QA → HappyShrimp Account**, or open the track studio modal under **④ Assets → Music → HappyShrimp**, choose `happyshrimp.cn` (CN) or `happyshrimp.ai` (Global), and click **登录 HappyShrimp**.
2. Sign in with **your own HappyShrimp website account** in the system browser to use **your own membership quota and credits** (no local HappyShrimp CLI installation required, no DashScope API key, no embedded shared accounts or CLI binaries).
3. Access and refresh tokens are stored exclusively in OS secure storage (macOS Keychain / Windows DPAPI / Linux Secret Service), never logged or committed to Git, and cleared on sign-out. Because callbacks are restricted to `127.0.0.1/localhost`, this flow works in the native desktop app and not in pure hosted web apps.
4. Every generation requires a free quote preview and explicit user confirmation with a client-side `maxCredits` cap and no silent create retries. Completed MP3/WAV tracks download directly into the project's `drama/music/` directory.

### Option C: Run the Python CLI (`nw`)

Requirements: **Python 3.11+**, [`uv`](https://docs.astral.sh/uv/), and `ffmpeg` (for `nw audiobook`).

Export uses the desktop Rust engine. A source checkout needs Cargo and cached Rust dependencies. Writing and speech commands below may incur charges. Preview those calls first with `--dry-run --json`.

```bash
# 1. Install dependencies
uv sync --extra dev

# 2. Configure credentials
cp -n .env.example .env

# 3. Inspect CLI schema (agent-first JSON output)
uv run nw schema --json
uv run nw schema export --json

# 4. Generate a 3-chapter pilot from a 1-sentence spark
uv run nw express my_novel --idea "A timid night-shift security guard discovers the building's furniture gossips about previous tenants." --chapters 3

# 5. Continue, rewrite, audit, render audiobook (.mp3), or export to AI-Canvas
uv run nw continue my_novel --chapters 3
uv run nw rewrite my_novel --chapter 2 --brief "Tighten the confrontation pacing"
uv run nw audit my_novel
uv run nw audiobook my_novel --chapter 1 --provider fish --json
uv run nw export my_novel --json
# For a local project, use this instead
# uv run nw export my_novel --native-project --json
```

---

## Development & Quality Gates

```bash
# Python unit tests
uv run pytest -q

# Rust unit tests & archive integration tests
cargo test --manifest-path desktop/src-tauri/Cargo.toml --tests
cargo check --manifest-path desktop/src-tauri/Cargo.toml --bins

# Desktop code standards (<= 360 lines/file, ESLint 0 warnings, TypeScript strict) & build
cd desktop && npm run check && npm run build
```

See [`ARCHITECTURE.md`](./ARCHITECTURE.md) and [`AGENTS.md`](./AGENTS.md) for deep architectural notes and Agent-First CLI contracts.

---

## License

This project is released under the **NovelWriter Studio Source-Available License** — see [LICENSE](./LICENSE) for full terms.

Learning, research, internal use, modification, and integration use are permitted. Unauthorized rebranding for sale, white-label distribution, source-code resale, commercial redistribution, and commercializing the project as a competing product are prohibited.

> ⭐ **Open-source plan** · When this project reaches **1,000 (1k) GitHub Stars**, the project's own source code will transition to the **[MIT License](https://opensource.org/license/mit)**, permitting free use, modification, distribution, and commercial use with copyright and license notice retention. Until then, the current terms in [LICENSE](./LICENSE) apply.
