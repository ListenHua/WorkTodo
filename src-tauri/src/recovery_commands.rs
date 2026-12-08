use crate::{
    commands::{AppState, IO_LOCK},
    error::{AppError, AppResult},
    portable::recovery_manager as recovery,
};
use std::path::PathBuf;
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_dialog::DialogExt;
async fn job<T: Send + 'static>(
    path: PathBuf,
    f: impl FnOnce(&std::path::Path) -> AppResult<T> + Send + 'static,
) -> AppResult<T> {
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = IO_LOCK
            .lock()
            .map_err(|_| AppError::new("WORKER_ERROR", "恢复内容暂不可用"))?;
        f(&path)
    })
    .await
    .map_err(|_| AppError::new("WORKER_ERROR", "恢复操作中断，请重试"))?
}
#[tauri::command]
pub async fn recovery_list(state: State<'_, AppState>) -> AppResult<Vec<recovery::Entry>> {
    job(state.db_path.clone(), recovery::list).await
}
#[tauri::command]
pub async fn recovery_save_draft(
    app: AppHandle,
    state: State<'_, AppState>,
    input: recovery::DraftInput,
) -> AppResult<String> {
    let id = job(state.db_path.clone(), move |path| {
        recovery::save_draft(path, input)
    })
    .await?;
    let _ = app.emit("recovery-changed", ());
    Ok(id)
}
#[tauri::command]
pub async fn recovery_finish_draft(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> AppResult<()> {
    job(state.db_path.clone(), move |path| {
        recovery::finish_draft(path, &id)
    })
    .await?;
    let _ = app.emit("recovery-changed", ());
    Ok(())
}
#[tauri::command]
pub async fn recovery_resolve(
    app: AppHandle,
    state: State<'_, AppState>,
    input: recovery::ResolveInput,
) -> AppResult<String> {
    let message = job(state.db_path.clone(), move |path| {
        recovery::resolve(path, input)
    })
    .await?;
    crate::desktop::reload_runtime(&app);
    let _ = app.emit("workspace-changed", ());
    let _ = app.emit("recovery-changed", ());
    Ok(message)
}
#[tauri::command]
pub async fn recovery_preview(
    state: State<'_, AppState>,
    id: String,
    index: usize,
) -> AppResult<tauri::ipc::Response> {
    job(state.db_path.clone(), move |path| {
        recovery::preview(path, &id, index)
    })
    .await
    .map(tauri::ipc::Response::new)
}
#[tauri::command]
pub async fn recovery_pick_project(app: AppHandle) -> AppResult<Option<String>> {
    tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title("选择原项目目录")
            .blocking_pick_folder()
            .map(|p| {
                p.into_path()
                    .map(|p| p.to_string_lossy().into_owned())
                    .map_err(|_| AppError::new("INVALID_PATH", "目录无效"))
            })
            .transpose()
    })
    .await
    .map_err(|_| AppError::new("WORKER_ERROR", "目录选择中断"))?
}
#[tauri::command]
pub async fn recovery_bind_project(
    app: AppHandle,
    state: State<'_, AppState>,
    project_id: String,
    binding_id: String,
    path: String,
    copy_external: bool,
) -> AppResult<()> {
    job(state.db_path.clone(), move |bootstrap| {
        recovery::bind_project(
            bootstrap,
            &project_id,
            &binding_id,
            std::path::Path::new(&path),
            copy_external,
        )
    })
    .await?;
    crate::desktop::reload_runtime(&app);
    let _ = app.emit("workspace-changed", ());
    let _ = app.emit("recovery-changed", ());
    Ok(())
}
#[tauri::command]
pub async fn recovery_edit(
    state: State<'_, AppState>,
    id: String,
    kind: String,
    payload: serde_json::Value,
) -> AppResult<()> {
    job(state.db_path.clone(), move |path| {
        recovery::edit(path, &id, &kind, payload)
    })
    .await
}
