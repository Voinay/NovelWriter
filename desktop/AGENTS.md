# NovelWriter Studio 桌面端编码与架构规范（对齐 AI-Canvas-tauri）

本目录为 `NovelWriter Studio` 原生桌面端（`Tauri 2 + Rust + React 19 + Zustand 5`），作为 `AI-Canvas-tauri` 的上游剧集总编与前置制片打包台，代码组织与质量门禁严格对齐 `AI-Canvas-tauri` 工程规范。

## 1. 四条硬性代码门禁（由 `npm run standards` 自动拦截）

1. **单文件行数上限（`<= 350` 行）**：
   - 任何 `.rs`、`.ts`、`.tsx`、`.css` 源码文件严格控制在 **350 行以内**；复杂业务必须按领域拆分为子模块或独立子组件，禁止堆砌上千行巨石文件。
2. **强制文件头与公开接口注释**：
   - 每个 Rust `.rs` 文件顶部必须以 `//!` 说明模块职责与安全/业务不变量，公开类型与命令使用 `///` 注释；
   - 每个 TypeScript `.ts` / `.tsx` 文件顶部必须以 `/** ... */` 说明组件或服务职责与边界。
3. **全局统一固定 IPC 返回格式（`IpcResponse<T>`）**：
   - `src-tauri/src/lib.rs` 中所有 `#[tauri::command]` 100% 返回 `IpcResponse<T>`（`{ ok, data, error: { code, message }, timestamp }`）；
   - 前端统一经 `src/services/ipcService.ts` 解析，禁止裸抛未分类字符串，并通过 `timestamp` 防止陈旧异步结果覆盖新状态。
4. **样式与状态纪律**：
   - 样式仅在 `src/index.css` 聚合 `src/styles/{base,ui-kit,panels}.css`，严禁使用 `!important`、`style.cssText` 或硬编码主题色，所有组件同时兼容宣纸浅色（`[data-theme="light"]`）与玄墨深色（`[data-theme="dark"]`）；
   - 状态按职责拆分为 `src/store/store.*.ts` Slice，组件必须通过精确 selector（`useStudioStore((s) => s.xxx)`）订阅并经由 Action 更新，禁止无参全量订阅或组件内直接 `setState`；
   - API Key 仅驻留 Rust 侧（`0600` 权限落盘），Renderer 只读 `*_key_configured` 布尔标记。

## 2. 常用开发与检查命令

在 `desktop/` 目录下执行：

```bash
# 运行四合一静态门禁（行数/注释/IPC信封检查 + ESLint 零告警 + TypeScript 类型检查）
npm run check

# 构建前端静态产物
npm run build

# 运行 Rust 原生单元测试与编译检查
cargo test --manifest-path src-tauri/Cargo.toml --lib
cargo check --manifest-path src-tauri/Cargo.toml --bins

# 启动完整 Tauri 桌面开发窗口
npm run tauri dev

# 打包正式桌面安装包（macOS .dmg/.app 或 Windows .msi/.exe）
npm run tauri build
```
