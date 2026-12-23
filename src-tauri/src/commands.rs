use crate::{
    error::{AppError, AppResult},
    models::*,
    services,
};
use rusqlite::Connection;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};
use tauri::ipc::{Channel, Response};
use tauri::{AppHandle, Emitter, Listener, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

pub static IO_LOCK: Mutex<()> = Mutex::new(());

pub struct AppState {
    pub db_path: PathBuf,
    pub imports: Mutex<HashMap<String, Arc<AtomicBool>>>,
}

async fn blocking<T, F>(path: PathBuf, operation: F) -> AppResult<T>
where
    T: Send + 'static,
    F: FnOnce(&mut Connection) -> AppResult<T> + Send + 'static,
{
    let expected = crate::portable::binding(&path)?.map(|b| b.id);
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = IO_LOCK
            .lock()
            .map_err(|_| AppError::new("WORKER_ERROR", "本地操作暂不可用，请重启应用"))?;
        if crate::portable::binding(&path)?.map(|b| b.id) != expected {
            return Err(AppError::new(
                "WORKSPACE_CHANGED",
                "工作目录已切换，请重新打开当前内容",
            ));
        }
        crate::portable::execute(&path, true, operation)
    })
    .await
    .map_err(|_| AppError::new("WORKER_ERROR", "后台操作中断，请重试"))?
}

async fn blocking_read<T, F>(path: PathBuf, operation: F) -> AppResult<T>
where
    T: Send + 'static,
    F: FnOnce(&mut Connection) -> AppResult<T> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = IO_LOCK
            .lock()
            .map_err(|_| AppError::new("WORKER_ERROR", "本地操作暂不可用"))?;
        crate::portable::execute(&path, false, operation)
    })
    .await
    .map_err(|_| AppError::new("WORKER_ERROR", "后台操作中断"))?
}

#[tauri::command]
pub async fn workspace_status(state: State<'_, AppState>) -> AppResult<WorkspaceStatus> {
    let path = state.db_path.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = IO_LOCK
            .lock()
            .map_err(|_| AppError::new("WORKER_ERROR", "目录状态暂不可用"))?;
        crate::portable::workspace_status(&path)
    })
    .await
    .map_err(|_| AppError::new("WORKER_ERROR", "目录状态读取中断"))?
}

async fn flush_capture_before_selection(app: &AppHandle) -> AppResult<()> {
    if app.get_webview_window("quick").is_none() {
        return Ok(());
    }
    let request = uuid::Uuid::new_v4().to_string();
    let expected = request.clone();
    let (sender, receiver) = std::sync::mpsc::channel();
    let listener = app.listen("capture-storage-ready", move |event| {
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(event.payload()) {
            if value["requestId"] == expected {
                let _ = sender.send(value["saved"] == true);
            }
        }
    });
    let _ = app.emit_to("quick", "capture-prepare-storage-change", request);
    let ready = tauri::async_runtime::spawn_blocking(move || {
        receiver.recv_timeout(std::time::Duration::from_secs(2))
    })
    .await;
    app.unlisten(listener);
    if matches!(ready, Ok(Ok(false))) {
        return Err(AppError::new(
            "DRAFT_SAVE_FAILED",
            "草稿保存及本机暂存失败，请保留采集窗口中的内容后重试",
        ));
    }
    // A hidden/unmounted capture window has no draft to flush. Late writes are binding-guarded
    // and fall back to device recovery instead of entering the newly selected folder.
    Ok(())
}

#[tauri::command]
pub async fn workspace_select_root(
    app: AppHandle,
    state: State<'_, AppState>,
) -> AppResult<Option<WorkspaceStatus>> {
    let dialog_app = app.clone();
    let selection = tauri::async_runtime::spawn_blocking(move || {
        dialog_app
            .dialog()
            .file()
            .set_title("选择存储目录")
            .blocking_pick_folder()
    })
    .await
    .map_err(|_| AppError::new("WORKER_ERROR", "目录选择中断"))?;
    let selected = selection
        .map(|s| {
            s.into_path()
                .map_err(|_| AppError::new("INVALID_DIRECTORY", "无法读取选择的本地目录"))
        })
        .transpose()?;
    if selected.is_some() {
        flush_capture_before_selection(&app).await?;
    }
    let bootstrap = state.db_path.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = IO_LOCK
            .lock()
            .map_err(|_| AppError::new("WORKER_ERROR", "目录操作暂不可用"))?;
        match selected {
            Some(path) => {
                let result = crate::portable::location::select(&bootstrap, &path)?;
                crate::desktop::reload_runtime(&app);
                let _ = app.emit("workspace-changed", ());
                let _ = app.emit("reminders-changed", ());
                let _ = app.emit("preference-changed", "appearance");
                Ok(Some(result))
            }
            None => Ok(None),
        }
    })
    .await
    .map_err(|_| AppError::new("WORKER_ERROR", "目录操作中断"))?
}

#[tauri::command]
pub async fn workspace_rebind_root(
    app: AppHandle,
    state: State<'_, AppState>,
) -> AppResult<Option<WorkspaceStatus>> {
    let picker = app.clone();
    let selection = tauri::async_runtime::spawn_blocking(move || {
        picker
            .dialog()
            .file()
            .set_title("重新绑定原工作目录")
            .blocking_pick_folder()
    })
    .await
    .map_err(|_| AppError::new("WORKER_ERROR", "目录选择中断"))?;
    let Some(selection) = selection else {
        return Ok(None);
    };
    let target = selection
        .into_path()
        .map_err(|_| AppError::new("INVALID_DIRECTORY", "目录无效"))?;
    flush_capture_before_selection(&app).await?;
    let bootstrap = state.db_path.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = IO_LOCK
            .lock()
            .map_err(|_| AppError::new("WORKER_ERROR", "目录操作暂不可用"))?;
        let result = crate::portable::location::rebind(&bootstrap, &target)?;
        crate::desktop::reload_runtime(&app);
        let _ = app.emit("workspace-changed", ());
        let _ = app.emit("reminders-changed", ());
        Ok(Some(result))
    })
    .await
    .map_err(|_| AppError::new("WORKER_ERROR", "重新绑定中断"))?
}

#[tauri::command]
pub async fn workspace_entries(
    state: State<'_, AppState>,
) -> AppResult<Vec<crate::portable::location::Entry>> {
    blocking_read(state.db_path.clone(), |db| {
        crate::portable::location::entries(db)
    })
    .await
}

#[tauri::command]
pub async fn workspace_open_entry(
    app: AppHandle,
    state: State<'_, AppState>,
    name: String,
    binding_id: String,
) -> AppResult<()> {
    let bootstrap = state.db_path.clone();
    let path = blocking_read(state.db_path.clone(), move |db| {
        crate::portable::require_binding(&bootstrap, Some(&binding_id))?;
        crate::portable::location::entry_path(db, &name)
    })
    .await?;
    app.opener()
        .open_path(path.to_string_lossy(), None::<&str>)
        .map_err(|_| AppError::new("OPEN_FAILED", "无法打开文件或文件夹，请检查默认打开方式"))
}

#[tauri::command]
pub async fn projects_list(state: State<'_, AppState>) -> AppResult<Vec<Project>> {
    blocking_read(state.db_path.clone(), |db| services::projects::list(db)).await
}

#[tauri::command]
pub async fn projects_set_pinned(
    state: State<'_, AppState>,
    id: String,
    pinned: bool,
) -> AppResult<()> {
    blocking(state.db_path.clone(), move |db| {
        services::projects::set_pinned(db, &id, pinned)
    })
    .await
}

#[tauri::command]
pub async fn projects_create(
    state: State<'_, AppState>,
    input: CreateProject,
) -> AppResult<Project> {
    blocking(state.db_path.clone(), move |db| {
        services::projects::create(db, input)
    })
    .await
}

#[tauri::command]
pub async fn tasks_list(state: State<'_, AppState>) -> AppResult<Vec<Task>> {
    blocking_read(state.db_path.clone(), |db| services::tasks::list(db)).await
}

#[tauri::command]
pub async fn tasks_create(state: State<'_, AppState>, input: CreateTask) -> AppResult<Task> {
    blocking(state.db_path.clone(), move |db| {
        services::tasks::create(db, input)
    })
    .await
}

#[tauri::command]
pub async fn tasks_set_completed(
    state: State<'_, AppState>,
    id: String,
    completed: bool,
) -> AppResult<()> {
    blocking(state.db_path.clone(), move |db| {
        services::tasks::set_completed(db, &id, completed)
    })
    .await
}

#[tauri::command]
pub async fn projects_open_folder(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> AppResult<()> {
    blocking_read(state.db_path.clone(), move |db| {
        let folder = services::projects::folder(db, &id)?;
        app.opener()
            .open_path(folder.to_string_lossy(), None::<&str>)
            .map_err(|_| {
                AppError::new(
                    "OPEN_DIRECTORY_FAILED",
                    "无法打开项目文件夹，请检查系统默认文件管理器",
                )
            })
    })
    .await
}

#[tauri::command]
pub async fn files_list(
    state: State<'_, AppState>,
    project_id: String,
) -> AppResult<Vec<ProjectFile>> {
    blocking_read(state.db_path.clone(), move |db| {
        services::files::list(db, &project_id)
    })
    .await
}

#[tauri::command]
pub async fn files_scan(
    state: State<'_, AppState>,
    project_id: String,
) -> AppResult<Vec<ProjectFile>> {
    blocking(state.db_path.clone(), move |db| {
        services::files::scan(db, &project_id)
    })
    .await
}

#[tauri::command]
pub async fn files_directories(
    state: State<'_, AppState>,
    project_id: String,
) -> AppResult<Vec<String>> {
    blocking_read(state.db_path.clone(), move |db| {
        services::files::directories(db, &project_id)
    })
    .await
}

#[tauri::command]
pub async fn files_create_directory(
    state: State<'_, AppState>,
    project_id: String,
    parent: String,
    name: String,
    binding_id: Option<String>,
) -> AppResult<String> {
    let bootstrap = state.db_path.clone();
    blocking(state.db_path.clone(), move |db| {
        crate::portable::require_binding(&bootstrap, binding_id.as_deref())?;
        services::files::create_directory(db, &project_id, &parent, &name)
    })
    .await
}

#[tauri::command]
pub async fn files_pick(app: AppHandle, filter: Option<String>) -> AppResult<Vec<String>> {
    tauri::async_runtime::spawn_blocking(move || {
        let dialog = app.dialog().file();
        let dialog = match filter.as_deref() {
            Some("image/*") => dialog
                .set_title("插入图片")
                .add_filter("图片", &["png", "jpg", "jpeg", "webp", "gif", "bmp"]),
            Some("video/*,audio/*") => dialog.set_title("插入视频或音频").add_filter(
                "视频和音频",
                &[
                    "mp4", "webm", "mov", "m4v", "ogv", "mkv", "avi", "mp3", "wav", "m4a", "ogg",
                    "flac", "aac",
                ],
            ),
            Some(_) => dialog.set_title("插入文件"),
            None => dialog.set_title("添加项目文件"),
        };
        dialog
            .blocking_pick_files()
            .unwrap_or_default()
            .into_iter()
            .map(|file| {
                file.into_path()
                    .map(|path| path.to_string_lossy().into_owned())
                    .map_err(|_| AppError::new("INVALID_FILE", "无法读取所选文件位置"))
            })
            .collect()
    })
    .await
    .map_err(|_| AppError::new("WORKER_ERROR", "文件选择中断，请重试"))?
}

#[tauri::command]
pub async fn files_import(
    app: AppHandle,
    state: State<'_, AppState>,
    project_id: String,
    source: String,
    directory: Option<String>,
    request_id: String,
    on_progress: Channel<ImportProgress>,
) -> AppResult<ProjectFile> {
    if uuid::Uuid::parse_str(&request_id).is_err() {
        return Err(AppError::new("INVALID_REQUEST", "无效的文件操作"));
    }
    let canceled = Arc::new(AtomicBool::new(false));
    {
        let mut imports = state
            .imports
            .lock()
            .map_err(|_| AppError::new("WORKER_ERROR", "文件操作暂不可用"))?;
        if imports.contains_key(&request_id) {
            return Err(AppError::new("DUPLICATE_REQUEST", "该文件正在添加"));
        }
        imports.insert(request_id.clone(), canceled.clone());
    }
    let result = async {
        let expected = crate::portable::binding(&state.db_path)?.map(|b| b.id);
        let bootstrap = state.db_path.clone();
        let frozen = expected.clone();
        let id = request_id.clone();
        let original = PathBuf::from(&source);
        let project = project_id.clone();
        let destination = directory.clone().unwrap_or_default();
        let receipt_id = tauri::async_runtime::spawn_blocking(move || {
            let _guard = IO_LOCK
                .lock()
                .map_err(|_| AppError::new("WORKER_ERROR", "文件暂存失败"))?;
            if crate::portable::binding(&bootstrap)?.map(|b| b.id) != frozen {
                return Err(AppError::new(
                    "WORKSPACE_CHANGED",
                    "工作目录已切换，请重新添加文件",
                ));
            }
            crate::portable::recovery_manager::begin_file(
                &bootstrap,
                &id,
                &original,
                &project,
                frozen.as_deref(),
                &destination,
            )
        })
        .await
        .map_err(|_| AppError::new("WORKER_ERROR", "文件暂存中断"))??;
        let bootstrap = state.db_path.clone();
        let mut result = blocking(state.db_path.clone(), move |db| {
            if crate::portable::binding(&bootstrap)?.map(|b| b.id) != expected {
                return Err(AppError::new(
                    "WORKSPACE_CHANGED",
                    "工作目录已切换，文件已暂存本机",
                ));
            }
            let file = services::files::import_file_into(
                db,
                &project_id,
                &PathBuf::from(source),
                directory.as_deref().unwrap_or(""),
                &canceled,
                |copied, total| {
                    let _ = on_progress.send(ImportProgress { copied, total });
                },
            )?;
            db.execute(
                "INSERT OR REPLACE INTO settings(key,value) VALUES(?1,'文件已归入项目')",
                [format!("recovery_receipt:{receipt_id}")],
            )?;
            Ok(file)
        })
        .await;
        let keep = result
            .as_ref()
            .err()
            .filter(|error| error.code != "IMPORT_CANCELED")
            .map(|error| error.message.clone());
        let retained = keep.is_some();
        let bootstrap = state.db_path.clone();
        let id = request_id.clone();
        let cleanup = tauri::async_runtime::spawn_blocking(move || {
            let _guard = IO_LOCK
                .lock()
                .map_err(|_| AppError::new("WORKER_ERROR", "文件暂存整理失败"))?;
            if let Some(reason) = keep {
                crate::portable::recovery_manager::fail_file(&bootstrap, &id, &reason)
            } else {
                crate::portable::recovery_manager::retire_file(&bootstrap, &id)
            }
        })
        .await;
        if retained && matches!(cleanup, Ok(Ok(()))) {
            if let Err(error) = &mut result {
                error
                    .message
                    .push_str("；文件已暂存，可在设置的未归档内容中处理");
            }
        }
        result
    }
    .await;
    if let Ok(mut imports) = state.imports.lock() {
        imports.remove(&request_id);
    }
    crate::portable::recovery_manager::end_file(&request_id);
    let _ = app.emit("recovery-changed", ());
    result
}

#[tauri::command]
pub fn files_cancel_import(state: State<'_, AppState>, request_id: String) -> AppResult<()> {
    if let Some(canceled) = state
        .imports
        .lock()
        .map_err(|_| AppError::new("WORKER_ERROR", "无法取消文件操作"))?
        .get(&request_id)
    {
        canceled.store(true, Ordering::Relaxed);
    }
    Ok(())
}

#[tauri::command]
pub async fn files_delete(
    state: State<'_, AppState>,
    project_id: String,
    id: String,
) -> AppResult<&'static str> {
    blocking(state.db_path.clone(), move |db| {
        services::files::delete(db, &project_id, &id)
    })
    .await
}

#[tauri::command]
pub async fn files_preview(
    state: State<'_, AppState>,
    project_id: String,
    id: String,
) -> AppResult<Response> {
    let bytes = blocking_read(state.db_path.clone(), move |db| {
        services::files::preview(db, &project_id, &id)
    })
    .await?;
    Ok(Response::new(bytes))
}

#[tauri::command]
pub async fn files_reveal_directory(
    app: AppHandle,
    state: State<'_, AppState>,
    project_id: String,
    path: String,
) -> AppResult<()> {
    blocking_read(state.db_path.clone(), move |db| {
        let directory = services::files::directory(db, &project_id, &path)?;
        app.opener()
            .reveal_item_in_dir(directory)
            .map_err(|_| AppError::new("OPEN_FILE_FAILED", "无法在文件管理器中定位文件夹"))
    })
    .await
}

#[tauri::command]
pub async fn files_open(
    app: AppHandle,
    state: State<'_, AppState>,
    project_id: String,
    id: String,
    reveal: bool,
) -> AppResult<()> {
    blocking_read(state.db_path.clone(), move |db| {
        let path = services::files::resolve(db, &project_id, &id)?;
        if reveal {
            app.opener()
                .reveal_item_in_dir(&path)
                .map_err(|_| AppError::new("OPEN_FILE_FAILED", "无法在文件管理器中定位文件"))
        } else {
            if !services::files::may_open(&path) {
                return Err(AppError::new("OPEN_UNSUPPORTED", "此格式请在文件夹中打开"));
            }
            app.opener()
                .open_path(path.to_string_lossy(), None::<&str>)
                .map_err(|_| AppError::new("OPEN_FILE_FAILED", "无法打开文件，请检查默认程序"))
        }
    })
    .await
}

#[tauri::command]
pub async fn tasks_update(
    state: State<'_, AppState>,
    id: String,
    input: UpdateTask,
    binding_id: Option<String>,
) -> AppResult<Task> {
    blocking(state.db_path.clone(), move |db| {
        if let Some(expected) = binding_id {
            check_workspace(db, &expected)?;
        }
        services::tasks::update(db, &id, input)
    })
    .await
}
#[tauri::command]
pub async fn tasks_trash(
    state: State<'_, AppState>,
    id: String,
    restore: bool,
    to_inbox: Option<bool>,
) -> AppResult<()> {
    blocking(state.db_path.clone(), move |db| {
        if restore {
            services::tasks::restore(db, &id, to_inbox.unwrap_or(false))
        } else {
            services::tasks::trash(db, &id, false)
        }
    })
    .await
}

#[tauri::command]
pub async fn tasks_manage_trash(
    state: State<'_, AppState>,
    input: TrashRequest,
) -> AppResult<TrashResult> {
    let bootstrap = state.db_path.clone();
    blocking(state.db_path.clone(), move |db| {
        crate::portable::require_binding(&bootstrap, Some(&input.binding_id))?;
        services::tasks::manage_trash(db, input)
    })
    .await
}

#[tauri::command]
pub async fn projects_update(
    state: State<'_, AppState>,
    id: String,
    input: CreateProject,
) -> AppResult<Project> {
    blocking(state.db_path.clone(), move |db| {
        services::projects::update(db, &id, input)
    })
    .await
}
#[tauri::command]
pub async fn projects_delete(
    state: State<'_, AppState>,
    id: String,
    delete_files: Option<bool>,
) -> AppResult<()> {
    let path = state.db_path.clone();
    let expected = crate::portable::binding(&path)?.map(|binding| binding.id);
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = IO_LOCK
            .lock()
            .map_err(|_| AppError::new("WORKER_ERROR", "本地操作暂不可用，请重启应用"))?;
        if crate::portable::binding(&path)?.map(|binding| binding.id) != expected {
            return Err(AppError::new(
                "WORKSPACE_CHANGED",
                "工作目录已切换，请重新打开当前内容",
            ));
        }
        if delete_files.unwrap_or(false) {
            crate::portable::projects::delete_with_files(&path, &id, true)
        } else {
            crate::portable::projects::delete(&path, &id)
        }
    })
    .await
    .map_err(|_| AppError::new("WORKER_ERROR", "后台操作中断，请重试"))?
}
#[tauri::command]
pub async fn projects_set_status(
    state: State<'_, AppState>,
    id: String,
    status: String,
    policy: String,
) -> AppResult<()> {
    blocking(state.db_path.clone(), move |db| {
        services::projects::set_status(db, &id, &status, &policy)
    })
    .await
}

#[tauri::command]
pub async fn attachments_list(
    state: State<'_, AppState>,
    task_id: String,
) -> AppResult<Vec<ProjectFile>> {
    blocking_read(state.db_path.clone(), move |db| {
        services::attachments::list(db, &task_id)
    })
    .await
}
#[tauri::command]
pub async fn attachments_link(
    state: State<'_, AppState>,
    task_id: String,
    file_id: String,
    remove: bool,
) -> AppResult<()> {
    blocking(state.db_path.clone(), move |db| {
        if remove {
            services::attachments::unlink(db, &task_id, &file_id)
        } else {
            services::attachments::link(db, &task_id, &file_id)
        }
    })
    .await
}
#[tauri::command]
pub async fn attachments_import(
    state: State<'_, AppState>,
    task_id: String,
    source: String,
) -> AppResult<ProjectFile> {
    blocking(state.db_path.clone(), move |db| {
        services::attachments::import(db, &task_id, std::path::Path::new(&source))
    })
    .await
}
#[tauri::command]
pub async fn data_pending(
    state: State<'_, AppState>,
) -> AppResult<Vec<services::data::PendingOperation>> {
    blocking_read(state.db_path.clone(), move |db| services::data::pending(db)).await
}
#[tauri::command]
pub async fn data_recover(state: State<'_, AppState>, id: String) -> AppResult<()> {
    blocking(state.db_path.clone(), move |db| {
        services::data::recover(db, &id)
    })
    .await
}
#[tauri::command]
pub async fn data_action(
    app: AppHandle,
    state: State<'_, AppState>,
    action: String,
) -> AppResult<Option<String>> {
    let dialog = app.clone();
    let dialog_action = action.clone();
    let selection = tauri::async_runtime::spawn_blocking(move || {
        dialog
            .dialog()
            .file()
            .set_title(match dialog_action.as_str() {
                "backup" => "选择备份保存位置",
                "restore" => "选择WorkTodo备份文件夹",
                "import" => "选择要导入为副本的项目文件夹",
                _ => "选择新的存储文件夹",
            })
            .blocking_pick_folder()
            .map(|s| s.into_path())
    })
    .await
    .map_err(|_| AppError::new("WORKER_ERROR", "目录选择中断"))?;
    let Some(selected) = selection else {
        return Ok(None);
    };
    let selected = selected.map_err(|_| AppError::new("INVALID_DIRECTORY", "目录无效"))?;
    // Determine the action again through an explicit argument, not a path sent by the webview.
    if action == "restore" {
        let dialog = app.clone();
        let target = tauri::async_runtime::spawn_blocking(move || {
            dialog
                .dialog()
                .file()
                .set_title("选择恢复文件的空文件夹")
                .blocking_pick_folder()
                .map(|s| s.into_path())
        })
        .await
        .map_err(|_| AppError::new("WORKER_ERROR", "目录选择中断"))?;
        let Some(target) = target else {
            return Ok(None);
        };
        let target = target.map_err(|_| AppError::new("INVALID_DIRECTORY", "目录无效"))?;
        let bootstrap = state.db_path.clone();
        return tauri::async_runtime::spawn_blocking(move || {
            let _guard = IO_LOCK
                .lock()
                .map_err(|_| AppError::new("WORKER_ERROR", "数据操作暂不可用"))?;
            // Keep current data intact; restore only into a new empty directory.
            let path = crate::portable::transfer::restore(&bootstrap, &selected, &target)?;
            crate::desktop::reload_runtime(&app);
            Ok(Some(path.to_string_lossy().into_owned()))
        })
        .await
        .map_err(|_| AppError::new("WORKER_ERROR", "恢复中断"))?;
    }
    let bootstrap = state.db_path.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = IO_LOCK
            .lock()
            .map_err(|_| AppError::new("WORKER_ERROR", "数据操作暂不可用"))?;
        let path = match action.as_str() {
            "backup" => crate::portable::transfer::backup(&bootstrap, &selected)?,
            "import" => crate::portable::transfer::import_project(&bootstrap, &selected)?,
            _ => return Err(AppError::new("INVALID_ACTION", "无效的数据操作")),
        };

        Ok(Some(path.to_string_lossy().into_owned()))
    })
    .await
    .map_err(|_| AppError::new("WORKER_ERROR", "数据操作中断"))?
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopStatus {
    pub settings: DesktopSettings,
    pub autostart: bool,
    pub shortcut_error: String,
    pub middle_error: String,
    pub middle_permission: bool,
    pub input_monitoring_permission: bool,
    pub middle_listening: bool,
    pub is_macos: bool,
}
#[tauri::command]
pub async fn desktop_status(
    app: AppHandle,
    state: State<'_, AppState>,
) -> AppResult<DesktopStatus> {
    use tauri::Manager;
    use tauri_plugin_autostart::ManagerExt;
    let runtime = app.state::<crate::desktop::DesktopState>();
    let shortcut_error = runtime.shortcut_error.lock().unwrap().clone();
    let middle_error = runtime.middle_error.lock().unwrap().clone();
    let autostart = app.autolaunch().is_enabled().unwrap_or(false);
    let permissions = crate::middle_capture::permissions();
    let mouse_listening = runtime.middle_listening.load(Ordering::SeqCst);
    let registered_capture = *runtime.capture_shortcut.lock().unwrap();
    blocking_read(state.db_path.clone(), move |db| {
        let settings = services::reminders::settings(db)?;
        let middle_listening = services::reminders::validate_settings(&settings).is_ok()
            && if crate::middle_capture::mouse_button(&settings.capture_trigger).is_some() {
                mouse_listening
            } else {
                settings.middle_capture
                    && crate::desktop::capture_shortcut(&settings)? == registered_capture
                    && registered_capture.is_some()
            };
        Ok(DesktopStatus {
            settings,
            autostart,
            shortcut_error,
            middle_error,
            middle_permission: permissions.accessibility,
            input_monitoring_permission: permissions.input_monitoring,
            middle_listening,
            is_macos: cfg!(target_os = "macos"),
        })
    })
    .await
}
#[tauri::command]
pub fn middle_permission(app: AppHandle, kind: String) -> AppResult<()> {
    crate::middle_capture::open_permission(&app, &kind)
}
#[tauri::command]
pub async fn middle_retry(app: AppHandle, state: State<'_, AppState>) -> AppResult<()> {
    blocking(state.db_path.clone(), move |db| {
        crate::desktop::start_middle(&app, &services::reminders::settings(db)?);
        Ok(())
    })
    .await
}
#[tauri::command]
pub async fn desktop_save(
    app: AppHandle,
    state: State<'_, AppState>,
    input: DesktopSettings,
) -> AppResult<()> {
    use tauri::Manager;
    let rollback_app = app.clone();
    let result = blocking(state.db_path.clone(), move |db| {
        services::reminders::validate_settings(&input)?;
        let change = crate::shortcuts::prepare(&app, &input)?;
        if let Err(error) = services::reminders::save_settings(db, &input) {
            change.rollback(&app);
            return Err(error);
        }
        change.commit(&app);
        *app.state::<crate::desktop::DesktopState>()
            .shortcut_error
            .lock()
            .unwrap() = String::new();
        crate::desktop::start_middle(&app, &input);
        Ok(())
    })
    .await;
    if result.is_err() {
        crate::desktop::reload_runtime(&rollback_app);
    }
    result
}
#[tauri::command]
pub async fn desktop_autostart(
    app: AppHandle,
    state: State<'_, AppState>,
    enabled: bool,
) -> AppResult<()> {
    use tauri_plugin_autostart::ManagerExt;
    let previous = app.autolaunch().is_enabled().unwrap_or(false);
    (if enabled {
        app.autolaunch().enable()
    } else {
        app.autolaunch().disable()
    })
    .map_err(|_| AppError::new("AUTOSTART_ERROR", "无法修改开机启动设置，请检查系统权限"))?;
    let result = blocking(state.db_path.clone(), move |db| {
        db.execute(
            "INSERT OR REPLACE INTO settings(key,value) VALUES('autostart_desired',?1)",
            [if enabled { "true" } else { "false" }],
        )?;
        Ok(())
    })
    .await;
    if result.is_err() {
        let _ = if previous {
            app.autolaunch().enable()
        } else {
            app.autolaunch().disable()
        };
    }
    result
}

#[tauri::command]
pub async fn notification_test(app: AppHandle) -> AppResult<()> {
    tauri::async_runtime::spawn_blocking(move || {
        crate::notifications::permission(&app, true)?;
        crate::notifications::send(
            &app,
            "worktodo-test",
            -1,
            "WorkTodo",
            "系统通知已连接",
            None,
        )
    })
    .await
    .map_err(|_| AppError::new("WORKER_ERROR", "通知测试中断"))?
}
#[tauri::command]
pub async fn notification_status(
    app: AppHandle,
    state: State<'_, AppState>,
) -> AppResult<crate::notifications::NotificationStatus> {
    let enabled = blocking_read(state.db_path.clone(), |db| {
        Ok(services::reminders::settings(db)?.notifications)
    })
    .await?;
    tauri::async_runtime::spawn_blocking(move || {
        let permission = crate::notifications::permission(&app, false)?;
        let error = app
            .state::<crate::notifications::NotificationState>()
            .0
            .lock()
            .map(|value| value.clone())
            .unwrap_or_default();
        Ok(crate::notifications::NotificationStatus {
            permission,
            enabled,
            error,
        })
    })
    .await
    .map_err(|_| AppError::new("WORKER_ERROR", "无法读取通知状态"))?
}
#[tauri::command]
pub async fn notification_request(app: AppHandle) -> AppResult<String> {
    tauri::async_runtime::spawn_blocking(move || {
        let permission = crate::notifications::permission(&app, true)?;
        if permission == "granted" {
            if let Ok(mut error) = app
                .state::<crate::notifications::NotificationState>()
                .0
                .lock()
            {
                error.clear();
            }
        }
        let _ = tauri::Emitter::emit(&app, "reminders-changed", ());
        Ok(permission)
    })
    .await
    .map_err(|_| AppError::new("WORKER_ERROR", "通知授权中断"))?
}
#[tauri::command]
pub fn notification_settings(app: AppHandle) -> AppResult<()> {
    crate::notifications::open_settings(&app)
}
#[tauri::command]
pub async fn reminders_list(state: State<'_, AppState>) -> AppResult<Vec<Reminder>> {
    blocking_read(state.db_path.clone(), |db| services::reminders::list(db)).await
}
#[tauri::command]
pub async fn reminders_schedule(
    state: State<'_, AppState>,
    task_id: String,
    at: Option<String>,
) -> AppResult<()> {
    blocking(state.db_path.clone(), move |db| {
        services::reminders::schedule(db, &task_id, at.as_deref())
    })
    .await
}
#[tauri::command]
pub async fn reminders_action(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    action: String,
    binding_id: Option<String>,
) -> AppResult<()> {
    let path = state.db_path.clone();
    blocking(state.db_path.clone(), move |db| {
        if let Some(binding_id) = &binding_id {
            check_workspace(db, binding_id)?;
        }
        services::reminders::action(db, &id, &action)?;
        if action == "retry" {
            crate::portable::notification_delivery(&path, &id, Some("failed"))?;
        }
        Ok(())
    })
    .await?;
    let _ = app.emit("reminders-changed", ());
    Ok(())
}
fn check_workspace(db: &Connection, binding_id: &str) -> AppResult<()> {
    if services::workspace::status(db)?
        .binding_id
        .as_deref()
        .unwrap_or("")
        != binding_id
    {
        return Err(AppError::new(
            "WORKSPACE_CHANGED",
            "工作目录已切换，请重新打开当前内容",
        ));
    }
    Ok(())
}
#[tauri::command]
pub async fn custom_reminders_list(
    state: State<'_, AppState>,
    binding_id: String,
) -> AppResult<Vec<services::custom_reminders::Rule>> {
    blocking_read(state.db_path.clone(), move |db| {
        check_workspace(db, &binding_id)?;
        services::custom_reminders::list(db)
    })
    .await
}
#[tauri::command]
pub async fn custom_reminders_save(
    app: AppHandle,
    state: State<'_, AppState>,
    binding_id: String,
    input: services::custom_reminders::RuleInput,
) -> AppResult<services::custom_reminders::Rule> {
    let saved = blocking(state.db_path.clone(), move |db| {
        check_workspace(db, &binding_id)?;
        services::custom_reminders::save(db, input)
    })
    .await?;
    let _ = app.emit("reminders-changed", ());
    Ok(saved)
}
#[tauri::command]
pub async fn custom_reminders_action(
    app: AppHandle,
    state: State<'_, AppState>,
    binding_id: String,
    id: String,
    action: String,
) -> AppResult<()> {
    blocking(state.db_path.clone(), move |db| {
        check_workspace(db, &binding_id)?;
        services::custom_reminders::action(db, &id, &action)
    })
    .await?;
    let _ = app.emit("reminders-changed", ());
    Ok(())
}
#[tauri::command]
pub async fn capture_clipboard(app: AppHandle) -> AppResult<crate::desktop::Capture> {
    tauri::async_runtime::spawn_blocking(move || crate::desktop::clipboard(&app))
        .await
        .map_err(|_| AppError::new("WORKER_ERROR", "剪贴板读取中断"))?
}
#[tauri::command]
pub fn capture_selection(app: AppHandle) -> AppResult<Option<crate::desktop::Capture>> {
    use tauri::Manager;
    app.state::<crate::desktop::DesktopState>()
        .capture_ready
        .store(true, Ordering::SeqCst);
    let selection = app
        .state::<crate::desktop::DesktopState>()
        .selection
        .lock()
        .unwrap()
        .take();
    if selection.is_some() {
        return Ok(selection);
    }
    let _guard = IO_LOCK
        .lock()
        .map_err(|_| AppError::new("WORKER_ERROR", "草稿操作暂不可用"))?;
    let image = crate::portable::saved_capture_image(&app.state::<AppState>().db_path)?;
    let has_image = image.is_some();
    *app.state::<crate::desktop::DesktopState>()
        .image
        .lock()
        .unwrap() = image;
    Ok(has_image.then_some(crate::desktop::Capture {
        text: String::new(),
        has_image,
        error: None,
    }))
}
#[tauri::command]
pub fn capture_image(app: AppHandle) -> AppResult<Response> {
    use tauri::Manager;
    let state = app.state::<crate::desktop::DesktopState>();
    let slot = state.image.lock().unwrap();
    let file = slot
        .as_ref()
        .ok_or_else(|| AppError::new("IMAGE_NOT_FOUND", "采集图片已失效，请重新读取"))?;
    Ok(Response::new(std::fs::read(file)?))
}
#[tauri::command]
pub fn capture_show(app: AppHandle) -> AppResult<()> {
    crate::desktop::show_capture(&app)
}
#[tauri::command]
pub async fn capture_save(
    app: AppHandle,
    state: State<'_, AppState>,
    input: UpdateTask,
    include_image: bool,
    request_id: String,
    binding_id: Option<String>,
) -> AppResult<Task> {
    use tauri::{Emitter, Manager};
    let action_app = app.clone();
    let bootstrap = state.db_path.clone();
    let task = blocking(state.db_path.clone(), move |db| {
        crate::portable::require_binding(&bootstrap, binding_id.as_deref())?;
        if services::tasks::list(db)?
            .iter()
            .any(|task| task.id == request_id)
        {
            return crate::portable::save_capture_task(db, input, None, &request_id);
        }
        let image = if include_image {
            let state = action_app.state::<crate::desktop::DesktopState>();
            let image = state.image.lock().unwrap().clone();
            Some(image.ok_or_else(|| AppError::new("IMAGE_NOT_FOUND", "图片已失效，请重新读取"))?)
        } else {
            None
        };
        crate::portable::save_capture_task(db, input, image.as_deref(), &request_id)
    })
    .await?;
    *app.state::<crate::desktop::DesktopState>()
        .image
        .lock()
        .unwrap() = None;
    let _ = app.emit("workspace-changed", ());
    Ok(task)
}
#[tauri::command]
pub fn capture_discard(app: AppHandle, binding_id: Option<String>) -> AppResult<()> {
    use tauri::Manager;
    let _guard = IO_LOCK
        .lock()
        .map_err(|_| AppError::new("WORKER_ERROR", "草稿操作暂不可用"))?;
    let bootstrap = &app.state::<AppState>().db_path;
    crate::portable::require_binding(bootstrap, binding_id.as_deref())?;
    crate::portable::discard_image(bootstrap)?;
    *app.state::<crate::desktop::DesktopState>()
        .image
        .lock()
        .unwrap() = None;
    Ok(())
}

#[tauri::command]
pub async fn tasks_create_full(
    state: State<'_, AppState>,
    input: UpdateTask,
    binding_id: Option<String>,
) -> AppResult<Task> {
    blocking(state.db_path.clone(), move |db| {
        if let Some(expected) = binding_id {
            check_workspace(db, &expected)?;
        }
        services::tasks::create_full(db, input)
    })
    .await
}

#[tauri::command]
pub async fn preference_get(state: State<'_, AppState>, key: String) -> AppResult<Option<String>> {
    blocking_read(state.db_path.clone(), move |db| {
        services::preferences::get(db, &key)
    })
    .await
}
#[tauri::command]
pub async fn preference_set(
    app: AppHandle,
    state: State<'_, AppState>,
    key: String,
    value: String,
    binding_id: Option<String>,
    draft_project_id: Option<String>,
) -> AppResult<()> {
    use tauri::Emitter;
    let changed_key = key.clone();
    let recovery_text = value.clone();
    let expected = binding_id.clone();
    let bootstrap = state.db_path.clone();
    let result = blocking(state.db_path.clone(), move |db| {
        crate::portable::require_binding(&bootstrap, binding_id.as_deref())?;
        services::preferences::set(db, &key, &value)?;
        if key == "capture_draft" {
            if let Some(project) = draft_project_id {
                services::preferences::set(db, "capture_project", &project)?;
            }
        }
        Ok(())
    })
    .await;
    if let Err(mut error) = result {
        if changed_key == "capture_draft" && !recovery_text.trim().is_empty() {
            let _guard = IO_LOCK
                .lock()
                .map_err(|_| AppError::new("WORKER_ERROR", "恢复稿暂存失败"))?;
            match crate::portable::recovery::save(
                &state.db_path,
                expected.as_deref(),
                Some(&recovery_text),
                None,
                &error.message,
            ) {
                Ok(_) => error.message.push_str("；草稿已暂存本机，尚未写入工作目录"),
                Err(_) => error
                    .message
                    .push_str("；本机暂存也失败，请保留当前窗口内容"),
            }
        }
        return Err(error);
    }

    if changed_key == "strict_offline" && recovery_text == "true" {
        app.state::<crate::updates::UpdateState>().cancel();
    }
    let _ = app.emit("preference-changed", changed_key);
    Ok(())
}
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalDataPaths {
    database: String,
    projects: Option<String>,
}
#[tauri::command]
pub async fn local_data_paths(state: State<'_, AppState>) -> AppResult<LocalDataPaths> {
    let bootstrap = state.db_path.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let info = crate::portable::info(&bootstrap)?;
        Ok(LocalDataPaths {
            database: info["database"].as_str().unwrap_or("").into(),
            projects: info["root"].as_str().map(str::to_owned),
        })
    })
    .await
    .map_err(|_| AppError::new("WORKER_ERROR", "读取位置中断"))?
}

#[tauri::command]
pub async fn projects_copy_path(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> AppResult<()> {
    use tauri_plugin_clipboard_manager::ClipboardExt;
    let path = blocking_read(state.db_path.clone(), move |db| {
        services::projects::folder(db, &id)
    })
    .await?;
    app.clipboard()
        .write_text(path.to_string_lossy().into_owned())
        .map_err(|_| AppError::new("CLIPBOARD_ERROR", "无法复制项目路径，请重试"))
}

#[tauri::command]
pub fn projects_open_link(app: AppHandle, url: String) -> AppResult<()> {
    let url = services::projects::validated_url(&url)?;
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|e| AppError::new("OPEN_LINK_FAILED", &e.to_string()))
}

#[tauri::command]
pub async fn projects_extract_link_icon(
    state: State<'_, AppState>,
    url: String,
) -> AppResult<String> {
    let bootstrap = state.db_path.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = IO_LOCK
            .lock()
            .map_err(|_| AppError::new("WORKER_ERROR", "本地操作暂不可用"))?;
        if crate::portable::strict_offline(&bootstrap)? {
            return Err(AppError::new(
                "OFFLINE_MODE",
                "严格离线已开启，请使用品牌图标或名称首字",
            ));
        }
        services::link_icons::extract(&url)
    })
    .await
    .map_err(|_| AppError::new("ICON_UNAVAILABLE", "网站图标提取中断，请重试"))?
}

#[tauri::command]
pub fn app_version_info(app: AppHandle) -> serde_json::Value {
    serde_json::json!({
        "version": app.package_info().version.to_string(),
        "platform": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
    })
}

#[tauri::command]
pub async fn storage_info(state: State<'_, AppState>) -> AppResult<serde_json::Value> {
    let path = state.db_path.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = IO_LOCK
            .lock()
            .map_err(|_| AppError::new("WORKER_ERROR", "本地操作暂不可用"))?;
        crate::portable::info(&path)
    })
    .await
    .map_err(|_| AppError::new("WORKER_ERROR", "读取存储状态中断"))?
}
#[tauri::command]
pub async fn storage_clear_cache(state: State<'_, AppState>) -> AppResult<()> {
    let path = state.db_path.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = IO_LOCK
            .lock()
            .map_err(|_| AppError::new("WORKER_ERROR", "本地操作暂不可用"))?;
        crate::portable::clear_cache(&path)
    })
    .await
    .map_err(|_| AppError::new("WORKER_ERROR", "重建缓存中断"))?
}

#[tauri::command]
pub async fn storage_recovery_action(
    app: AppHandle,
    state: State<'_, AppState>,
    action: String,
) -> AppResult<Option<String>> {
    if action != "diagnostic" {
        return Err(AppError::new(
            "VALIDATION_ERROR",
            "请在未归档内容中逐项处理",
        ));
    }
    let selection = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title("选择诊断副本导出位置")
            .blocking_pick_folder()
    })
    .await
    .map_err(|_| AppError::new("WORKER_ERROR", "目录选择中断"))?;
    let Some(selection) = selection else {
        return Ok(None);
    };
    let destination = selection
        .into_path()
        .map_err(|_| AppError::new("INVALID_PATH", "目录无效"))?;
    let bootstrap = state.db_path.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = IO_LOCK
            .lock()
            .map_err(|_| AppError::new("WORKER_ERROR", "本地操作暂不可用"))?;
        Ok(Some(
            crate::portable::transfer::rescue(&bootstrap, &destination)?
                .to_string_lossy()
                .into_owned(),
        ))
    })
    .await
    .map_err(|_| AppError::new("WORKER_ERROR", "诊断副本导出中断"))?
}

#[tauri::command]
pub fn desktop_quit(app: AppHandle) {
    use tauri::Manager;
    app.state::<crate::desktop::DesktopState>()
        .flush_exit
        .store(true, Ordering::SeqCst);
    app.exit(0);
}

#[tauri::command]
pub async fn files_changed(
    state: State<'_, AppState>,
    project_id: String,
) -> AppResult<Vec<String>> {
    blocking_read(state.db_path.clone(), move |db| {
        crate::portable::file_versions::changed(db, &project_id)
    })
    .await
}
#[tauri::command]
pub async fn files_accept_changes(
    state: State<'_, AppState>,
    project_id: String,
    ids: Vec<String>,
) -> AppResult<()> {
    blocking(state.db_path.clone(), move |db| {
        crate::portable::file_versions::accept(db, &project_id, ids)
    })
    .await
}

fn check_code_workspace(db: &Connection, binding_id: &str, write: bool) -> AppResult<()> {
    let status = services::workspace::status(db)?;
    if status.binding_id.as_deref().unwrap_or("") != binding_id {
        return Err(AppError::new(
            "WORKSPACE_CHANGED",
            "工作目录已切换，请重新打开代码空间",
        ));
    }
    if write && status.read_only {
        return Err(AppError::new("READ_ONLY", "当前工作目录只读"));
    }
    Ok(())
}
fn code_folder(
    db: &Connection,
    project_id: &str,
    code_id: &str,
    binding_id: &str,
    write: bool,
) -> AppResult<PathBuf> {
    check_code_workspace(db, binding_id, write)?;
    services::code_directories::folder(db, project_id, code_id)
}
#[tauri::command]
pub async fn code_pick_directory(
    app: AppHandle,
    state: State<'_, AppState>,
    project_id: String,
    binding_id: String,
) -> AppResult<Option<String>> {
    let pid = project_id.clone();
    let binding = binding_id.clone();
    let root = blocking_read(state.db_path.clone(), move |db| {
        check_code_workspace(db, &binding, true)?;
        services::code_directories::records(db, &pid)?;
        Ok(services::projects::folder(db, &pid).ok())
    })
    .await?;
    let selected = tauri::async_runtime::spawn_blocking(move || {
        let picker = app.dialog().file().set_title("选择代码目录");
        let picker = if let Some(root) = root {
            picker.set_directory(root)
        } else {
            picker
        };
        picker.blocking_pick_folder()
    })
    .await
    .map_err(|_| AppError::new("WORKER_ERROR", "目录选择中断"))?;
    let Some(selected) = selected else {
        return Ok(None);
    };
    let selected = selected
        .into_path()
        .map_err(|_| AppError::new("INVALID_PATH", "目录无效"))?;
    blocking_read(state.db_path.clone(), move |db| {
        check_code_workspace(db, &binding_id, true)?;
        services::code_directories::records(db, &project_id)?;
        let root = services::projects::folder(db, &project_id).ok();
        services::code_directories::selected_path(root.as_deref(), &selected).map(Some)
    })
    .await
}
#[tauri::command]
pub async fn code_save_directory(
    state: State<'_, AppState>,
    project_id: String,
    binding_id: String,
    code_id: Option<String>,
    name: String,
    path: String,
) -> AppResult<Vec<CodeDirectory>> {
    blocking(state.db_path.clone(), move |db| {
        check_code_workspace(db, &binding_id, true)?;
        services::code_directories::save(db, &project_id, code_id.as_deref(), &name, &path)
    })
    .await
}
#[tauri::command]
pub async fn code_remove_directory(
    state: State<'_, AppState>,
    project_id: String,
    binding_id: String,
    code_id: String,
) -> AppResult<Vec<CodeDirectory>> {
    blocking(state.db_path.clone(), move |db| {
        check_code_workspace(db, &binding_id, true)?;
        services::code_directories::remove(db, &project_id, &code_id)
    })
    .await
}
#[tauri::command]
pub async fn code_open_directory(
    app: AppHandle,
    state: State<'_, AppState>,
    project_id: String,
    code_id: String,
    binding_id: String,
) -> AppResult<()> {
    blocking_read(state.db_path.clone(), move |db| {
        let folder = code_folder(db, &project_id, &code_id, &binding_id, false)?;
        app.opener()
            .open_path(folder.to_string_lossy(), None::<&str>)
            .map_err(|_| AppError::new("OPEN_DIRECTORY_FAILED", "无法打开代码文件夹"))
    })
    .await
}

#[tauri::command]
pub async fn code_open_terminal(
    state: State<'_, AppState>,
    project_id: String,
    code_id: String,
    binding_id: String,
) -> AppResult<()> {
    blocking_read(state.db_path.clone(), move |db| {
        let folder = code_folder(db, &project_id, &code_id, &binding_id, false)?;
        services::terminal::open(&folder)
    })
    .await
}

#[tauri::command]
pub async fn code_inspect(
    state: State<'_, AppState>,
    project_id: String,
    code_id: String,
    binding_id: String,
) -> AppResult<services::code_space::GitInfo> {
    let folder = blocking_read(state.db_path.clone(), move |db| {
        code_folder(db, &project_id, &code_id, &binding_id, false)
    })
    .await;
    let folder = match folder {
        Ok(folder) => folder,
        Err(error)
            if [
                "CODE_DIRECTORY_UNAVAILABLE",
                "FILESYSTEM_ERROR",
                "UNSAFE_DIRECTORY",
            ]
            .contains(&error.code.as_str()) =>
        {
            return Ok(services::code_space::GitInfo {
                state: "missing".into(),
                message: "代码目录不可用，请重新选择或取消关联".into(),
                ..Default::default()
            });
        }
        Err(error) => return Err(error),
    };
    tauri::async_runtime::spawn_blocking(move || services::code_space::inspect(&folder))
        .await
        .map_err(|_| AppError::new("WORKER_ERROR", "Git 状态读取中断"))?
}

#[tauri::command]
pub async fn code_check_remote(
    state: State<'_, AppState>,
    project_id: String,
    code_id: String,
    binding_id: String,
) -> AppResult<services::code_space::RemoteGitInfo> {
    let folder = blocking_read(state.db_path.clone(), move |db| {
        code_folder(db, &project_id, &code_id, &binding_id, false)
    })
    .await?;
    tauri::async_runtime::spawn_blocking(move || services::code_space::check_remote(&folder))
        .await
        .map_err(|_| AppError::new("WORKER_ERROR", "远程分支状态读取中断"))?
}

#[tauri::command]
pub async fn code_scan(
    state: State<'_, AppState>,
    project_id: String,
    code_id: String,
    binding_id: String,
    request_id: String,
    on_progress: Channel<services::code_space::CodeProgress>,
) -> AppResult<services::code_space::SpaceUsage> {
    if uuid::Uuid::parse_str(&request_id).is_err() {
        return Err(AppError::new("INVALID_REQUEST", "无效的统计请求"));
    }
    let key = format!("code:{request_id}");
    let canceled = Arc::new(AtomicBool::new(false));
    {
        let mut jobs = state
            .imports
            .lock()
            .map_err(|_| AppError::new("WORKER_ERROR", "体积统计暂不可用"))?;
        if jobs.contains_key(&key) || jobs.keys().filter(|k| k.starts_with("code:")).count() >= 3 {
            return Err(AppError::new("SCAN_BUSY", "已有体积统计进行中，请稍后重试"));
        }
        jobs.insert(key.clone(), canceled.clone());
    }
    let result = async {
        let folder = blocking_read(state.db_path.clone(), move |db| {
            code_folder(db, &project_id, &code_id, &binding_id, false)
        })
        .await?;
        if canceled.load(Ordering::Relaxed) {
            return Err(AppError::new("CANCELED", "已取消体积统计"));
        }
        tauri::async_runtime::spawn_blocking(move || {
            services::code_space::scan(&folder, &canceled, |progress| {
                if on_progress.send(progress).is_err() {
                    canceled.store(true, Ordering::Relaxed);
                }
            })
        })
        .await
        .map_err(|_| AppError::new("WORKER_ERROR", "体积统计中断"))?
    }
    .await;
    if let Ok(mut jobs) = state.imports.lock() {
        jobs.remove(&key);
    }
    result
}

#[tauri::command]
pub fn code_cancel_scan(state: State<'_, AppState>, request_id: String) -> AppResult<()> {
    if let Some(canceled) = state
        .imports
        .lock()
        .map_err(|_| AppError::new("WORKER_ERROR", "无法取消统计"))?
        .get(&format!("code:{request_id}"))
    {
        canceled.store(true, Ordering::Relaxed);
    }
    Ok(())
}

#[tauri::command]
pub async fn code_clean(
    state: State<'_, AppState>,
    project_id: String,
    code_id: String,
    binding_id: String,
    targets: Vec<services::code_space::Dependency>,
    on_progress: Channel<services::code_space::CodeProgress>,
) -> AppResult<services::code_space::CleanResult> {
    // Keep the workspace binding and project directory stable for the destructive operation.
    // This read transaction holds the directory lock without rewriting application metadata.
    blocking_read(state.db_path.clone(), move |db| {
        let folder = code_folder(db, &project_id, &code_id, &binding_id, true)?;
        services::code_space::clean(&folder, &targets, |progress| {
            let _ = on_progress.send(progress);
        })
    })
    .await
}

#[tauri::command]
pub async fn code_reveal(
    app: AppHandle,
    state: State<'_, AppState>,
    project_id: String,
    code_id: String,
    binding_id: String,
    path: String,
) -> AppResult<()> {
    blocking_read(state.db_path.clone(), move |db| {
        let folder = code_folder(db, &project_id, &code_id, &binding_id, false)?;
        let relative = std::path::Path::new(&path);
        if relative.is_absolute()
            || !relative
                .components()
                .all(|c| matches!(c, std::path::Component::Normal(_)))
        {
            return Err(AppError::new("INVALID_PATH", "文件位置无效"));
        }
        let mut parent = folder;
        for component in relative
            .parent()
            .unwrap_or(std::path::Path::new(""))
            .components()
        {
            let next = parent.join(component);
            match std::fs::symlink_metadata(&next) {
                Ok(meta) if meta.is_dir() && !services::files::is_link(&meta) => parent = next,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => break,
                _ => {
                    return Err(AppError::new(
                        "DIRECTORY_CHANGED",
                        "文件夹已变化，请刷新 Git 状态",
                    ))
                }
            }
        }
        app.opener()
            .open_path(parent.to_string_lossy(), None::<&str>)
            .map_err(|_| AppError::new("OPEN_DIRECTORY_FAILED", "无法打开文件所在文件夹"))
    })
    .await
}

#[tauri::command]
pub async fn notes_list(state: State<'_, AppState>) -> AppResult<Vec<services::notes::WorkNote>> {
    blocking_read(state.db_path.clone(), |db| services::notes::list(db)).await
}
#[tauri::command]
pub async fn notes_save(
    state: State<'_, AppState>,
    binding_id: String,
    input: services::notes::NoteInput,
) -> AppResult<services::notes::WorkNote> {
    let bootstrap = state.db_path.clone();
    blocking(state.db_path.clone(), move |db| {
        check_workspace(db, &binding_id)?;
        services::notes::save(&bootstrap, db, input)
    })
    .await
}
#[tauri::command]
pub async fn notes_delete(
    state: State<'_, AppState>,
    binding_id: String,
    id: String,
) -> AppResult<()> {
    blocking(state.db_path.clone(), move |db| {
        check_workspace(db, &binding_id)?;
        services::notes::delete(db, &id)
    })
    .await
}

#[tauri::command]
pub async fn notes_manage_trash(
    state: State<'_, AppState>,
    input: TrashRequest,
) -> AppResult<TrashResult> {
    let bootstrap = state.db_path.clone();
    blocking(state.db_path.clone(), move |db| {
        crate::portable::require_binding(&bootstrap, Some(&input.binding_id))?;
        services::notes::manage_trash(db, input)
    })
    .await
}

#[tauri::command]
pub async fn notes_stage(
    state: State<'_, AppState>,
    binding_id: String,
    draft_id: String,
    source: String,
) -> AppResult<services::note_files::Attachment> {
    let bootstrap = state.db_path.clone();
    let path = PathBuf::from(source);
    blocking_read(state.db_path.clone(), move |db| {
        check_workspace(db, &binding_id)?;
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| crate::portable::io::invalid("文件名无效"))?;
        services::note_files::stage(&bootstrap, &draft_id, Some(&path), name, None)
    })
    .await
}
#[tauri::command]
pub async fn notes_paste(
    state: State<'_, AppState>,
    request: tauri::ipc::Request<'_>,
) -> AppResult<services::note_files::Attachment> {
    let header = |key: &str| {
        request
            .headers()
            .get(key)
            .and_then(|h| h.to_str().ok())
            .unwrap_or("")
            .to_owned()
    };
    let binding = header("x-binding");
    let draft = header("x-draft");
    let extension = header("x-image");
    let name = format!(
        "截图-{}.{}",
        chrono::Local::now().format("%Y%m%d-%H%M%S"),
        extension
    );
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err(crate::portable::io::invalid("剪贴板图片无效"));
    };
    if services::files::image_mime(&name).is_none()
        || bytes.len() as u64 > services::files::IMAGE_LIMIT
    {
        return Err(crate::portable::io::invalid("请粘贴 20 MB 以内的图片"));
    }
    let bytes = bytes.clone();
    let bootstrap = state.db_path.clone();
    blocking_read(state.db_path.clone(), move |db| {
        check_workspace(db, &binding)?;
        services::note_files::stage(&bootstrap, &draft, None, &name, Some(bytes))
    })
    .await
}
#[tauri::command]
pub async fn notes_file_path(
    state: State<'_, AppState>,
    binding_id: String,
    project_id: String,
    id: String,
) -> AppResult<String> {
    blocking_read(state.db_path.clone(), move |db| {
        check_workspace(db, &binding_id)?;
        Ok(services::files::resolve(db, &project_id, &id)?
            .to_string_lossy()
            .into_owned())
    })
    .await
}
