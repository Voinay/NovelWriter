# HappyShrimp 官网账号接入现状、联调实测与参数控制手册（供 NovelWriter & Astra 深化优化）

> **非官方客户端声明**：NovelWriter Studio 中的 HappyShrimp 接入属于**非官方客户端实现**，复刻官方 CLI 0.1.0 的系统浏览器 PKCE 本机回环授权与网关协议（`127.0.0.1:<port>/callback`），由用户登录自己的 HappyShrimp 官网账号并消耗**本人官网会员额度与积分**。不依赖本机安装官方 CLI，不使用阿里云百炼 API Key，不内置任何共享账号或官方 CLI 二进制。协议可能随官方更新失效，使用前请遵守 HappyShrimp 官网用户协议。

---

## 一、已完成内容与代码架构总览

目前已完整交付 **第一阶段 MVP**（桌面端 Tauri 2 + Rust + React 19），并通过自动化单测、Mock 网关集成测试与**真实国内站端到端联调**。

### 1. Rust 核心模块（`desktop/src-tauri/src/happyshrimp/`）

| 文件 | 职责与关键不变量 |
| --- | --- |
| `desktop/src-tauri/src/happyshrimp/mod.rs` | 站点定义（`cn` -> `shrimp_cn` / `happyshrimp.cn`；`global` -> `shrimp` / `happyshrimp.ai`）、公开数据结构、模型名归一化（`V2.0`/`HappyShrimp V2.0` -> `happyshrimp-2.0`）、错误码映射与 64 位整数/字符串无损 ID 解析。 |
| `desktop/src-tauri/src/happyshrimp/secret_store.rs` & `secret_platform.rs` | 跨平台系统安全存储：`macOS Keychain`（经 `/usr/bin/security -i` stdin 管道写入，令牌永不进入进程 argv）、`Windows DPAPI`（`CryptProtectData`/`CryptUnprotectData` 加密落盘）、`Linux Secret Service`（`secret-tool` stdin，降级 `0600` 隔离文件）。单测使用 `MemorySecretStore`；自定义 `Debug` 自动脱敏令牌。 |
| `desktop/src-tauri/src/happyshrimp/pkce_loopback.rs` | PKCE (S256) 43 位 `code_verifier`/`code_challenge` 与随机 `state` 生成；绑定 `127.0.0.1:<port>/callback`（1024–65535）；严格校验单值 `state`、43 位 base64url `code`、重复回调拒收（409）、官网 `?error=` 拒绝、主动取消与 180s 超时；仅通过系统默认浏览器打开官网授权页。 |
| `desktop/src-tauri/src/happyshrimp/client.rs` & `errors.rs` | 网关 HTTP 客户端：全链路 `redirect::Policy::none()`；仅 `user/profile` 等只读端点用 `GET`，其余均用 `POST`；授权码换令牌后立即校验 `user/profile` 的 `appId` 与 `id`；到期前 60s 主动刷新；业务遇 `40102` 带锁刷新重试一次；刷新遇 `40101`–`40104` 自动清空本地登录态；捕获 `eagleeye-traceid`。 |
| `desktop/src-tauri/src/happyshrimp/api.rs` & `tasks.rs` | MVP 业务封装：`generation/membership-limits`、`credits/query`、`generation/versions`（解析 `versionId`）、`generation/price`、`cli/generation/create`（强制报价校验 + 客户端 `maxCredits` 上限保护 + 余额预检 + 严禁静默重试 + `SUBMIT_OUTCOME_UNKNOWN` 保护）、`cli/generation/batch-get`、`generation/list-mine`、`song/download`（`PROCESSING -> READY` 轮询 + 仅允许 `https://` + 写入 `projects/<slug>/drama/music/`）。 |
| `desktop/src-tauri/src/happyshrimp/runtime.rs` | 进程级有状态运行时，管理待决登录取消信号、并发刷新锁与脱敏状态快照。 |
| `desktop/src-tauri/src/commands/happyshrimp_cmds.rs` | 9 个 Tauri IPC 命令（100% 经 `ensure_trusted_window` 校验并返回 `IpcResponse<T>`）：`happyshrimp_status_cmd`、`happyshrimp_login_start_cmd`、`happyshrimp_login_cancel_cmd`、`happyshrimp_logout_cmd`、`happyshrimp_quote_cmd`、`happyshrimp_generate_cmd`、`happyshrimp_poll_task_cmd`、`happyshrimp_history_cmd`、`happyshrimp_download_to_project_cmd`。 |
| `desktop/src-tauri/src/happyshrimp/tests.rs` & `tests_flow.rs` | 7 组完整单测与 Mock 网关端到端测试（全绿）。 |
| `desktop/src-tauri/src/bin/happyshrimp_smoke.rs` | 开发者无头端到端联调工具（`login` / `status` / `quote` / `generate`），100% 复用生产 Rust 代码。 |

### 2. 前端 UI 集成（`desktop/src/`）

| 文件 | 位置与交互 |
| --- | --- |
| `desktop/src/types/happyshrimp.ts` & `desktop/src/services/happyshrimpService.ts` | 前端脱敏类型定义与 `callIpc` 封装（前端永不接触令牌）。 |
| `desktop/src/components/modals/HappyShrimpAccountCard.tsx` | 嵌入在 **设置 → 有声 TTS 与盲听**（`AudioTtsSettingsSection.tsx`）以及单曲弹窗中：支持国内/海外站切换、一键拉起系统浏览器登录、等待期可复制授权链接或取消、实时展示昵称/会员等级/积分余额/安全存储后端、单设备或全部设备退出。 |
| `desktop/src/components/assets/bgmModelRouting.ts` & `BgmModelStudioPanel.tsx` | 在 **④ 资产 → 配乐 → 单曲生曲弹窗** 新增第一顺位家族标签 **「HappyShrimp 官网」**。 |
| `desktop/src/components/assets/HappyShrimpMusicPanel.tsx`、`HappyShrimpFormFields.tsx`、`HappyShrimpTaskCard.tsx` | 完整 MVP 生成工作台：自动带入当前曲目 `MusicPromptIntent` → 参数编辑（改动即清空旧报价）→ **1. 免费查询报价** → **2. 确认扣费并生成（传 `maxCredits` 上限）** → 每 3s 自动轮询 + **「查看最近任务」**（用于 `SUBMIT_OUTCOME_UNKNOWN` 核查与历史恢复）→ 一键下载 MP3 / WAV 到当前项目 `drama/music/` 并直接试听/加入 ⑤ BGM 库。 |

---

## 二、真实端到端联调实测记录（2026-12-28 / 29）

使用生产代码编译的 `happyshrimp_smoke` 对 **HappyShrimp 国内站（`cn` / `shrimp_cn`）** 跑通了完整闭环（所有令牌仅存于本机 `macOS Keychain`，未打印、未落盘到工作区）：

1. **PKCE 回环登录 + Keychain 持久化 + 免费接口验证**（耗时 23s，0 积分消耗）：
   - 监听 `http://127.0.0.1:55053/callback`，拉起系统浏览器打开 `https://www.happyshrimp.cn/cli/auth?...`；
   - 浏览器授权后回环成功接收 43 位授权码并换取令牌，写入 `macOS Keychain`；
   - 实测返回：
     - `profile`: `{ id: "110295828915", appId: "shrimp_cn", nickname: "用户4918" }`
     - `limits`: `{ tier: "STANDARD", cliGenerationAllowed: true, maxBatchSize: 4, wavDownloadAllowed: true, maxConcurrentGenerations: 4 }`
     - `creditsBalance`: `3320.0`
     - `models`:
       - `happyshrimp-2.0` -> `versionId: "HS_20261215_v1"`（`ONLINE`，默认选中）
       - `happyshrimp-1.1` -> `versionId: "HS_20260917_v1"`（`ACTIVE`）
2. **免费报价（`generation/price`）**（0 积分消耗）：
   - 跨进程从 `macOS Keychain` 读取凭据；
   - 返回：`price: 20.0`（`originalPrice: 20.0`, `unitPrice: 20.0`, `batchSize: 1`, `generationMode: "T2M"`, `sufficientCredits: true`）。
3. **受控生成 + 轮询 + HTTPS 下载落盘**（消耗 20 积分，总计约 45s，11 次轮询）：
   - 提交请求：`max_credits = 20.0`，`batchSize = 1`，带时间码纯音乐 Prompt（`00:00-00:08` 木吉他引入，`00:08-00:22` 钢琴+柔和弦乐，结尾木吉他渐弱）；
   - `generationId`: `HSGN20261228110179000002520594`
   - `songId`: `HSSG20261228110179000003019933`
   - 落盘文件：`projects/haunted_sleeper/drama/music/happyshrimp_smoke_test.mp3`（`2.1 MB` / `2,224,287 bytes`）；
   - **`ffprobe` 实测音频规格（Astra 需重点关注！）**：
     - 编码：`MP3`，`44100 Hz`，双声道（`channels=2`），实际时长 **`24.18s`**（接口元数据 `durationMs: 22000`，非常贴合 Prompt 中 `00:00-00:22` + 收尾淡出！）；
     - **含内嵌 PNG 封面流（`stream #1: codec_name=png`）**：导致 24s MP3 体积约 2.1 MB。后续有声书混音或 AI-Canvas 自动后期使用 `ffmpeg` 二次处理时，建议显式指定 `-map 0:a:0` 只取音频轨，避免封面视频流干扰滤镜或混音管线。

### 协议核对中发现的关键差异（必须保持对齐）
1. **`model` 必须经 `POST /api/v1/generation/versions` 解析为 `extParams.versionId`**（如 `HS_20261215_v1`），请求体中不直接传 `model`。
2. **`vocalGender` 实际协议值为 `"m"` / `"f"`**，而非 `"male"` / `"female"`。
3. **`credits/query` 的 `data` 字段直接为 JSON 数值**（如 `3320`），不是对象。
4. **免费账号 `tier: "FREE"` 无法通过 CLI/网关协议调用报价、生成、历史或下载**，必须引导前往官网升级 Standard 或 Pro。
5. **网络代理**：国内站 `happyshrimp.cn` 已加入 `DOMESTIC_BYPASS_HOSTS` 免走代理；海外站 `happyshrimp.ai` 自动跟随 NovelWriter 全局代理设置。

---

## 三、在 NovelWriter 中如何使用

### 桌面端 GUI 路径
1. **登录账号**：
   - 入口 A：右上角「模型密钥」→ **有声 TTS 与盲听** → **HappyShrimp 官网账号** → 选国内站或海外站 → 点 **登录 HappyShrimp**；
   - 入口 B：直接进任意作品 **④ 资产 → 配乐** → 点任意纯音乐底床或角色主题曲的生曲弹窗 → 选 **HappyShrimp 官网** → 就地登录。
2. **生成与试听入库**：
   - 弹窗会自动带入该曲目的风格、乐器、BPM、调式与歌词；
   - 点 **1. 免费查询报价** 查看总积分与余额；
   - 点 **2. 确认扣 X 积分并生成** → 等待轮询完成 → 点 **下载 MP3 到本项目**（或 **WAV**）→ 直接在弹窗底部试听，并点 **加入 ⑤ BGM库** 供有声工坊或导出给 AI-Canvas 使用。
3. **异常恢复**：
   - 若因网络闪断遇到 `SUBMIT_OUTCOME_UNKNOWN`，**切勿再次点生成**；先点 **查看最近任务** 核对是否已建单，点击对应条目即可继续轮询和下载。

---

## 四、HappyShrimp 全参数详解与控制手册（如何写参数效果最好）

### 1. MVP 全量参数规范与模式触发规则

| 字段 | 类型 | 必填 | 约束与协议细节 | 最佳实践 |
| --- | --- | --- | --- | --- |
| `prompt` | string | **是** | ≤ 5000 字符；即便填了 `lyrics` 也必须提供 `prompt` | **核心控制杆**。支持中英文与多语种自然语言，用于写曲风、情绪、BPM、乐器进出顺序、段落编排、时间码卡点、唱法与空间感。 |
| `instrumental` | boolean | 是 | 默认 `false`；为 `true` 时**禁止**传 `lyrics`、`vocalGender`、`refVoice` | 只要有演唱、和声人声或口播独白，一律设 `false`；纯背景底床 BGM 设 `true`。 |
| `batchSize` | integer | 否 | `1`–`4`（默认 `1`） | 报价 `price` 已是整批折后总积分（不要再乘 `batchSize`）；一批多首**只占 1 个并发名额**。试风格/探索用 `2`，定稿微调用 `1` 省积分。 |
| `model` | string | 否 | 默认 `happyshrimp-2.0`（实际转成 `extParams.versionId`） | 纯文本 T2M 可选 `happyshrimp-2.0` 或 `happyshrimp-1.1`（价格可能不同，务必先报价）；**所有参考音频/音色/音乐编辑仅 `2.0` 支持**。 |
| `lyrics` | string | 否 | ≤ 5000 字符，保留 `\n` 分行与空行段落 | 填写 `lyrics`/`title`/`style` 任一项即进入**自定义模式**（自定义人声歌曲须提供 `lyrics`）。想只指定一句核心歌词或一段独白时，放进 `prompt` 而不是塞进 `lyrics`。 |
| `title` | string | 否 | 歌曲标题 | 触发自定义模式；简短贴题即可，勿写说明文。 |
| `style` | string | 否 | 曲风标签/风格短语 | 触发自定义模式；建议与 `prompt` 互补（`style` 给干净流派/配器锚点，`prompt` 给段落推进与动态指令），避免两者互相矛盾。 |
| `negativeTags` | string | 否 | 逗号分隔排除词 | **非常有效的防翻车开关**！例如纯音乐底床可填 `vocals, heavy metal, loud percussion, crowd noise`；抒情歌可填 `auto-tune, trap hi-hats, harsh distortion`。 |
| `vocalGender` | string | 否 | UI 填 `male`/`female`，协议自动转 `"m"`/`"f"` | 单独使用不触发自定义模式；与 `instrumental: true` 互斥。双人对唱时不要用单一 `vocalGender`，而是在 `prompt` 中分别写明男女声段落。 |
| `styleWeight` | number | 否 | 建议 `0.0`–`1.0` | 控制模型贴合 `style`/曲风描述的严格度。需要强风格一致（如全剧统一配乐 DNA）可设为 `0.65–0.85`；想让模型自由发挥可留空或 `0.4–0.6`。 |
| `weirdness` | number | 否 | 建议 `0.0`–`1.0` | 控制编曲/旋律的实验性与变化度。商业短剧 BGM / 主流主题曲建议留空或 `0.2–0.45`；奇观/悬疑/赛博/怪诞题材可试 `0.55–0.75`。 |

> **关键边界（自定义模式 vs 简单模式）**：
> - 只要传了 `title`、`style`、`lyrics` 任一项即进入自定义模式；**自定义人声模式下必须传完整 `lyrics`**。
> - 因此在 NovelWriter 中做**“一句话直出人声试听（不自带歌词）”**时，**务必清空 `title` 和 `style` 且不传 `lyrics`**，把所有风格、BPM、情绪、主题都写进 `prompt`（可配合 `vocalGender`），否则模型会按自定义模式期待歌词！

---

## 五、针对 NovelWriter 四大场景的调优配方（重点含 MV 与短剧卡点）

### 场景 A：纯音乐循环底床 BGM（有声书 / 短剧对白铺底）
- **参数设置**：`instrumental: true`，清空 `lyrics` 与 `vocalGender`，`negativeTags: "vocals, choir, harsh lead synth, sudden loud cymbal"`。
- **Prompt 写法铁律**：
  1. **用音乐编排语言，不要写后期混音术语**：禁止把 `-16dB 闪避`、`1.5–4kHz 挖槽`、小说剧情解说写进 `prompt`；改写为模型听得懂的织体描述——如 `sparse arrangement, restrained midrange, soft felt piano and warm pizzicato strings leaving space for dialogue`。
  2. **明确 3 件以内核心乐器 + BPM + 调式 + 动态弧线**：乐器太多容易糊；写清「谁先起、谁承接、怎么收尾」。
  3. **示例模板**：
     > `96 BPM，D 小调，悬疑轻喜剧纯音乐铺底。主奏仅用拨弦大提琴、干脆木鱼打击与轻柔复古电钢琴，编曲克制留白，中频清透不抢人声对白。前 4 小节拨弦确立律动，中段加入柔和低音铺垫，尾声自然收束只留拨弦余韵。不要人声。`

### 场景 B：角色主题曲 / 片尾曲（人声完整演唱）
- **参数设置**：`instrumental: false`，使用 `happyshrimp-2.0`，提供完整分段 `lyrics`（英文方括号标签 `[Intro]`、`[Verse 1]`、`[Pre-Chorus]`、`[Chorus]`、`[Bridge]`、`[Outro]`），`vocalGender` 按主角性别设置。
- **Prompt 写法铁律**：
  1. **防误唱清洗**：歌词中严禁出现中文圆括号演奏提示（如 `（吉他渐强）`），全部移到 `prompt` 里按段落说明！
  2. **按段落写编曲递进与唱法变化**（HappyShrimp 2.0 对段落级指令理解极强）：
     > `78 BPM 华语院线抒情摇滚，保留歌词原文、分行和段落顺序。主歌 1 仅用近场钢琴与克制气声女中音轻唱；进入 Pre-Chorus 加入大提琴长音推起张力；第一遍 Chorus 鼓组与清音电吉他进入，情绪舒展；第二遍 Chorus 叠加高八度弦乐与温暖和声，女声放开爆发；Outro 乐器骤收，最后一句回到清唱加单音钢琴余韵。`
  3. **局部金句强锚定**：可以在 `prompt` 中点名某句歌词触发编曲变化，例如：`唱到“最后一班车也会等我”时，贝斯和弦乐一起进来`。

### 场景 C：MV 制作与短剧视频卡点配乐（核心高价值场景！）
HappyShrimp 2.0 原生支持**时间码分段编曲 + 静默留白 + 环境声 + 口播独白切换**，这与 NovelWriter 的 `video_15s_blocks`（15 秒多镜视频块）和 `bgm_cue_sheet`（`cue_timing.rs`）高度契合！

1. **短剧单块 15s 转场 / 高燃卡点模板**：
   - 必须给出 **总时长目标 + BPM + 精确起止时间码 + 留白窗口 + 干脆收尾**。
   - 示例：
     > `写一段 15 秒的纯音乐，128 BPM。00:00-00:06 用低沉合成器脉冲与紧张短弓弦乐铺垫；00:06-00:07 全部乐器突然静默留白 1 秒；00:07 重低音、军鼓冲击与失真电吉他瞬间齐进爆发；00:15 在强拍上干脆收住不拖尾。不要人声。`
2. **一集短剧 45–60s 情绪转折配乐模板**（直接映射 NovelWriter `bgm_cue_sheet.cues`）：
   - 按时间顺序逐段拼接分镜情绪与 `hard_mute_points`：
     > `给都市悬疑短剧写一段 60 秒纯音乐，108 BPM。00:00-00:24 用稀疏钢琴和低音提琴营造暗流悬念；00:24-00:26 音乐骤停留白（给台词反转）；00:26 用一声低沉大鼓过渡切入高张力弦乐与电子节奏层层推进；00:54-01:00 骤减至单件钟琴余音收尾。`
3. **MV 叙事歌曲（含环境声 + 开场独白 + 正式开唱）**：
   - **重要规则**：带口播/独白的作品**不能**开 `instrumental: true`！并且开场独白原文写在 `prompt` 里标明起止秒数，**不要**把独白当整首歌词塞进 `lyrics`。
   - 示例结构：
     - `00:00-00:10`：轻柔环境声（雨声/海浪/老收音机底噪）+ 极薄合成器长音；
     - `00:04-00:12`：角色轻声口播独白原文（保留台词原字）；
     - `00:14`：鼓组与贝斯进入，正式从主歌第一句开唱；
     - 尾奏：乐器收住，保留环境声淡出或“咔哒”关机声作为 MV 结尾钩子。
4. **MV 剪辑与对拍注意边界**：
   - 模型对时间码和时长是「创作目标」（本次实测 prompt 写 `00:00-00:22`，实出 `24.18s`，非常接近但存在 ±1–2s 尾巴）；
   - **最佳 MV 生产流（先曲后画 vs 先画后曲）**：
     - **完整 MV 推荐「先曲后画」**：先用 HappyShrimp 生成完整歌曲 + 下载 **LRC 歌词时间轴**，再把真实 BPM、副歌爆点秒数和 LRC 时间轴回喂给 NovelWriter 的分镜器，按音乐节拍划分 `video_15s_blocks` 与镜头切换！
     - **短剧配乐推荐「先画后曲 + 微调对齐」**：从 `bgm_cue_sheet` 生成带时间码的 HappyShrimp Prompt，出曲后按实际音频波形在 AI-Canvas 时间线做最终卡点微调。

---

## 六、给 Astra 的下一步深度优化建议清单

当前 MVP 已把认证、安全存储、报价防护、生成轮询与项目落盘打通。Astra 可以基于以下切入点，将 HappyShrimp 深度融合进 NovelWriter 的剧本、演员与 MV 生产管线：

1. **新增 HappyShrimp 专属提示词编译器（高优先，改动小收益大）**
   - 位置：`desktop/src-tauri/src/drama/music_prompt_adapter.rs` & `HappyShrimpMusicPanel.tsx`
   - 现状：目前 `HappyShrimpMusicPanel` 仅做基础字段拼接，未过滤中文括号演奏提示，也没有自动避免“填了 `title`/`style` 却没歌词触发自定义模式”的误操作。
   - 优化：在 `music_prompt_adapter.rs` 增加 `"happyshrimp"` 家族分支：
     - 自动把歌词中的中文圆括号演奏提示抽取转写成 `prompt` 里的段落编排指令；
     - 无歌词但需人声时，自动省略 `title`/`style` 走简单模式，防止误触发自定义模式；
     - 将 `negativeTags` 按曲风/纯音乐自动预填防翻车默认值。

2. **打通「分镜/集级卡点表 → HappyShrimp MV/短剧卡点配乐」一键编译（高优先）**
   - 位置：`desktop/src-tauri/src/drama/cue_timing.rs`、`music_director.rs`、`desktop/src/components/script/EpisodeBgmCueCard.tsx`
   - 优化：读取单集 `video_15s_blocks` 时长和 `bgm_cue_sheet.cues`（含 `time_range` 与 `hard_mute_points`），一键拼装出按时间码排序的 HappyShrimp 2.0 卡点 Prompt（如 `00:00-00:15 ... 00:15-00:17 静默留白 ...`），实现「一集短剧 / 一支 MV 一键直出卡点配乐」。

3. **二期接入 R2M 参考音频创作：复用 NovelWriter 20s 角色干声唱主题曲！（核心差异化卖点）**
   - 位置：`desktop/src-tauri/src/drama/music_vocal_ops.rs`（已有 `synthesize_long_vocal_reference` 一键生成 ~20s 角色干声 WAV！）+ 新增 `happyshrimp/r2m.rs`
   - 契合度：NovelWriter 生成的 20s 角色干声 WAV **天然满足 HappyShrimp 上传规范**（WAV 格式、10s–10min、≤25 MiB、无视频轨）！
   - 所需协议（均仅限 `happyshrimp-2.0`）：
     1. 首次使用前查 `agreement/show` (`r2m`)，未同意时由用户亲自确认（严禁代签）；
     2. 上传参考音频至媒资审核，轮询 `media/status` 至 `PASS` 获得 `HSMD*` ID；
     3. 报价与生成时携带 `refAudios: [{ ref: "audio1", mediaId: "HSMD..." }]`，在 `prompt` 中用 `@audio1` 指定用途（单角色献唱主题曲、双主角男女对唱 `audio1`+`audio2`、剧情对唱喜剧、局部改词/换伴奏等）。

4. **二期接入 LRC 歌词时间轴下载与「MV 先曲后画」工作流**
   - 位置：`desktop/src-tauri/src/happyshrimp/tasks.rs`（`download_song_to_project` 已预留 `format: "LRC"` 分支！）+ 分镜编译器
   - 优化：下载人声歌曲 MP3/WAV 时顺带尝试拉取 `format: "LRC"`（若返回 `LRC_TIMED_LYRICS_MISSING` 则静默跳过）；解析 LRC 逐句时间戳，直接作为 MV 分镜的镜头时间锚点与 AI-Canvas 字幕轨输入。

5. **二期接入独立写词/改词与安全收尾细节**
   - 独立写词/改词（`lyrics/generate`、`lyrics/rewrite`、`lyrics/task`）可直接对接 ④ 配乐台的「重写主题曲歌词」按钮；
   - 有声工坊 `ffmpeg` 混音（`desktop/src-tauri/src/audiobook/mixer.rs`）和导出链路处理 HappyShrimp MP3 时，建议加 `-map 0:a:0` 显式忽略内嵌 PNG 封面流；
   - 若未来需要跨端（如移动端），需注意本机回环回调要求原生宿主监听 `127.0.0.1` 并使用系统授权会话（iOS `ASWebAuthenticationSession` / Android Custom Tabs），纯托管网页无法直接复用此流程。
