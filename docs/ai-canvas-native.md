# AI Canvas 本地工程和归档

适配目标为 AI Canvas 0.12.1 桌面版，工程清单与 SQLite 结构版本均为 1，交换归档仍为 V4。

## 在一台电脑上继续制作

1. 在 NovelWriter 的「导出中心 → AI Canvas 工程与归档」选择画幅、参考音频、分镜模型和配乐方案。自动后期默认关闭。
2. 点「创建本地工程」，完成后点「定位 project.aicproj」。第一次将入口文件或所在工程目录拖入 AI Canvas，也可以在「打开或导入」中选择它。后续从 AI Canvas 的项目库继续。系统双击关联由接收端和操作系统决定。
3. 交付目录在作品的 exports/ai_canvas/AI-Canvas-时间戳-随机码/。入口清单、隐藏的 .aicanvas/project.db 和 archive-assets/ 是一个整体。原位打开后，AI Canvas 会继续在这个目录保存工作。清理测试作品或导出目录前请先备份、迁出正在使用的完整工程。用 AI Canvas 的项目管理处理重定位。
4. 另建一份会分配全新项目、存储根、分集和画布身份。重新导出不会修改上一份 SQLite。NovelWriter 只定位最近的本地快照，不枚举外部工程库。已在 AI Canvas 中做的剪辑和生成结果留在各自工程内。

## 持续更新、异机交付

- 首次使用「仅打包归档」，在 AI Canvas 导入 .aicanvas 并保留作品关联。已有直开工程可在 AI Canvas 归档向导中选择更新对应工程，核对差异与目标后再应用。已有其他同来源关联时先核对关联关系。
- 等 NovelWriter 显示准确的同步目标再使用「同步到已关联工程」。直接打开文件不会建立、替换或解除该关联。关联由接收端管理。合并通过原有 V4 交接和回执处理，NovelWriter 不写 AI Canvas 的注册表、活跃 SQLite、锁或本地存储。
- 本地工程和仅打包都会更新配套 .aicanvas 与 .aicassets。归档只包含 NovelWriter 这次交付的内容。要分享已经剪辑的版本，请从 AI Canvas 导出该版本。

## 命令行和离线验收

从源码运行 Python CLI 需本机 Cargo、桌面端源码和已缓存的 Rust 依赖。可先在 desktop/src-tauri 构建 studio_batch。CLI 共享桌面端的导出引擎。默认生成 V4。独立的 --out 目标目录应为空。老版归档如有需要请在首次新导出前单独留存。

```sh
uv run nw schema export --json
uv run nw export <slug> --native-project --json
python3 desktop/scripts/verify-native-project.py <工程目录> --archive <本次生成的.aicanvas>
```

校验器只针对刚导出、未打开的副本，默认从相邻 AI-Canvas-tauri 的 database.rs 提取结构来比对。也可用 --canvas-root 指定接收端源码。启用了后期时另加 --require-editor。它会拒绝尚有 WAL、SHM 等活动文件的数据库。请在 AI Canvas 升级后重新执行，结构有差异时先用归档交付，检查差异后再更新适配层。
