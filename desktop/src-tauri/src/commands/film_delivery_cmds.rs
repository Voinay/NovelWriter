//! 短片交付入口。先读取当前版本，可选文本转写，最后在原根目录发布。
use super::file_worker::{self, READ, WRITE};
use crate::files::film_delivery::{self, FilmDeliveryInput, FilmPreview, FilmReceipt};
use crate::response::IpcResponse;
use crate::security::path_policy::ensure_trusted_window;
use crate::StudioAppState;
use tauri::{AppHandle, State, WebviewWindow};

/// 只读预检。共用导出前的版本与素材核验，绝不进入模型转写和发布。
#[tauri::command]
pub async fn preflight_film_delivery_cmd(
    window: WebviewWindow,
    state: State<'_, StudioAppState>,
    input: FilmDeliveryInput,
) -> Result<IpcResponse<FilmPreview>, String> {
    if let Err(e) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(e));
    }
    let rev = file_worker::current_root_revision();
    let root = state.root();
    let result = READ
        .run(move || {
            file_worker::validate_root_revision(rev)?;
            let preview = film_delivery::preflight(&root, &input)?;
            file_worker::validate_root_revision(rev)?;
            Ok(preview)
        })
        .await;
    Ok(IpcResponse::from_result(result))
}

/// 导出独立短片；不写小说或活动交付区，不请求视频模型。
#[tauri::command]
pub async fn export_film_delivery_cmd(
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, StudioAppState>,
    input: FilmDeliveryInput,
) -> Result<IpcResponse<FilmReceipt>, String> {
    if let Err(e) = ensure_trusted_window(&window) {
        return Ok(IpcResponse::err(e));
    }
    let rev = file_worker::current_root_revision();
    let root = state.root();
    let source = root.clone();
    let options = input.clone();
    let result = async {
        let mut material = READ
            .run(move || {
                file_worker::validate_root_revision(rev)?;
                film_delivery::prepare(&source, &options)
            })
            .await?;
        file_worker::validate_root_revision(rev)?;
        material.translate(Some(&app), &root, &input).await?;
        WRITE
            .run(move || {
                file_worker::validate_root_revision(rev)?;
                film_delivery::publish(&root, &input, material)
            })
            .await
    }
    .await;
    Ok(IpcResponse::from_result(result))
}
