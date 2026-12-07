//! Desktop backup IPC. Only native pickers provide paths; the frontend supplies no file paths.

use crate::{
    app_data_dir,
    storage::{self, backup, restore},
};
use tauri::Manager;
use tauri_plugin_dialog::DialogExt;

#[tauri::command]
pub(crate) async fn create_backup(
    app: tauri::AppHandle,
) -> Result<Option<backup::BackupResult>, String> {
    let data_dir = app_data_dir(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let window = app.get_webview_window("main");
        let mut picker = app
            .dialog()
            .file()
            .set_title("创建完整备份")
            .add_filter("TradeQuill 备份", &["tqbackup"])
            .set_file_name(format!(
                "TradeQuill-备份-{}.tqbackup",
                chrono::Local::now().format("%Y%m%d-%H%M%S")
            ));
        if let Some(window) = &window {
            picker = picker.set_parent(window);
        }
        let Some(selected) = picker.blocking_save_file() else {
            return Ok(None);
        };
        let path = selected.into_path().map_err(|error| error.to_string())?;
        backup::create_backup(&data_dir, &path).map(Some)
    })
    .await
    .map_err(|error| format!("备份任务未完成：{error}"))?
}

#[tauri::command]
pub(crate) async fn verify_backup(
    app: tauri::AppHandle,
) -> Result<Option<backup::Manifest>, String> {
    let data_dir = app_data_dir(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let Some(path) = pick_backup_file(&app, "校验备份文件")? else {
            return Ok(None);
        };
        {
            let _access = storage::shared_access()?;
            storage::initialize(data_dir.clone())?;
        }
        backup::verify_backup(&data_dir, &path).map(Some)
    })
    .await
    .map_err(|error| format!("备份校验未完成：{error}"))?
}

fn pick_backup_file(
    app: &tauri::AppHandle,
    title: &str,
) -> Result<Option<std::path::PathBuf>, String> {
    let window = app.get_webview_window("main");
    let mut picker = app
        .dialog()
        .file()
        .set_title(title)
        .add_filter("TradeQuill 备份", &["tqbackup"]);
    if let Some(window) = &window {
        picker = picker.set_parent(window);
    }
    picker
        .blocking_pick_file()
        .map(|selected| selected.into_path().map_err(|error| error.to_string()))
        .transpose()
}

#[tauri::command]
pub(crate) async fn prepare_restore(
    app: tauri::AppHandle,
) -> Result<Option<restore::RestorePreparation>, String> {
    let data_dir = app_data_dir(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let Some(path) = pick_backup_file(&app, "从备份恢复")? else {
            return Ok(None);
        };
        app.state::<restore::RestoreRuntime>()
            .prepare_restore(&data_dir, &path)
            .map(Some)
    })
    .await
    .map_err(|error| format!("恢复准备未完成：{error}"))?
}

#[tauri::command]
pub(crate) async fn confirm_restore(
    app: tauri::AppHandle,
    token: String,
) -> Result<restore::RestoreResult, String> {
    let data_dir = app_data_dir(&app)?;
    // A reply in flight belongs to the database being replaced.
    app.state::<crate::ChatRuntime>().0.cancel();
    tauri::async_runtime::spawn_blocking(move || {
        app.state::<restore::RestoreRuntime>()
            .confirm_restore(&data_dir, &token)
    })
    .await
    .map_err(|error| format!("恢复任务未完成：{error}"))?
}

#[tauri::command]
pub(crate) async fn cancel_restore(app: tauri::AppHandle, token: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        app.state::<restore::RestoreRuntime>()
            .cancel_restore(&token)
    })
    .await
    .map_err(|error| format!("取消恢复未完成：{error}"))?
}

#[tauri::command]
pub(crate) async fn cleanup_restore_previous(app: tauri::AppHandle) -> Result<(), String> {
    let data_dir = app_data_dir(&app)?;
    tauri::async_runtime::spawn_blocking(move || restore::cleanup_restore_previous(&data_dir))
        .await
        .map_err(|error| format!("清理恢复副本未完成：{error}"))?
}
