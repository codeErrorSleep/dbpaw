use crate::{error::AppError, state::AppState};
use dbpaw_core::db::drivers::jdbc::{manager, Profile, SessionAction, SessionInfo};
use tauri::{ipc::Channel, State};

use crate::db::drivers::DatabaseDriver;
use std::sync::Arc;

pub(super) async fn dispatch_guard(
    state: &AppState,
    id: i64,
) -> Result<
    (
        tokio::sync::RwLockReadGuard<'_, bool>,
        tokio::sync::OwnedRwLockReadGuard<()>,
    ),
    AppError,
> {
    let admission = crate::jdbc_exit::admit(state)?;
    let session = state
        .dispatch_gate(id)
        .await
        .try_read_owned()
        .map_err(|_| AppError::validation("JDBC connection busy"))?;
    Ok((admission, session))
}

pub(super) async fn check_manual_session(
    state: &AppState,
    id: i64,
    driver: &Arc<dyn DatabaseDriver>,
) -> Result<(), AppError> {
    if state
        .manual_sessions
        .lock()
        .await
        .get(&id)
        .is_some_and(|original| !original.ptr_eq(&Arc::downgrade(driver)))
    {
        return Err(AppError::validation("Manual JDBC session lost. Check transaction status and reconnect in the SQL editor before executing SQL."));
    }
    Ok(())
}

#[tauri::command]
pub async fn jdbc_session(
    state: State<'_, AppState>,
    id: i64,
    action: SessionAction,
) -> Result<Option<SessionInfo>, AppError> {
    session(&state, id, action).await
}

async fn session(
    state: &AppState,
    id: i64,
    action: SessionAction,
) -> Result<Option<SessionInfo>, AppError> {
    if matches!(action, SessionAction::Connect) {
        let form = state
            .local_db
            .lock()
            .await
            .clone()
            .ok_or_else(|| AppError::internal("Local DB not initialized"))?;
        if form.get_connection_by_id(id).await?.db_type != "jdbc" {
            return Err(AppError::validation("Expected a JDBC connection"));
        }
        // Only explicit reconnect may acknowledge a missing manual session.
        {
            let _guard = state.session_gate(id).await.write_owned().await;
            let key = id.to_string();
            if let Some(current) = state.pool_manager.peek_connection(&key).await {
                let info = current.jdbc_session(SessionAction::Status).await?;
                if info.lost {
                    state.pool_manager.remove_if_current(&key, &current).await;
                } else if !info.auto_commit || info.busy {
                    return Ok(Some(info));
                }
            }
            state.manual_sessions.lock().await.remove(&id);
        }
        let driver = Box::pin(super::ensure_connection_with_db_from_app_state(
            state, id, None,
        ))
        .await?;
        return driver.jdbc_session(SessionAction::Status).await.map(Some);
    }
    let status = matches!(action, SessionAction::Status);
    let _guard = if status {
        None
    } else {
        Some(
            state
                .session_gate(id)
                .await
                .try_write_owned()
                .map_err(|_| AppError::validation("JDBC connection busy"))?,
        )
    };
    // Observing or finalizing a transaction must never open a new session.
    let Some(driver) = state.pool_manager.peek_connection(&id.to_string()).await else {
        if matches!(action, SessionAction::Status) {
            return Ok(None);
        }
        return Err(AppError::validation("JDBC session disconnected"));
    };
    if let Err(err) = check_manual_session(state, id, &driver).await {
        if status {
            let mut info = driver.jdbc_session(SessionAction::Status).await?;
            info.lost = true;
            return Ok(Some(info));
        }
        return Err(err);
    }
    let _dispatch;
    let persistence = if matches!(action, SessionAction::Timeout { .. }) {
        _dispatch = state
            .dispatch_gate(id)
            .await
            .try_write_owned()
            .map_err(|_| AppError::validation("JDBC connection busy"))?;
        let db = state
            .local_db
            .lock()
            .await
            .clone()
            .ok_or_else(|| AppError::internal("Local DB not initialized"))?;
        Some((
            db,
            driver
                .jdbc_session(SessionAction::Status)
                .await?
                .timeout_seconds,
        ))
    } else {
        None
    };
    let info = driver.jdbc_session(action).await?;
    if let Some((db, previous)) = persistence {
        if let Err(error) = db.save_jdbc_timeout(id, info.timeout_seconds).await {
            driver
                .jdbc_session(SessionAction::Timeout {
                    revision: info.revision,
                    seconds: previous,
                })
                .await?;
            return Err(error);
        }
    }
    if !status {
        let mut pinned = state.manual_sessions.lock().await;
        if info.auto_commit {
            pinned.remove(&id);
        } else {
            pinned.insert(id, Arc::downgrade(&driver));
        }
    }
    Ok(Some(info))
}

#[tauri::command]
pub async fn jdbc_disconnect(state: State<'_, AppState>, id: i64) -> Result<(), AppError> {
    disconnect(&state, id).await
}

pub(crate) async fn ensure_clean(state: &AppState, id: i64) -> Result<(), AppError> {
    if state
        .pool_manager
        .peek_connection(&id.to_string())
        .await
        .is_some_and(|driver| driver.pending_jdbc().is_some())
    {
        return Err(AppError::validation(
            "Uncommitted JDBC changes. Commit or roll back before disconnecting.",
        ));
    }
    Ok(())
}

async fn disconnect(state: &AppState, id: i64) -> Result<(), AppError> {
    let _exclusive = state.session_gate(id).await.write_owned().await;
    ensure_clean(state, id).await?;
    let key = id.to_string();
    if let Some(driver) = state.pool_manager.get_connection(&key).await {
        let db = state
            .local_db
            .lock()
            .await
            .clone()
            .ok_or_else(|| AppError::internal("Local DB not initialized"))?;
        if db.get_connection_by_id(id).await?.db_type != "jdbc" {
            return Err(AppError::validation("Expected a JDBC connection"));
        }
        state.pool_manager.remove_if_current(&key, &driver).await;
    }
    state.manual_sessions.lock().await.remove(&id);
    Ok(())
}

#[tauri::command]
pub async fn jdbc_apply_edits(
    state: State<'_, AppState>,
    id: i64,
    schema: String,
    table: String,
    edits: Vec<dbpaw_core::db::drivers::jdbc::TableEdit>,
) -> Result<(), AppError> {
    apply_edits(&state, id, &schema, &table, &edits).await
}

async fn apply_edits(
    state: &AppState,
    id: i64,
    schema: &str,
    table: &str,
    edits: &[dbpaw_core::db::drivers::jdbc::TableEdit],
) -> Result<(), AppError> {
    // A queued save must never switch between the manual and isolated writers.
    let _admission = crate::jdbc_exit::admit(state)?;
    let _checkout = state
        .session_gate(id)
        .await
        .try_read_owned()
        .map_err(|_| AppError::validation("JDBC connection busy"))?;
    // Never reconnect or replay a write against another session.
    let driver = state
        .pool_manager
        .get_connection(&id.to_string())
        .await
        .ok_or_else(|| AppError::validation("Reconnect and refresh the table before editing"))?;
    check_manual_session(state, id, &driver).await?;
    driver.apply_table_edits(schema, table, edits).await
}

#[tauri::command]
pub async fn jdbc_inventory(coordinate: Option<String>) -> Result<manager::Inventory, AppError> {
    manager::inventory(coordinate.as_deref()).await
}

async fn references(state: &AppState, id: &str) -> Result<Vec<i64>, AppError> {
    let db = state
        .local_db
        .lock()
        .await
        .clone()
        .ok_or_else(|| AppError::internal("Local DB not initialized"))?;
    Ok(db
        .list_connections()
        .await?
        .into_iter()
        .filter(|c| c.db_type == "jdbc" && c.host.eq_ignore_ascii_case(id))
        .map(|c| c.id)
        .collect())
}

#[tauri::command]
pub async fn jdbc_save_profile(
    state: State<'_, AppState>,
    id: String,
    profile: Profile,
    replace: bool,
) -> Result<(), AppError> {
    save_profile(&state, &id, profile, replace).await
}

async fn save_profile(
    state: &AppState,
    id: &str,
    profile: Profile,
    replace: bool,
) -> Result<(), AppError> {
    let mut connections = references(state, id).await?;
    connections.sort_unstable();
    let mut guards = Vec::new();
    for key in &connections {
        guards.push(state.session_gate(*key).await.write_owned().await);
        ensure_clean(state, *key).await?;
    }
    manager::save(id, profile, replace)?;
    for key in connections {
        state.pool_manager.remove_by_prefix(&key.to_string()).await;
    }
    Ok(())
}

#[tauri::command]
pub async fn jdbc_remove_profile(state: State<'_, AppState>, id: String) -> Result<(), AppError> {
    remove_profile(&state, &id).await
}

async fn remove_profile(state: &AppState, id: &str) -> Result<(), AppError> {
    if !references(state, id).await?.is_empty() {
        return Err(AppError::validation(
            "This JDBC profile is still used by saved connections",
        ));
    }
    manager::remove(id)
}

fn reporter(channel: Channel<manager::Progress>) -> impl Fn(manager::Progress) {
    move |progress| {
        // Closing a dialog must not turn a verified installation into an error.
        let _ = channel.send(progress);
    }
}

#[tauri::command]
pub fn jdbc_set_mirror(url: String) -> Result<(), AppError> {
    manager::set_mirror(&url)
}

#[tauri::command]
pub async fn jdbc_uninstall(coordinate: String, mirror: String) -> Result<(), AppError> {
    tauri::async_runtime::spawn_blocking(move || manager::uninstall(&coordinate, &mirror))
        .await
        .map_err(|e| AppError::internal(e.to_string()))?
}

#[tauri::command]
pub async fn jdbc_download(
    coordinate: String,
    progress: Channel<manager::Progress>,
) -> Result<String, AppError> {
    manager::download(&coordinate, reporter(progress)).await
}

#[tauri::command]
pub async fn jdbc_install_runtime(progress: Channel<manager::Progress>) -> Result<(), AppError> {
    manager::install(reporter(progress)).await
}

#[cfg(all(test, unix))]
mod tests;
