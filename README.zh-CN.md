<div align="center">

# NovelWriter Studio

**v3.2 双维精准分流商业连载小说引擎 & AI 漫剧/短剧前置制片工作台**

[English](./README.md) | 简体中文

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](./LICENSE)
[![Version](https://img.shields.io/badge/version-0.3.2-emerald.svg)](./pyproject.toml)
[![Desktop](https://img.shields.io/badge/Desktop-Tauri%202%20%2B%20Rust%20%2B%20React%2019-orange.svg)](./desktop)
[![Python](https://img.shields.io/badge/CLI-Python%203.11%2B-3776AB.svg)](./pyproject.toml)

</div>

---

NovelWriter 是一款开源、本地优先的**商业连载小说创作引擎与前置制片编译器**，同时提供 **Tauri 2 原生桌面端**（支持 `macOS Apple Silicon`、`macOS Intel`、`Windows MSI & EXE`）与 **Agent-First Python CLI（`nw`）**。

针对普通大模型写小说常见的“AI 八股味、设定说明书、跨章吃书、千书一面”四大痛点，NovelWriter v3.2 贯彻一条核心架构铁律：

> **创作做减法，校验放下游，程序护栏零负担。**

---

## 界面预览

### 1. 可折叠沉浸式连载阅读与质检台
![连载阅读台](./docs/screenshots/reader-stage.png)

### 2. 2×2 设定工坊与三档高概念设定卡
![设定工坊](./docs/screenshots/premise-studio.png)

### 3. 统一 OpenAI 兼容模型配置（Base URL + API Key + 一键拉取模型）
![模型配置](./docs/screenshots/llm-settings.png)

---

## 核心特性

- **v3.2 双维精准分流（`叙事引擎 × 开篇成长曲线`）**
  - **五大叙事引擎**：`COMEDY_MISUNDERSTANDING_GROWTH`（轻喜错位迪化）、`SLICE_COMEDY_RULE`（市井烟火轻喜）、`SPECTACLE_ACTION`（高燃奇观）、`MYSTERY_RULE_HORROR`（规则怪谈悬疑）、`EMOTION_COUNTERATTACK`（强情绪逆袭）。
  - **四类开篇曲线**：`NOVICE_AWAKENING_GROWTH`（初阶 1 级笨拙觉醒+有趣升级）、`SLICE_COMEDY_DISCOVERY`（荒诞试错+急刹车）、`SLICE_MANAGEMENT`（两界经营+人情余味）、`VETERAN_DIRECT_ACTION`（高手直接入局）。
  - 跨端共享唯一真相源（[`shared/writing_rules/`](./shared/writing_rules/)），Python 与 Rust 双端完全对齐。
- **2×2 设定工坊 + 静默红队 5 毒刺排雷**
  - 一句话脑洞即可生成「稳健 / 黄金异化 / 脑洞破圈」3 档差异化设定卡，内置跨界防坍塌种子池，支持“换一批”自动排除旧种子。
  - 选卡后自动执行 5 维度逻辑漏洞排雷，直接注入故事圣经。
- **下游硬核连续性审计与核心情节保护精修**
  - **零 Token 静态机检**：精准拦截 AI 套话、百科旁白、镜头词、散落英文、微动作复读与纯名词报幕段（不误杀正常短促动作句）。
  - **原子规则断言（`rule_assertions`）+ Flash 穿帮审计**：逐条核对能力边界、物理空间方位、合同/未到账算术、跨章岗位名词与配角口癖复读，内置合法背景白名单与自相矛盾误报过滤。
  - **核心情节保护精修（`PROTECTED_STORY_BEATS`）**：只修穿帮和八股，绝不删毁社死爆点、情感台词与章末强钩。
- **统一 OpenAI 兼容接入（对齐 AI-Canvas 极简体验）**
  - 填一个 `Base URL` + `API Key` + 模型名即可开箱即用，原生兼容 **OpenAI、DeepSeek、通义千问 (DashScope)、Google Gemini、OpenRouter、Ollama、vLLM、OneAPI / NewAPI** 等一切 OpenAI 兼容网关。
  - 桌面端内置 6 大主流厂商一键预设、Rust 侧 `/models` 一键拉取模型列表与 `0600` 本地密钥隔离，同时兼容高级多厂商混合路由。
- **一键前置制片与 `AI-Canvas` 零接触导入**
  - 将小说正文一键编译为脱水视听剧本、15 秒原生多切分镜、`4:5` 五格人物定妆板、场景四视图、中性灰道具、双平台音色选角与双方向 BGM 音乐包。
  - 直接导出原生 `.aicanvas` 与 `.aicassets` 归档包，无缝导入 [`AI-Canvas-tauri`](https://github.com/Tenney95/AI-Canvas-tauri)。

---

## 成品样章展示

仓库内置 1 篇由 v3.2 双维引擎端到端直出的 3 章脱敏样章（0 高危穿帮、全章盲读 `pass`）：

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

### 方式二：源码启动桌面端

环境要求：**Node.js 22+**、**Rust (stable)** 及 Tauri 2 系统依赖。

```bash
cd desktop
npm install
npm run tauri dev
```

打开右上角 **「模型与密钥」** → 点选任意厂商预设（OpenAI / DeepSeek / Qwen / Gemini / OpenRouter / Ollama）→ 粘贴 `API Key` → 点击 **「拉取模型」** 选择模型并保存即可创作。

### 方式三：运行 Python CLI（`nw`）

环境要求：**Python 3.11+** 与 [`uv`](https://docs.astral.sh/uv/)。

```bash
# 1. 安装依赖
uv sync --extra dev

# 2. 配置统一 OpenAI 兼容接口与密钥
cp .env.example .env
# 编辑 .env 填写 LLM_BASE_URL、LLM_API_KEY 与 SLOT_REASONING / SLOT_PROSE / SLOT_FAST

# 3. 查看全部命令 Schema（Agent-First JSON 输出）
uv run nw schema

# 4. 一句话灵感直出前 3 章
uv run nw express my_novel --idea "我想写个凶宅试睡员轻喜剧，胆小惜命但能听见老家具吐槽前任房主。" --chapters 3

# 5. 续写、重写、机检、导出 AI-Canvas 资产包
uv run nw continue my_novel --chapters 3
uv run nw rewrite my_novel --chapter 2 --brief "收紧反派交锋节奏"
uv run nw audit my_novel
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

## 开源协议

本项目基于 [MIT License](./LICENSE) 开源。
