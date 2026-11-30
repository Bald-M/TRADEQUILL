//! Desktop backup IPC. Only native pickers provide paths; the frontend supplies no file paths.

use crate::{
    app_data_dir,
    storage::{self, backup},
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
        let window = app.get_webview_window("main");
        let mut picker = app
            .dialog()
            .file()
            .set_title("校验备份文件")
            .add_filter("TradeQuill 备份", &["tqbackup"]);
        if let Some(window) = &window {
            picker = picker.set_parent(window);
        }
        let Some(selected) = picker.blocking_pick_file() else {
            return Ok(None);
        };
        let path = selected.into_path().map_err(|error| error.to_string())?;
        {
            let _access = storage::shared_access()?;
            storage::initialize(data_dir.clone())?;
        }
        backup::verify_backup(&data_dir, &path).map(Some)
    })
    .await
    .map_err(|error| format!("备份校验未完成：{error}"))?
}
