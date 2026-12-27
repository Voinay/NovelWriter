<div align="center">

# NovelWriter Studio

**商业连载小说创作引擎 · 15 项分类 Skills 与降 AI 味精校 · 纯 `.mp3` 有声读物工坊 · `AI-Canvas` 零配置前置制片工作台**

简体中文 | [English](./README.en.md)

[![GitHub Stars](https://img.shields.io/github/stars/Voinay/NovelWriter?style=flat&label=Star%20on%20GitHub)](https://github.com/Voinay/NovelWriter/stargazers)
[![Download](https://img.shields.io/badge/Download-Mac%20%26%20Windows%20v0.5.3-2563eb.svg)](https://github.com/Voinay/NovelWriter/releases/latest)
[![License](https://img.shields.io/badge/license-source--available-f59e0b)](./LICENSE)
[![Version](https://img.shields.io/badge/version-0.5.3-emerald.svg)](./pyproject.toml)
[![Desktop](https://img.shields.io/badge/Desktop-Tauri%202%20%2B%20Rust%20%2B%20React%2019-orange.svg)](./desktop)
[![Python](https://img.shields.io/badge/CLI-Python%203.11%2B-3776AB.svg)](./pyproject.toml)

</div>

> ⭐ **开源计划：** 当本项目的 GitHub Stars 达到 **1,000（1k）** 时，项目自有代码将转用 **[MIT License（MIT 许可证）](https://opensource.org/license/mit)**，允许自由使用、修改、分发和商用，须保留版权声明和许可文本。在此之前，仍以 [LICENSE](./LICENSE) 中的当前许可条款为准。

---

NovelWriter 是一款源码可用、本地优先的**商业连载小说创作引擎、多角色有声读物工坊与 AI 漫剧前置制片编译器**，同时提供 **Tauri 2 原生桌面端**（支持 `macOS Apple Silicon`、`macOS Intel`、`Windows MSI & EXE`）与 **Agent-First Python CLI（`nw`）**。

针对大模型写小说常见的“AI 八股味、设定说明书、跨章吃书、千书一面、导出到视频工具还要手工配半天”五大痛点，NovelWriter 贯彻一条核心架构铁律：

> **创作做减法，校验放下游，程序护栏零负担，下游出片零配置。**

---

## 七大平级创作工作区一览

| 工作区 | 核心定位 | 关键能力 |
|---|---|---|
| **① 开篇** | 2×2 设定工坊与立项台 | 一句话灵感生成「稳健 / 黄金异化 / 脑洞破圈」三档设定卡 + 红队 5 毒刺排雷 + 故事圣经编译 |
| **② 小说** | 连载审读、降 AI 味与导演改向台 | 沉浸宽屏阅读、Decision 四维盲读、Flash 穿帮审计、**0–10 量化 AI 味体检、一键去 AI 味、投稿错别字/敏感词校对** |
| **③ 剧本** | 视听分镜与多模型视频提示词台 | 脱水视听剧本、自适应 15 秒电影小说化分镜、**一次直出 Alibaba HappyWan / MiniMax H3 / Seedance 2.0 & 2.5 四套原生提示词** |
| **④ 资产** | 角色 · 场景道具 · 音色 · 音乐工坊 | `4:5` 五格定妆与防跑偏同人换装、16:9 场景四视图（含父子空间延续）与同景变体、**核心道具自动去重收敛**、按书定制旁白与多语种音色锁定、**云端/本地 BGM 与人声 OST** |
| **⑤ 有声** | 多角色有声读物工坊（纯 `.mp3`） | 完整原文无损拆句、五大 TTS 引擎（含本地 Breeze-TTS-2 / Fish Audio / 豆包）、单句重读秒换整章、五档智能拟音对齐 |
| **⑥ 总览** | 全剧资产定妆与音色总览画布 | 1:1 预演 `AI-Canvas`「00 · 全剧资产定妆与音色总览」全部定妆卡、换装、场景变体、道具、锁定声纹与视频分镜 |
| **⑦ 导出** | 独立交付 & `AI-Canvas` 直连同步中心 | 四大松耦合通用交付包 + **`AI-Canvas` v4 零配置直出同步**（自定义应用路径、一键唤起、`SH01..SH06` 标准分镜组与 `@drama` 音画自动补全） |

---

## 核心功能亮点

### 1. 创作者 Skills 技能库（15 项 5 大分类内置 + 本地导入 + 从小说提炼）
- **15 项精选内置 Skills（5 大分类 × 每类 3 项）**：支持按「来源（内置 / 导入 / 提炼）× 分类（立项架构 / 情节钩子 / 文笔情绪 / 去 AI 味与过审 / 漫剧分镜）」筛选与分组浏览：
  - **立项架构**：世界观铁律与后果链推导 · 立体人物弧光与反派阶梯 · 金手指上限与升级成本控制
  - **情节钩子**：强钩子与章末反转节奏 · 爽点闭环、围观拍与防中段疲软 · 反转布局与悬疑证据链
  - **文笔情绪**：潜台词与活人对白精修 · 情绪外化与场景五感落地 · 轻喜剧反差与吐槽节奏
  - **去 AI 味与过审**：深度去 AI 味与活人质感（降 AI 率） · 网文投稿错别字与敏感词过审精校 · 短篇盐选与强情绪付费卡点
  - **漫剧分镜**：影视机位调度与空间连续性 · 漫剧打戏导演与动作因果 · 漫剧视觉化节拍与情绪留白镜头
- **零开销铁律**：支持按单部作品独立勾选启用或设为新书默认，**未启用时 0 Token 注入**；支持一键导入个人 Markdown / 完整 Skill 目录（含 `references/`），或直接从自己写好的爆款章节中 **LLM 反向提炼专属文风 Skill**。

### 2. 校准级降 AI 味引擎 & 投稿前过审精校闭环
- **0 成本确定性 AI 味量化体检（0–10 分）**：
  - **先剥离引号内角色台词，再扫描叙述文本**，杜绝误伤活人口语；
  - 覆盖 7 类实战网文语料校准的高危漏网模式（叙述破折号过密、音量反差腔、否定排比、反序对比 `是A不是B`、章末预告/命运齿轮腔、套式身体反应聚集、报告式推导链）；
  - 同步监测**句长标准差**、**3–5 句均匀段落占比**，并内置**防“电报体”过度精炼护栏**，避免去 AI 味改过头变成干瘪碎句。
- **一键降 AI 味精修（轻度保原貌 / 深度去 AI 味）**：自动备份历史快照（可 1 秒回滚），保留全部核心剧情与伏笔，完成后实时展示 **改前 vs 改后 AI 味指数对照**。
- **投稿前错别字与敏感词体检**：支持 `通用 / 番茄 / 起点 / 知乎盐选` 四档平台规范，严格校验原文存在后输出错别字清单并支持**一键替换进正文**，同时做启发式敏感词/真实品牌/正文体例避雷提示。

### 3. 双维精准分流连载引擎 & 长篇防吃书升级
- **双维精准分流（`5 大叙事引擎 × 4 类开篇成长曲线`）**：覆盖轻喜错位迪化、市井烟火轻喜、高燃奇观、规则怪谈悬疑与强情绪逆袭，Python 与 Rust 共享唯一真相源（[`shared/writing_rules/`](./shared/writing_rules/)）。
- **防章首雷同与高光瞬间锚点**：每章细纲显式指定不同的章首切入方式（`chapter_entry_mode`）、呼吸节奏档位（`pacing_mood`）与最该被记住的 1 个可见高光瞬间（`signature_visual_moment`）。
- **长篇伏笔与爽点升级追踪**：每 3 章自动维护滚动硬账本 + `PROTECTED_STORY_BEATS` 核心情节保护锁；续写批次规划时自动提醒**已悬置 ≥ 4 章的超期未收伏笔**并追踪上一轮爽点量级，防忘坑、防爽点原地踏步。

### 4. 云端 / 本地 BGM 与角色人声 OST 音乐工坊（`④ 资产 · 音乐`）
- **双创意方向（方向 A & 方向 B）**：一键生成纯器乐循环底床、带 `-16dB` 闪避/喜剧急停的剧情卡点音乐，以及绑定角色锁定声纹的**角色人声主题曲（OST）**。
- **云端 + 本地音乐引擎自由接入**：支持自定义云端音乐连接（Suno `chirp-v6` / MiniMax Music `2.0 / 2.5` 等）与本地部署音乐引擎（如 ACE-Step），支持预览适配词、单曲一键生成、本地试听及一键入库为有声读物 BGM。

### 5. 多角色有声读物工坊（纯 `.mp3`，`⑤ 有声`）
- **完整原文一字不删模式（默认）& 60 秒精编试听**：确定性无损拆句器区分旁白、对话、内心独白、独立拟声词纯音效直替与角色短反应。
- **五大 TTS 引擎**：
  - **本地 Breeze-TTS-2**（零云端推理成本，完整支持自然语言捏音色 / `cfg_scale=1.0` 零漂移纯克隆 / 轻量演技微调，自动衔接 ④ 锁定 `.wav` 参考音）；
  - **Fish Audio**（支持 `$0` 免费 `s3-pro-free`、在线中文音色表、按 ID 查名与跨项目收藏）、**火山豆包 Seed-TTS 3.0**（国内直连免代理）、**阿里百炼 Qwen TTS**、**自定义 OpenAI 兼容 TTS**（CosyVoice / IndexTTS / Kokoro / 硅基流动）。
- **专业精修与智能拟音**：单句试听、同音色换种子重读（`🔄 重读`）并 0 算力重混回整章；光标拆行/合并、18 项情绪标签、自然呼吸感母带混音与**五档智能对齐物理拟音库**（`智能 / 句首 / 句中 / 句尾 / 纯音效`）。

### 6. `AI-Canvas` v4 零配置直出闭环（`⑥ 总览` + `⑦ 导出`）
- 与 [`AI-Canvas-tauri`](https://github.com/Tenney95/AI-Canvas-tauri) 深度融合，导入即可直接开始生图、生视频，无需繁琐手工配置：
  - **「00 · 全剧资产定妆与音色总览」画布**：含 `4:5` 五格人物定妆、自带外形性别锚点的同人换装（显式勾选道具参考）、16:9 场景四视图（自动延续母场景建筑材质）与纯正向 2×2 景变、自动去重后的 `#808080` 核心道具（同道具状态变体按需开启防刷屏）与角色锁定参考音轨；
  - **分集画布直通工作台**：每段 15 秒视频自动封装标准 `SH01..SH06` 分镜分组节点与完整富分镜表（含景别/运镜/对白/环境音与 `@drama` 胶囊，支持在导出中心切换 HappyWan / H3 / Seedance 提示词版本）；
  - **模型中心 1→10 线性向导 + 真 SSE 流式生成 + 一键同步**：支持任意官方/中转/本地接口自由组池复用并与 `.env` 双向同步，内建实时运行日志抽屉与 `archive_v4` 花名册历史 ID 保护。

---

## 界面预览

### 1. 连载审读台：Decision 盲读 + AI 味量化体检、一键去 AI 味与投稿校对（`② 小说`）
![连载阅读与 AI 味体检](./docs/screenshots/reader-stage.png)

### 2. 创作者 Skills 技能库：15 项 5 大分类内置模板 + 本地导入与小说提炼
![创作 Skills 技能库](./docs/screenshots/skills-library.png)

### 3. 2×2 设定工坊与三档高概念设定卡（`① 开篇`）
![设定工坊](./docs/screenshots/premise-studio.png)

### 4. 双方向 BGM 配乐与角色人声主题曲（OST）生成工坊（`④ 资产 · 音乐`）
![BGM 与人声 OST 工坊](./docs/screenshots/bgm-music-studio.png)

### 5. 多语种角色音色库与本地 Breeze 定妆参考音（`④ 资产 · 音色`）
![角色音色库](./docs/screenshots/voice-studio.png)

### 6. 多角色有声读物工坊：五大 TTS 引擎与一键纯 `.mp3`（`⑤ 有声`）
![有声读物工坊](./docs/screenshots/audiobook-studio.png)

### 7. 有声专注精修台：单句重读与五档智能物理拟音对齐（`⑤ 专注模式`）
![有声精修与拟音](./docs/screenshots/audiobook-editor.png)

### 8. 全剧资产定妆与音色总览画布（`⑥ 总览`，1:1 预览 `AI-Canvas` 母版画布）
![资产定妆总览画布](./docs/screenshots/production-board.png)

### 9. 独立交付包与 `AI-Canvas` 零配置直连同步中心（`⑦ 导出`）
![导出与 AI-Canvas 同步中心](./docs/screenshots/export-hub.png)

### 10. 多协议五大职能模型路由、有声/音乐引擎与全局代理配置中心
![模型与代理配置](./docs/screenshots/llm-settings.png)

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

点击右上角 **「设置（钥匙图标）」**，按需配置「模型路由与密钥」「有声 TTS 与音乐引擎」「全局代理 / 项目保存位置 / 自定义 AI Canvas 路径」（密钥按 `0600` 权限仅本地保存在 Rust 侧）。

#### 用 ChatGPT 或 Google 账号写作

1. 打开 **设置 → 模型中心**。ChatGPT 需要支持 [App Server](https://learn.chatgpt.com/docs/app-server) 的官方 `codex`，Google 需要支持 [ACP](https://antigravity.google/docs/ide/extensions/acp/) 的官方 `agy`。若未检测到程序，请将原生可执行文件所在目录加入 PATH 并重启桌面端。
2. 选择 **登录 ChatGPT** 或 **连接 Google**，按需在系统浏览器授权。ChatGPT 使用 NovelWriter 独立的登录目录。Google 可复用本机 agy 的系统登录。仅登录不会更换写作模型。
3. 选好账号下的模型，点击 **用于写作**。正文、推理、快速处理和资产审校统一使用该模型，独立概率评分暂停。任务文本会发给所选服务，使用账号套餐额度。语音合成、音乐和 Python CLI 保持各自配置。

**断开连接** 只停用本软件的连接，其他应用的登录会保留。授权失效、额度不足或断开时不会自动调用 API Key。要恢复原有的职能分配，点击 **切回 API 配置**。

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

# Rust 单元测试与归档集成测试
cargo test --manifest-path desktop/src-tauri/Cargo.toml --lib
cargo test --manifest-path desktop/src-tauri/Cargo.toml --test aicanvas_voice_export
cargo check --manifest-path desktop/src-tauri/Cargo.toml --bins

# 桌面端代码规范门禁（全文件 <= 360 行、ESLint 零告警、TS 严格校验）与打包
cd desktop && npm run check && npm run build
```

更多架构与协议细节请参阅 [`ARCHITECTURE.md`](./ARCHITECTURE.md) 与 [`AGENTS.md`](./AGENTS.md)。

---

## 许可协议

本项目采用 **NovelWriter Studio Source-Available License**，完整条款见 [LICENSE](./LICENSE)。

允许学习、研究、内部使用、修改和集成使用。禁止未经授权的套壳销售、白标分发、源码转售、商业再分发及将本项目作为同类产品进行商业化。本项目当前并非 OSI 定义下的开源项目；如需商业授权，请联系版权方。

> ⭐ **开源计划：** 当本项目的 GitHub Stars 达到 **1,000（1k）** 时，项目自有代码将转用 **[MIT License（MIT 许可证）](https://opensource.org/license/mit)**，允许自由使用、修改、分发和商用，须保留版权声明和许可文本。在此之前，仍以 [LICENSE](./LICENSE) 中的当前许可条款为准。
