use crate::{error::AppError, state::AppState};
use dbpaw_core::db::drivers::jdbc::{manager, Profile};
use tauri::State;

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
    let connections = references(&state, &id).await?;
    manager::save(&id, profile, replace)?;
    for key in connections {
        state.pool_manager.remove_by_prefix(&key.to_string()).await;
    }
    Ok(())
}

#[tauri::command]
pub async fn jdbc_remove_profile(state: State<'_, AppState>, id: String) -> Result<(), AppError> {
    if !references(&state, &id).await?.is_empty() {
        return Err(AppError::validation(
            "This JDBC profile is still used by saved connections",
        ));
    }
    manager::remove(&id)
}

#[tauri::command]
pub async fn jdbc_download(coordinate: String) -> Result<String, AppError> {
    manager::download(&coordinate).await
}

#[tauri::command]
pub async fn jdbc_install_runtime() -> Result<(), AppError> {
    manager::install().await
}
