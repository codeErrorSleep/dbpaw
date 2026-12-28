use crate::error::AppError;
use crate::state::AppState;
use std::collections::HashMap;
use std::sync::OnceLock;
use tokio::sync::Mutex;

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Preparing,
    Dispatched,
    Cancelled,
}

type RunningQueryRegistry = HashMap<i64, HashMap<String, Phase>>;

fn running_queries() -> &'static Mutex<RunningQueryRegistry> {
    static RUNNING_QUERIES: OnceLock<Mutex<RunningQueryRegistry>> = OnceLock::new();
    RUNNING_QUERIES.get_or_init(|| Mutex::new(HashMap::new()))
}

pub(super) fn make_query_id(connection_id: i64, provided: Option<String>) -> String {
    if let Some(id) = provided {
        let trimmed = id.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    format!("q-{}-{}", connection_id, uuid::Uuid::new_v4())
}

pub(super) async fn resolve_driver(state: &AppState, id: i64) -> Option<String> {
    let db = {
        let lock = state.local_db.lock().await;
        lock.clone()
    }?;
    db.get_connection_form_by_id(id)
        .await
        .ok()
        .map(|f| f.driver)
}

pub(super) fn supports_query_cancellation(driver: &str) -> bool {
    let d = driver.to_ascii_lowercase();
    matches!(d.as_str(), "clickhouse" | "jdbc") || crate::db::drivers::is_mysql_family_driver(&d)
}

pub(super) async fn execute_cancel_query(
    state: &AppState,
    connection_id: i64,
    query_id: &str,
    form: &crate::models::ConnectionForm,
) -> Result<bool, AppError> {
    if form.driver == "jdbc" {
        // A check or reconnect can still be preparing the session. Acknowledge
        // cancellation only when dispatch is prevented or the driver confirms.
        {
            let mut registry = running_queries().lock().await;
            let Some(phase) = registry
                .get_mut(&connection_id)
                .and_then(|ids| ids.get_mut(query_id))
            else {
                return Ok(false);
            };
            match phase {
                Phase::Preparing => {
                    *phase = Phase::Cancelled;
                    return Ok(true);
                }
                Phase::Cancelled => return Ok(false),
                Phase::Dispatched => {}
            }
        }
        let Some(driver) = state
            .pool_manager
            .get_connection(&connection_id.to_string())
            .await
        else {
            return Ok(false);
        };
        return driver.cancel_query(query_id).await;
    }
    if form.driver.eq_ignore_ascii_case("clickhouse") {
        let driver = crate::db::drivers::clickhouse::ClickHouseDriver::connect(form).await?;
        driver.kill_query(query_id).await?;
        unregister_running_query(connection_id, query_id).await;
        Ok(true)
    } else if crate::db::drivers::is_mysql_family_driver(&form.driver) {
        let Some(thread_id) =
            crate::db::drivers::mysql::MysqlDriver::lookup_query_thread(query_id).await
        else {
            return Ok(false);
        };
        let driver = crate::db::drivers::mysql::MysqlDriver::connect(form).await?;
        driver.kill_query(thread_id).await?;
        crate::db::drivers::mysql::MysqlDriver::unregister_query_thread(query_id).await;
        unregister_running_query(connection_id, query_id).await;
        Ok(true)
    } else {
        Ok(false)
    }
}

pub(super) async fn register_running_query(connection_id: i64, query_id: &str) -> bool {
    let mut guard = running_queries().lock().await;
    let ids = guard.entry(connection_id).or_default();
    if ids.contains_key(query_id) {
        return false;
    }
    ids.insert(query_id.to_string(), Phase::Preparing);
    true
}

pub(super) async fn begin_dispatch(connection_id: i64, query_id: &str) -> Result<(), AppError> {
    let mut guard = running_queries().lock().await;
    if let Some(phase) = guard
        .get_mut(&connection_id)
        .and_then(|ids| ids.get_mut(query_id))
    {
        if *phase != Phase::Cancelled {
            *phase = Phase::Dispatched;
            return Ok(());
        }
    }
    Err(AppError::Query {
        code: crate::error::codes::QUERY_CANCELLED,
        message: "Query cancelled before dispatch".into(),
        source: None,
    })
}

pub(super) async fn unregister_running_query(connection_id: i64, query_id: &str) {
    let mut guard = running_queries().lock().await;
    if let Some(ids) = guard.get_mut(&connection_id) {
        ids.remove(query_id);
        if ids.is_empty() {
            guard.remove(&connection_id);
        }
    }
}

pub(super) async fn is_running_query(connection_id: i64, query_id: &str) -> bool {
    let guard = running_queries().lock().await;
    guard
        .get(&connection_id)
        .map(|ids| ids.contains_key(query_id))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn jdbc_cancel_during_reconnect_blocks_dispatch() {
        let id = -124;
        let state = AppState::new();
        let form = crate::models::ConnectionForm {
            driver: "jdbc".into(),
            ..Default::default()
        };
        assert!(register_running_query(id, "pending").await);
        assert!(execute_cancel_query(&state, id, "pending", &form)
            .await
            .unwrap());
        assert_eq!(
            begin_dispatch(id, "pending").await.unwrap_err().code(),
            crate::error::codes::QUERY_CANCELLED
        );
        unregister_running_query(id, "pending").await;
    }
}
