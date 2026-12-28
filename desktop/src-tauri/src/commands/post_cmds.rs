//! 仅允许主窗口用最近一次导出回执控制本地剪辑，禁止从前端传入凭据或自定义 MCP 工具。
use crate::{
    files::post::{control, Status},
    response::IpcResponse,
    StudioAppState,
};
use tauri::{Manager, WebviewWindow};

/// 显式连接本次打包、查询状态或停止等待。
#[tauri::command]
pub async fn canvas_post_cmd(
    window: WebviewWindow,
    slug: String,
    digest: String,
    action: String,
) -> IpcResponse<Status> {
    super::file_worker::READ
        .command(window, move |root, w| {
            let app = w.app_handle().clone();
            let original = root.to_owned();
            control(root, &slug, &digest, &action, move || app.state::<StudioAppState>().root() != original)
        })
        .await
}
