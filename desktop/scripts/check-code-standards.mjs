/**
 * check-code-standards.mjs —— 对齐 AI-Canvas 规范的自动化代码整洁度门禁。
 *
 * 强制核验四项工程红线：
 * 1. 所有 .rs / .ts / .tsx 源码单文件不得超过 MAX_LINES (360 行)；
 * 2. 所有 .rs 顶部必须含 `//!` 模块注释，所有 .ts / .tsx 顶部必须含 `/**` 文档头注释；
 * 3. 样式与前端源码中严禁出现 `!important` 或 `style.cssText`；
 * 4. `src-tauri/src/lib.rs` 中所有 `#[tauri::command]` 必须返回固定信封 `IpcResponse<...>`。
 */
import fs from "node:fs";
import path from "node:path";

const ROOT = process.cwd();
const MAX_LINES = 360;
const IGNORE_DIRS = new Set(["node_modules", "dist", "target", "gen", "icons", ".git"]);

const errors = [];

function walk(dir, files = []) {
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    if (IGNORE_DIRS.has(entry.name)) continue;
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      walk(full, files);
    } else {
      files.push(full);
    }
  }
  return files;
}

const allFiles = [
  ...walk(path.join(ROOT, "src")),
  ...walk(path.join(ROOT, "src-tauri", "src")),
];

for (const file of allFiles) {
  const rel = path.relative(ROOT, file);
  const ext = path.extname(file);
  const content = fs.readFileSync(file, "utf8");
  const lines = content.split(/\r?\n/);

  if ([".rs", ".ts", ".tsx", ".css"].includes(ext) && lines.length > MAX_LINES) {
    errors.push(`[行数超限] ${rel}: ${lines.length} 行（上限 ${MAX_LINES} 行）`);
  }

  const trimmed = content.trimStart();
  if (ext === ".rs" && !trimmed.startsWith("//!")) {
    errors.push(`[缺少模块头注释] ${rel}: Rust 文件顶部必须以 //! 说明职责与边界`);
  }
  if ((ext === ".ts" || ext === ".tsx") && !trimmed.startsWith("/**")) {
    errors.push(`[缺少文件头注释] ${rel}: TS/TSX 文件顶部必须以 /** 说明职责与边界`);
  }

  if ([".css", ".ts", ".tsx"].includes(ext)) {
    if (content.includes("!important")) {
      errors.push(`[样式违规] ${rel}: 禁止使用 !important`);
    }
    if (content.includes("style.cssText")) {
      errors.push(`[样式违规] ${rel}: 禁止直接写入 style.cssText`);
    }
  }
  if (ext === ".rs") {
    const cmdRegex = /#\[tauri::command\]\s*(?:pub\s+)?(?:async\s+)?fn\s+([a-zA-Z0-9_]+)\s*\([\s\S]*?->\s*([^{]+)/g;
    let match;
    while ((match = cmdRegex.exec(content)) !== null) {
      const fnName = match[1];
      const retType = match[2].trim();
      if (!retType.includes("IpcResponse<")) {
        errors.push(`[返回格式违规] ${rel}::${fnName} 返回类型 '${retType}' 未包裹固定信封 IpcResponse<T>`);
      }
    }
  }
}

if (errors.length > 0) {
  console.error("❌ 代码规范检查未通过：");
  for (const e of errors) console.error("  -", e);
  process.exit(1);
}

console.log(`✅ 代码规范门禁通过（共核验 ${allFiles.length} 个源码文件，全部 <= ${MAX_LINES} 行、注释齐全、返回格式统一）`);
