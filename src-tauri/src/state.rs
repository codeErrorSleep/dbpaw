use crate::datasources::redis::RedisConnectionCache;
use crate::db::local::LocalDb;
use crate::db::pool_manager::{PoolConfig, PoolManager};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{Mutex, RwLock};

pub struct AppState {
    pub(crate) jdbc_exit_prompt: std::sync::atomic::AtomicBool,
    pub local_db: Mutex<Option<Arc<LocalDb>>>,
    pub pool_manager: Arc<PoolManager>,
    /// Manual sessions cannot fall back to auto-commit on a replacement driver.
    pub(crate) manual_sessions:
        Mutex<HashMap<i64, std::sync::Weak<dyn crate::db::drivers::DatabaseDriver>>>,
    session_gates: Mutex<HashMap<i64, Arc<RwLock<()>>>>,
    pub redis_cache: Mutex<RedisConnectionCache>,
    pub mcp_process: Mutex<Option<tokio::process::Child>>,
    pub log_reload_handle: Mutex<Option<crate::log::LogReloadHandle>>,
    /// Must be kept alive for the lifetime of the app. Dropping stops the file writer.
    pub _log_guard: Mutex<Option<tracing_appender::non_blocking::WorkerGuard>>,
}

impl AppState {
    /// Coordinate session establishment and explicit disconnect per saved ID.
    /// Never hold a gate during SQL execution or cancellation.
    pub(crate) async fn session_gate(&self, id: i64) -> Arc<RwLock<()>> {
        self.session_gates
            .lock()
            .await
            .entry(id)
            .or_default()
            .clone()
    }

    pub fn new() -> Self {
        Self {
            jdbc_exit_prompt: Default::default(),
            local_db: Mutex::new(None),
            manual_sessions: Mutex::new(HashMap::new()),
            session_gates: Mutex::new(HashMap::new()),
            pool_manager: Arc::new(PoolManager::new(PoolConfig::default())),
            redis_cache: Mutex::new(RedisConnectionCache::new()),
            mcp_process: Mutex::new(None),
            log_reload_handle: Mutex::new(None),
            _log_guard: Mutex::new(None),
        }
    }
}
