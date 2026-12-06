<div align="center">

# NovelWriter Studio

**双维精准分流商业连载小说引擎 · 多角色有声读物工坊（纯 `.mp3`）· AI-Canvas 原生前置制片工作台**

[English](./README.md) | 简体中文

[![GitHub Stars](https://img.shields.io/github/stars/Voinay/NovelWriter?style=flat&label=Star%20on%20GitHub)](https://github.com/Voinay/NovelWriter/stargazers)
[![License](https://img.shields.io/badge/license-source--available-f59e0b)](./LICENSE)
[![Version](https://img.shields.io/badge/version-0.4.1-emerald.svg)](./pyproject.toml)
[![Desktop](https://img.shields.io/badge/Desktop-Tauri%202%20%2B%20Rust%20%2B%20React%2019-orange.svg)](./desktop)
[![Python](https://img.shields.io/badge/CLI-Python%203.11%2B-3776AB.svg)](./pyproject.toml)

</div>

> ⭐ **开源计划：** 当本项目的 GitHub Stars 达到 **1,000（1k）** 时，项目自有代码将转用 **[MIT License（MIT 许可证）](https://opensource.org/license/mit)**，允许自由使用、修改、分发和商用，须保留版权声明和许可文本。在此之前，仍以 [LICENSE](./LICENSE) 中的当前许可条款为准。

---

NovelWriter 是一款源码可用、本地优先的**商业连载小说创作引擎、多角色有声书工坊与 AI 漫剧前置制片编译器**，同时提供 **Tauri 2 原生桌面端**（支持 `macOS Apple Silicon`、`macOS Intel`、`Windows MSI & EXE`）与 **Agent-First Python CLI（`nw`）**。

针对普通大模型写小说常见的“AI 八股味、设定说明书、跨章吃书、千书一面”四大痛点，NovelWriter 贯彻一条核心架构铁律：

> **创作做减法，校验放下游，程序护栏零负担。**

---

## v0.4.1 重磅更新

- **⑤ 纯 `.mp3` 多角色有声读物工坊（Audiobook Studio）**
  - **完整原文一字不删模式（默认）& 60 秒精编试听切片**：确定性无损拆句器保证 100% 保留原著正文，智能区分旁白、角色对话、**内心独白/遗言念白**（近场空间分层）、**独立拟声词纯音效直替**（如 `咚。`）与**角色短反应微前置**（如 `她"啊"了一声`）。
  - **五大 TTS 引擎自由切换（云端 + 本地零费用）**：
    - **本地 Breeze-TTS-2** *（对接用户本机 CLI/模型目录或跨平台 HTTP 服务，仓库不内嵌模型权重，零云端推理成本）*：完整落地 Breeze 官方三模式管线——自然语言选角笔记式**捏音色**（`cfg_scale=4.0`）、**零漂移纯克隆**（`cfg_scale=1.0`，根治旁白与角色长段中途变声）与**轻量演技微调**（`cfg_scale=1.6`）；自动衔接 ④ 音色库锁定落盘的 `.wav` 参考音，默认开启旁白卡，内置括号别名去重与 Breeze 原生捏音色提示词清洗器。
    - **Fish Audio**（支持 `$0` 免费 `s3-pro-free`、在线拉取中文音色下拉表、按 ID 一键查真名、跨项目永久「⭐ 收藏自定义音色」与自定义别名）、**火山豆包 Seed-TTS 3.0**（国内直连免代理）、**阿里百炼 Qwen TTS**、**通用自定义 OpenAI `/v1/audio/speech` 兼容 TTS**（CosyVoice / IndexTTS / Kokoro / 硅基流动）。
  - **单句试听、同音色重读与 0 算力秒换整章**：支持每行直接点击 `▶ 听` 回放缓存单句、`🔄 重读` 在不换音色的前提下换随机种子重新演绎（可同步改字/调情绪/调语速），满意后点 `✓ 替换进整章` 仅对现有缓存重新混音（零额外 TTS 耗时）。
  - **专业剧本精修台 + 自然呼吸感母带混音**：支持**光标处一键拆分 (`✂️`) / 插行 / 合并 / 删除**、单句/全章语速调节（`0.85x–1.25x`）、**18 项中英双语模糊搜索情绪标签**、1.5 秒后台静默自动保存、上方全区折叠「专注精修」模式；混音内置**句内长句号停顿收紧**（上限约 `0.32s`）、**句间分层气口**（常规 `750ms` / 换人 `850ms` / 换段 `950ms`）、`-48dB` 防吞字修剪、极轻房间底噪消真空与可选 1 轮多模态盲听 QA。
  - **五档智能对齐物理拟音库 & 一键导入 BGM / 主题曲**：清单驱动标准音效库（[`sfx_library/manifest.json`](./sfx_library/manifest.json)），顶部音效总览条一键定位/取消、行内 0 成本试听，升级为 **`智能 / 句首 / 句中 / 句尾 / 纯音效` 五档精准定位**（结合动作关键词字数比例自动落点 + 裁切后精准时长追踪，长章零漂移），支持界面一键导入自定义音效与外部 BGM / 主题曲。
- **多协议五大职能模型路由 + 全局代理 + 自定义项目保存位置**
  - 独立配置 **正文写作 / 推理规划 / 轻量审计 / 资产核验 / 决策路由** 5 大职能，原生支持 **OpenAI Chat / OpenAI Responses / Anthropic / Gemini** 四协议与单职能思考开关（`off / auto / on`）。
  - 全局代理一键接管所有出站请求并自动国内直连绕过（豆包 / 百炼 / DeepSeek / 本地服务）；支持自定义小说项目保存目录（`projectsDir`）。
- **`AI-Canvas` 直连同步、一键唤起、带图有声书画布与改写同步哨兵**
  - 支持与 [`AI-Canvas-tauri`](https://github.com/Tenney95/AI-Canvas-tauri) 本机直连同步（含 `archive_v4` 版本链与故障恢复）、**一键「打开 AI Canvas」** 并在同步后自动唤起激活；导出 `.aicanvas` 时可选同步**带图有声读物画布**（原生 `source-audio` 节点、成品 `.mp3` 音轨及角色多服装/场景多状态变体）。
  - **章节改写同步哨兵**：修改或重写任意章节正文后，自动将受影响的场记资产与有声读物标记为「待同步」，并提示角色增减变更。
  - 焕新 NovelWriter Studio 应用图标，顶部工作区栏支持窄窗口自动折叠标签。

---

## 界面预览

### 1. 可折叠沉浸式连载阅读与质检台（`② 小说`）
![连载阅读台](./docs/screenshots/reader-stage.png)

### 2. 2×2 设定工坊与三档高概念设定卡（`① 开篇`）
![设定工坊](./docs/screenshots/premise-studio.png)

### 3. 多语种角色音色库与本地 Breeze 定妆参考音（`④ 资产 · 音色`）
![角色音色库](./docs/screenshots/voice-studio.png)

### 4. 多角色有声读物工坊：五大 TTS 引擎与一键 `.mp3`（`⑤ 有声`）
![有声读物工坊](./docs/screenshots/audiobook-studio.png)

### 5. 专注精修台：单句试听/重读与五档智能拟音对齐（`⑤ 专注模式`）
![有声精修与拟音](./docs/screenshots/audiobook-editor.png)

### 6. 通用独立交付与 `AI-Canvas` 带图有声书一键同步（`⑥ 导出`）
![导出中心](./docs/screenshots/export-hub.png)

### 7. 多协议模型职能、有声 TTS 与全局代理配置中心
![模型配置](./docs/screenshots/llm-settings.png)

---

## 核心写作与制片能力

- **双维精准分流（`叙事引擎 × 开篇成长曲线`）**
  - **五大叙事引擎**：`COMEDY_MISUNDERSTANDING_GROWTH`（轻喜错位迪化）、`SLICE_COMEDY_RULE`（市井烟火轻喜）、`SPECTACLE_ACTION`（高燃奇观）、`MYSTERY_RULE_HORROR`（规则怪谈悬疑）、`EMOTION_COUNTERATTACK`（强情绪逆袭）。
  - **四类开篇曲线**：`NOVICE_AWAKENING_GROWTH`、`SLICE_COMEDY_DISCOVERY`、`SLICE_MANAGEMENT`、`VETERAN_DIRECT_ACTION`。
  - 跨端共享唯一真相源（[`shared/writing_rules/`](./shared/writing_rules/)），Python 与 Rust 双端完全对齐。
- **2×2 设定工坊 + 静默红队 5 毒刺排雷**
  - 一句话脑洞即可生成「稳健 / 黄金异化 / 脑洞破圈」3 档差异化设定卡，选卡后自动执行 5 维度逻辑漏洞排雷。
- **下游硬核连续性审计与核心情节保护精修**
  - 零 Token 静态机检 + 原子规则断言（`rule_assertions`）Flash 穿帮审计 + 核心情节保护精修（`PROTECTED_STORY_BEATS`），只修穿帮和八股，不删爆点与钩子。
- **一键前置制片与 `AI-Canvas` 直连导入**
  - 一键编译脱水视听剧本、15 秒原生多切分镜、`4:5` 五格人物定妆板、场景四视图、中性灰道具、双平台音色选角与双方向 BGM 音乐包。

---

## 成品样章展示

仓库内置 1 篇由双维引擎端到端直出的 3 章脱敏样章（0 高危穿帮、全章盲读 `pass`）：

- [`examples/truth_weapon_sample.md`](./examples/truth_weapon_sample.md) —— 《真话武器》（`COMEDY_MISUNDERSTANDING_GROWTH × NOVICE_AWAKENING_GROWTH`，第 1～3 章完整正文）

---

## 快速开始

### 方式一：直接下载桌面端安装包（macOS & Windows）

前往 [GitHub Releases](https://github.com/Voinay/NovelWriter/releases) 下载对应平台安装包：

| 平台 | 架构 | 安装包格式 |
|---|---|---|
| **macOS** | Apple Silicon (M 系列芯片) | `*_aarch64.dmg` |
| **macOS** | Intel (x64) | `*_x64.dmg` |
| **Windows** | x64 | `*_x64_en-US.msi` 与 `*_x64-setup.exe` |

> **macOS 首次启动提示**：安装包采用免费临时签名（ad-hoc signing），若首次打开提示“无法验证开发者”，可执行 `xattr -cr "/Applications/NovelWriter Studio.app"` 或右键点击应用选择「打开」。
>
> **有声工坊依赖**：纯 `.mp3` 混音需要系统安装 `ffmpeg`（macOS 执行 `brew install ffmpeg`，Windows 执行 `winget install Gyan.FFmpeg`）。

### 方式二：源码启动桌面端

环境要求：**Node.js 22+**、**Rust (stable)**、**ffmpeg**（有声工坊用）及 Tauri 2 系统依赖。

```bash
cd desktop
npm install
npm run tauri dev
```

点击右上角 **「模型密钥」**，分别配置「写作与审计模型」「有声 TTS 与盲听」「全局代理与主网关 / 项目保存位置」（密钥按 `0600` 权限仅本地保存在 Rust 侧）。

### 方式三：运行 Python CLI（`nw`）

环境要求：**Python 3.11+**、[`uv`](https://docs.astral.sh/uv/) 及 `ffmpeg`。

```bash
# 1. 安装依赖
uv sync --extra dev

# 2. 配置接口与密钥
cp .env.example .env

# 3. 查看全部命令 Schema（Agent-First JSON 输出）
uv run nw schema

# 4. 一句话灵感直出前 3 章
uv run nw express my_novel --idea "我想写个凶宅试睡员轻喜剧，胆小惜命但能听见老家具吐槽前任房主。" --chapters 3

# 5. 续写、重写、机检、生成有声读物 (.mp3)、导出 AI-Canvas 资产包
uv run nw continue my_novel --chapters 3
uv run nw rewrite my_novel --chapter 2 --brief "收紧反派交锋节奏"
uv run nw audit my_novel
uv run nw audiobook my_novel --chapter 1 --provider fish --json
uv run nw export my_novel
```

---

## 本地开发与质量门禁

```bash
# Python 单元测试
uv run pytest -q

# Rust 单元测试与编译检查
cargo test --manifest-path desktop/src-tauri/Cargo.toml --lib
cargo check --manifest-path desktop/src-tauri/Cargo.toml --bins

# 桌面端代码规范门禁（全文件 <= 350 行、ESLint 零告警、TS 严格校验）与打包
cd desktop && npm run check && npm run build
```

更多架构与协议细节请参阅 [`ARCHITECTURE.md`](./ARCHITECTURE.md) 与 [`AGENTS.md`](./AGENTS.md)。

---

## 许可协议

本项目采用 **NovelWriter Studio Source-Available License**，完整条款见 [LICENSE](./LICENSE)。

允许学习、研究、内部使用、修改和集成使用。禁止未经授权的套壳销售、白标分发、源码转售、商业再分发及将本项目作为同类产品进行商业化。本项目当前并非 OSI 定义下的开源项目；如需商业授权，请联系版权方。

> ⭐ **开源计划：** 当本项目的 GitHub Stars 达到 **1,000（1k）** 时，项目自有代码将转用 **[MIT License（MIT 许可证）](https://opensource.org/license/mit)**，允许自由使用、修改、分发和商用，须保留版权声明和许可文本。在此之前，仍以 [LICENSE](./LICENSE) 中的当前许可条款为准。
