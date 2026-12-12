//! NovelWriter Studio 桌面进程入口 —— 启动 Tauri 主窗口与原生命令宿主。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    novelwriter_studio_lib::storage_probe::desktop_entry();
    novelwriter_studio_lib::run();
}
