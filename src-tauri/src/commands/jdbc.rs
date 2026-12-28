use crate::{error::AppError, state::AppState};
use dbpaw_core::db::drivers::jdbc::{manager, Profile};
use tauri::{ipc::Channel, State};

#[tauri::command]
pub async fn jdbc_disconnect(state: State<'_, AppState>, id: i64) -> Result<(), AppError> {
    disconnect(&state, id).await
}

async fn disconnect(state: &AppState, id: i64) -> Result<(), AppError> {
    let _exclusive = state.session_gate(id).await.write_owned().await;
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
    // Never reconnect or replay a write against another session.
    let driver = state
        .pool_manager
        .get_connection(&id.to_string())
        .await
        .ok_or_else(|| AppError::validation("Reconnect and refresh the table before editing"))?;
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
    let connections = references(state, id).await?;
    manager::save(id, profile, replace)?;
    for key in connections {
        let _exclusive = state.session_gate(key).await.write_owned().await;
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
