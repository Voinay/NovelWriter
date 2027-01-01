<div align="center">

# NovelWriter Studio

简体中文 | [English](./README.en.md)

[![GitHub Stars](https://img.shields.io/github/stars/Voinay/NovelWriter?style=flat&label=Star%20on%20GitHub)](https://github.com/Voinay/NovelWriter/stargazers)
[![Download](https://img.shields.io/badge/Download-Mac%20%26%20Windows-2563eb.svg)](https://github.com/Voinay/NovelWriter/releases/latest)
[![License](https://img.shields.io/badge/license-source--available-f59e0b)](./LICENSE)
[![Desktop](https://img.shields.io/badge/Desktop-Tauri%202%20%2B%20Rust%20%2B%20React%2019-orange.svg)](./desktop)
[![Python](https://img.shields.io/badge/CLI-Python%203.11%2B-3776AB.svg)](./pyproject.toml)

</div>

**从一句灵感写到连载、独立短片、有声书与 AI-Canvas 制片工程。**

NovelWriter Studio 是一款本地优先的创作与前置制片工具。你可以专心写完一部长篇连载，也可以从一句话直接启动零章节**独立短片工作台**（创意盲选 → 剧本 → 导演自主分镜与定妆连线 → 字幕/音轨时间线），或把喜欢的角色签为常驻演员跨作品出演，一键导出 `.aicanvas` 交给 [AI-Canvas](https://github.com/Tenney95/AI-Canvas-tauri) 生成画面与成片。

[快速开始](#快速开始) · [阅读样章](./examples/truth_weapon_sample.md) · [桌面安装包](https://github.com/Voinay/NovelWriter/releases/latest)

> 下文介绍当前源码。已发布安装包的功能以对应版本说明为准。新截图中的《灯塔值班室》是虚构示例，内容用于展示操作界面。

![剧本与分镜台，左侧安排三个视频任务，右侧对齐配乐和角色音色](./docs/screenshots/script-studio.png)

## 你可以从哪里开始

| 想做什么 | 从这里开始 | 能带走什么 |
|---|---|---|
| 零门槛逛示例、找感觉 | **顶栏「灵感示例」** | 6 套多题材虚构示例（含插画与样稿），一键带入立项 |
| 写新书或续写长篇 | ① 立项 → ② 小说 | 设定集、章节、盲读审校、差异改稿与修订历史 |
| **直接拍一支独立短片 / 品牌故事** | **① 立项 → 短片工作台（零章节）** | **单/双案创意、匿名盲选、剧本、导演分镜、母图连线与 `.aicanvas`** |
| 用固定演员演新故事 | IP 资产库 → ① 立项 | 演员履历、跨作品选角、定妆室和本剧角色设定 |
| 做节日短片、周边故事或品牌合作 | ① 立项 → 单 IP 短篇与推广 | 创作简报、候选稿、已选版本或纯宣发文案 |
| 录制多角色有声书与管理配乐 | ④ 资产 → ⑤ 有声 | 角色参考音、逐句表演、本地导入/多版本锁定配乐与章节 MP3 |
| 把长篇故事改成短剧 | ③ 剧本 → ④ 资产 → ⑥ 总览 → ⑦ 导出 | 分集剧本、时长控制、分镜、多模型提示词和制作工程 |

## 独立短片工作台：从一句话到可拍的 AI-Canvas 交付包

无需先写小说章节，直接在立项页进入**短片工作台**（也支持从已有 IP 或商业简报打开），与常规小说路径完全隔离：

- **创意与匿名选稿**：支持原稿直用（零模型调用）、单稿快出或双案对照，可选乱序匿名推荐（支持并列、全拒、人工手选、改稿与撤选，绝不静默代选），完整保留原话、附件素材与创作授权边界（开放 / 有限 / 保真）。
- **剧本、时长与导演自主选材**：支持自动 / 参考 / 上限 / 精确时长目标；创作技法按岗位自动过滤（创意/编剧与导演各司其职）；导演自主声明核心资产与同主体共用编号多态状态（如拆轮前后、昼夜光影），画外声与在场陈设不污染定妆表；本地 0ms 确定性体检实时拦截超时单镜与锁态冲突。详见[短片导演选材与交付预检](./docs/short-film-references.md)。
- **核心视觉交付与母图连线**：支持自定义画幅（`16:9`、`9:16` 等）、通用视觉风格四级继承与显式覆盖（显式覆盖 > 继承项目已有风格 > 原话显式视觉线索 > 无强制风格，绝不强锁写实母风格）、角色/场景/道具身份资料保真，并在 `Canvas[0]` 自动生成同主体多态母图依赖连线（`right → left` + `@drama` 图生图锚点），导入 AI-Canvas 后直接先出母图再图生图改状态。
- **字幕、音效配乐时间线与多模型预检**：完整保留商业叠字/落版文案、配乐卡点与四视频模型（MiniMax H3、Seedance 2.0/2.5、Alibaba HappyWan）离线预检，交付前核对版本与哈希，防止过期稿错发。

## 写小说，从开篇到逐段改稿

从一句话试写多个开篇方向、直接套用内置**灵感示例**，或导入已有章节。确定方向后，沿用人物、世界规则和章节记录。长篇连载可以做盲读、查前后矛盾、检查重复句式和投稿用字。

选中不满意的一段，说明想怎样改，对照差异逐项采纳。内置 **30 项通用创作技能** + **28 项短片专项技法**（14 项工艺技法 + 14 项题材/作品技法，按岗位自动过滤），也支持自定义导入与文本提炼。

![小说审读台与文风检查](./docs/screenshots/reader-stage.png)

<details>
<summary>查看开篇方案与技能库</summary>

![开篇设定方案](./docs/screenshots/premise-studio.png)

![技能库与分类筛选](./docs/screenshots/skills-library.png)

</details>

## 选演员，或邀请故事里的人物

书架管理作品。**IP 资产库**单独管理你收录的作品和签约演员。普通小说和短剧可以跳过选角，也可以在立项时跨作品邀请多人，选择只选角或为演员写戏。

比如清禾在《灯塔值班室》里饰演江岚。邀请**清禾**，可以让她在新剧里演船长。邀请**江岚本人**，则让守塔人带着原来的身份来客串。定妆时再决定沿用哪张形象、是否保留本剧声音。详见[演员、选角与定妆室](./docs/renderlab-lite.md)。

![清禾的演员履历，展示三个角色及邀请本人入口](./docs/screenshots/actor-profile.png)

## 围绕同一个 IP 创作不同作品

选定人物、场景和道具，写清必须保留的情节、时长和声音要求。做商业合作时，还能记录商品素材、必露卖点、禁用表述和授权范围。可先建草稿，再比较多个方案、修订和批准选稿。纯宣发文案可独立交付。对外发布前仍需人工核对素材授权和商业表述。

![单 IP 短篇与推广，使用同一组人物和道具策划节日短片](./docs/screenshots/ip-story.png)

## 从剧本到镜头，先决定观众看到什么

小满说「这封信，寄了二十年」时，画面可以从她的脸切到邮戳，再看江岚把空椅子拉开。**一次视频生成可以包含多个摄影镜头**。按动作和对白安排时长，每次最多 15 秒，模型上限更低时按更低值执行。

在页首的分镜台可以逐段改提示词、检查接力关系、对齐配乐和查看角色音色。制作前到总览核对人物换装、场景状态和道具。

- **H3 实验选项与时长控制**。选择 MiniMax H3 和原生音画同步后，可开启「剧本先行 · 导演分镜」及 v2 逐镜拼装（两项默认关闭），支持自动、上限与精确时长目标、余量排镜与统一两层纠错。可选动作对时会单独请求模型。v2 的原模型纠错可关闭，开启时每集最多追加两次请求，可能计费。详见[剧本先行与 H3 分镜](./docs/screenplay-first.md)与[编导时长调整与离线复验](./docs/duration-offline-verification.md)。
- **换模型前**。可为缺少提示词的任务补齐其他模型版本，保留已有主稿。仍需核对目标模型的参考素材、时长和对白。

![总览画布里的角色、场景和资产关系](./docs/screenshots/production-board.png)

## 把文字做成有声书，并统一管理配乐版本

- **多角色有声工坊**：按角色分配音色，先听短版或按全文分句合成。某句表演不合适时可以单句重读，调整停顿、拟音与背景音乐，最后混成章节 MP3。支持本地 Breeze、Fish Audio、豆包、Qwen 等语音服务。
- **本地音乐导入与多版本锁定**：支持导入本地 `MP3 / WAV / M4A / AAC / FLAC / OGG`（单文件 ≤ 50 MB）或接入 HappyShrimp 官网配乐，按曲轨分别试听、**选用并锁定交付版本**（缺文件或哈希变化自动中止导出，防误发旧版），并支持独立歌曲工程。详见[导入音乐与选择交付版本](./docs/music-versions.md)与[HappyShrimp 接入说明](./docs/happyshrimp-integration.md)。

![有声书逐句精修、重读与拟音](./docs/screenshots/audiobook-editor.png)

<details>
<summary>查看有声工坊、音色和音乐工作区</summary>

![多角色有声工坊](./docs/screenshots/audiobook-studio.png)

![角色音色与参考音](./docs/screenshots/voice-studio.png)

![配乐方向与主题曲](./docs/screenshots/bgm-music-studio.png)

</details>

## 交付给 AI-Canvas 或其他制作工具

| 交付方式 | 适合的场景 |
|---|---|
| 标准通用包 | 把文本、分镜和已选素材交给剪辑师或其他工具 |
| 本地独立工程 | 同一台电脑上用 AI-Canvas 打开 `project.aicproj`。移动时保留整个目录，包括隐藏的 `.aicanvas/project.db` 和素材。每次创建独立副本 |
| 归档与同步 | 跨设备交付 `.aicanvas` 与 `.aicassets`。已有工程先确认关联目标，再同步更新 |

[本地工程与归档](./docs/ai-canvas-native.md)说明了两种交接方式。桌面端的[自动后期](./docs/auto-post.md)默认关闭，启用后需授权 AI-Canvas 本机 MCP 连接；各段成片就绪后可按故事声场、自然尾音与静默留白装配空时间线，手工剪过的时间线自动停止覆盖。底层文件与归档操作均在异步队列执行，支持慢盘/离线盘只读探测熔断、流式打包与原子发布。

![导出中心里的通用包、本机工程、归档和自动后期选项](./docs/screenshots/export-hub.png)

## 选择写作模型与思考强度

可以按任务配置 API，也可以连接 ChatGPT 或 Google 写作账号，手动选择「用于写作」。支持按模型与接入协议精细配置**思考强度（Thinking Effort）**（覆盖 GPT-6.2/6.3、Gemini 4、Claude 4.6、Qwen4-Max、DeepSeek V4 等），既可全局默认也可按职能单独覆写，且绝不静默降档或切换强度。详见[模型思考强度](./docs/thinking-effort.md)。项目保存在本机，使用远程模型会把相关内容发给所选服务，并可能消耗额度。语音、音乐和 Python CLI 各自配置。

![模型中心的账号写作入口和 API 配置](./docs/screenshots/llm-settings.png)

---

## 快速开始

### 方式一：直接下载桌面端安装包（macOS & Windows）

前往 [GitHub Releases](https://github.com/Voinay/NovelWriter/releases) 下载对应平台安装包：

| 平台 | 架构 | 安装包格式 |
|---|---|---|
| **macOS** | Apple Silicon (M 系列芯片) | `*_aarch64.dmg` |
| **macOS** | Intel (x64) | `*_x64.dmg` |
| **Windows** | x64 | `*_x64_en-US.msi` 与 `*_x64-setup.exe` |

> **macOS** 首次打开前，请确认安装包来源并按系统提示操作。
>
> **有声工坊依赖**：纯 `.mp3` 混音需要系统安装 `ffmpeg`（macOS 执行 `brew install ffmpeg`，Windows 执行 `winget install Gyan.FFmpeg`）。

### 方式二：源码启动桌面端

环境要求：**Node.js 22+**、**Rust (stable)**、**ffmpeg**（有声工坊用）及 Tauri 2 系统依赖。

```bash
cd desktop
npm install
npm run tauri dev
```

打开右上角「模型密钥」，按需设置模型、语音和音乐服务。可在全局设置调整代理、项目目录与 AI-Canvas 路径。

#### 用 ChatGPT 或 Google 账号写作

1. 打开 **设置 → 模型中心**。ChatGPT 需要支持 [App Server](https://learn.chatgpt.com/docs/app-server) 的官方 `codex`，Google 需要支持 [ACP](https://antigravity.google/docs/ide/extensions/acp/) 的官方 `agy`。若未检测到程序，请将原生可执行文件所在目录加入 PATH 并重启桌面端。
2. 选择 **登录 ChatGPT** 或 **连接 Google**，按需在系统浏览器授权。ChatGPT 使用 NovelWriter 独立的登录目录。Google 可复用本机 agy 的系统登录。仅登录不会更换写作模型。
3. 选好账号下的模型，点击 **用于写作**。正文、推理、快速处理和资产审校统一使用该模型，独立概率评分暂停。任务文本会发给所选服务，使用账号套餐额度。语音合成、音乐和 Python CLI 保持各自配置。

**断开连接** 只停用本软件的连接，其他应用的登录会保留。授权失效、额度不足或断开时不会自动调用 API Key。要恢复原有的职能分配，点击 **切回 API 配置**。

#### 用 HappyShrimp 官网账号生成配乐（非官方接入）

> **非官方客户端声明**：NovelWriter Studio 的 HappyShrimp 音乐接入为**非官方客户端实现**，使用与官方 CLI 0.1.0 相同的系统浏览器 PKCE 本机回环授权流程（`http://127.0.0.1:<port>/callback`），**可能随官方接口或协议更新而失效**。使用前请遵守 HappyShrimp 官网用户协议。

1. 打开 **设置 → 有声 TTS 与盲听 → HappyShrimp 官网账号**，或在 **④ 资产 → 配乐 → 单曲生曲弹窗 → HappyShrimp 官网** 中选择国内站（`happyshrimp.cn`）或海外站（`happyshrimp.ai`），点击 **登录 HappyShrimp**。
2. 应用通过系统默认浏览器打开官网授权页，由你登录**自己的官网账号**，消耗**本人官网会员额度与积分**（不依赖本机安装官方 CLI，不使用阿里云百炼 API Key，不内置任何共享账号或官方 CLI 二进制）。
3. 令牌仅保存在本机系统安全存储中（macOS Keychain / Windows DPAPI / Linux Secret Service），不写入日志、不提交 Git；退出登录时立即清空本地令牌。由于回环回调仅限 `127.0.0.1/localhost`，此流程仅适用于原生桌面端，不适用于纯托管网页应用。
4. 生成音乐前强制执行免费报价并由你明确确认总积分（内置客户端积分上限保护与余额预检，且绝不静默重试提交接口）。完成后可直接下载 MP3 / WAV 到当前项目 `drama/music/` 并一键入库 ⑤ 有声工坊 BGM 库。

### 方式三：运行 Python CLI（`nw`）

环境要求：**Python 3.11+**、[`uv`](https://docs.astral.sh/uv/) 及 `ffmpeg`。

导出使用桌面端的 Rust 引擎。从源码运行需要 Cargo，并先在本机准备好 Rust 依赖。下方的创作与语音命令可能产生费用，可先用 `--dry-run --json` 预检。

```bash
# 1. 安装依赖
uv sync --extra dev

# 2. 配置接口与密钥
cp -n .env.example .env

# 3. 查看全部命令 Schema（Agent-First JSON 输出）
uv run nw schema --json
uv run nw schema export --json

# 4. 一句话灵感直出前 3 章
uv run nw express my_novel --idea "我想写个凶宅试睡员轻喜剧，胆小惜命但能听见老家具吐槽前任房主。" --chapters 3

# 5. 续写、重写、机检、生成有声读物 (.mp3)、导出 AI-Canvas 资产包
uv run nw continue my_novel --chapters 3
uv run nw rewrite my_novel --chapter 2 --brief "收紧反派交锋节奏"
uv run nw audit my_novel
uv run nw audiobook my_novel --chapter 1 --provider fish --json
uv run nw export my_novel --json
# 如需本地直开工程，改用
# uv run nw export my_novel --native-project --json
```

---

## 本地开发与质量门禁

```bash
# Python 单元测试
uv run pytest -q

# Rust 单元测试与归档集成测试
cargo test --manifest-path desktop/src-tauri/Cargo.toml --tests
cargo check --manifest-path desktop/src-tauri/Cargo.toml --bins

# 桌面端代码规范门禁（全文件 <= 360 行、ESLint 零告警、TS 严格校验）与打包
cd desktop && npm run check && npm run build
```

更多架构与协议细节请参阅 [`ARCHITECTURE.md`](./ARCHITECTURE.md) 与 [`AGENTS.md`](./AGENTS.md)。

---

## 许可协议

本项目采用 **NovelWriter Studio Source-Available License**，完整条款见 [LICENSE](./LICENSE)。

允许学习、研究、内部使用、修改和集成使用。禁止未经授权的套壳销售、白标分发、源码转售、商业再分发及将本项目作为同类产品进行商业化。本项目当前并非 OSI 定义下的开源项目。如需商业授权，请联系版权方。

> ⭐ **开源计划** 当本项目的 GitHub Stars 达到 **1,000（1k）** 时，项目自有代码将转用 **[MIT License（MIT 许可证）](https://opensource.org/license/mit)**，允许自由使用、修改、分发和商用，须保留版权声明和许可文本。在此之前，仍以 [LICENSE](./LICENSE) 中的当前许可条款为准。
