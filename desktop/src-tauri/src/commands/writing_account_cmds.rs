//! 模型中心账号 IPC，仅主窗口可以请求登录、取消或切换写作模型。

use tauri::WebviewWindow;

use crate::accounts::{installed, Request, View};
use crate::response::{AppError, IpcResponse};
use crate::security::path_policy::ensure_trusted_window;

/// 仅返回连接标识和模型列表，授权由本机程序在系统浏览器中处理。
#[tauri::command]
pub(crate) async fn writing_account_cmd(window: WebviewWindow, request: Request) -> IpcResponse<View> {
    if let Err(error) = ensure_trusted_window(&window) {
        return IpcResponse::err(error);
    }
    let Some(accounts) = installed() else {
        return IpcResponse::err(AppError::io("账号服务尚未就绪，请重新打开应用。"));
    };
    IpcResponse::from_result(accounts.handle(request).await)
}
