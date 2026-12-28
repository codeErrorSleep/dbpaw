use crate::state::AppState;
use dbpaw_core::db::drivers::jdbc::SessionAction;
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
use tauri_plugin_store::StoreExt;

/// Called from both window close and OS quit. Only read local snapshots on
/// the event thread. Transaction I/O always runs on the async runtime.
pub fn prompt(app: &AppHandle) -> bool {
    let state = app.state::<AppState>();
    if state.jdbc_exit_prompt.load(Ordering::Acquire) {
        return true;
    }
    let pending = tauri::async_runtime::block_on(state.pool_manager.pending_jdbc());
    if pending.is_empty() {
        return false;
    }
    if state.jdbc_exit_prompt.swap(true, Ordering::AcqRel) {
        return true;
    }
    let zh = app
        .store("settings.json")
        .ok()
        .and_then(|s| s.get("language"))
        .and_then(|l| l.as_str().map(|s| s.starts_with("zh")))
        .unwrap_or(false);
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
