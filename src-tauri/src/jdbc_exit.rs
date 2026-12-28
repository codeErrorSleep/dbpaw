use crate::state::AppState;
use dbpaw_core::db::drivers::jdbc::SessionAction;
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
use tauri_plugin_store::StoreExt;

use crate::error::AppError;

pub(crate) fn admit(state: &AppState) -> Result<tokio::sync::RwLockReadGuard<'_, bool>, AppError> {
    let guard = state
        .jdbc_leaving
        .try_read()
        .map_err(|_| AppError::validation("JDBC exit in progress"))?;
    if *guard || state.jdbc_exit_prompt.load(Ordering::Acquire) {
        return Err(AppError::validation("JDBC exit in progress"));
    }
    Ok(guard)
}

fn chinese(app: &AppHandle) -> bool {
    app.store("settings.json")
        .ok()
        .and_then(|s| s.get("language"))
        .and_then(|l| l.as_str().map(|s| s.starts_with("zh")))
        .unwrap_or(false)
}

// The OS can ignore prevent_exit for restart requests. Check before invoking the updater.
pub(crate) async fn check_update(state: &AppState, restart: bool) -> Result<(), AppError> {
    let mut leaving = state
        .jdbc_leaving
        .try_write()
        .map_err(|_| AppError::validation("Wait for JDBC operations before updating."))?;
    if *leaving
        || state.jdbc_exit_prompt.load(Ordering::Acquire)
        || !state.pool_manager.pending_jdbc().await.is_empty()
    {
        return Err(AppError::validation(
            "Commit or roll back JDBC transactions before updating.",
        ));
    }
    *leaving = restart;
    Ok(())
}

#[tauri::command]
pub async fn jdbc_prepare_update(app: AppHandle, restart: bool) -> Result<(), AppError> {
    if let Err(error) = check_update(&app.state::<AppState>(), restart).await {
        app.dialog()
            .message(if chinese(&app) {
                "请先等待 JDBC 操作结束，并提交或回滚未完成的事务，再进行更新。".to_owned()
            } else {
                error.to_string()
            })
            .kind(MessageDialogKind::Warning)
            .show(|_| {});
        return Err(error);
    }
    if restart {
        app.request_restart();
    }
    Ok(())
}

/// Called from both window close and OS quit. Only read local snapshots on
/// the event thread. Transaction I/O always runs on the async runtime.
pub fn prompt(app: &AppHandle) -> bool {
    let state = app.state::<AppState>();
    if state.jdbc_exit_prompt.load(Ordering::Acquire) {
        return true;
    }
    let Ok(mut leaving) = state.jdbc_leaving.try_write() else {
        app.dialog()
            .message(if chinese(app) {
                "请等待 JDBC 操作结束或取消操作后再退出。"
            } else {
                "Wait for JDBC operations to finish or cancel them before quitting."
            })
            .kind(MessageDialogKind::Warning)
            .show(|_| {});
        return true;
    };
    let pending = tauri::async_runtime::block_on(state.pool_manager.pending_jdbc());
    if pending.is_empty() {
        *leaving = true;
        return false;
    }
    if state.jdbc_exit_prompt.swap(true, Ordering::AcqRel) {
        return true;
    }
    let zh = chinese(app);
    let count = pending.len();
    let (message, quit, cancel, failed) = if zh {
        (format!("有 {count} 个 JDBC 连接可能存在未提交的修改。退出将回滚这些事务。要保留修改，请取消并先提交。"),"回滚并退出","取消","未能完成所有回滚，应用仍将保持打开。请检查各连接的事务状态。")
    } else {
        (format!("{count} JDBC connection(s) may have uncommitted changes. Quitting will roll back these transactions. Cancel and commit first to keep the changes."),"Roll back and quit","Cancel","Could not complete all rollbacks. The app will remain open. Check each connection before retrying.")
    };
    let handle = app.clone();
    tracing::debug!(count, "Prompting before JDBC exit");
    let dialog = app.dialog().message(message);
    #[cfg(desktop)]
    let dialog = match app.get_webview_window("main") {
        Some(window) => dialog.parent(&window),
        None => dialog,
    };
    dialog
        .title("DbPaw")
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom(
            quit.into(),
            cancel.into(),
        ))
        .show(move |confirmed| {
            tracing::debug!(confirmed, "JDBC exit prompt resolved");
            tauri::async_runtime::spawn(async move {
                let state = handle.state::<AppState>();
                let mut done = confirmed;
                if confirmed {
                    for (_, driver, revision) in pending {
                        if driver
                            .jdbc_session(SessionAction::Rollback { revision })
                            .await
                            .is_err()
                        {
                            done = false;
                            break;
                        }
                    }
                }
                if done {
                    *state.jdbc_leaving.write().await = true;
                }
                state.jdbc_exit_prompt.store(false, Ordering::Release);
                if done {
                    tracing::debug!("JDBC exit rollbacks complete");
                    handle.exit(0);
                } else if confirmed {
                    handle
                        .dialog()
                        .message(failed)
                        .kind(MessageDialogKind::Error)
                        .show(|_| {});
                }
            });
        });
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn update_and_jdbc_work_exclude_each_other() {
        let state = AppState::new();
        let work = admit(&state).unwrap();
        assert!(check_update(&state, true).await.is_err());
        drop(work);
        check_update(&state, false).await.unwrap();
        assert!(admit(&state).is_ok());
        check_update(&state, true).await.unwrap();
        assert!(admit(&state).is_err());
    }
}
