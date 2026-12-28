use super::{DriverResult, JdbcDriver, Problem};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use tokio::time::{timeout, Duration, Instant};

/// JDBC state belongs to a single agent. Never store a second copy of credentials
/// here: the command layer opens a replacement from the saved connection.
pub(super) struct Health {
    started: Instant,
    last_reply: AtomicU64,
    used_sql: AtomicBool,
}

impl Default for Health {
    fn default() -> Self {
        Self {
            started: Instant::now(),
            last_reply: AtomicU64::new(0),
            used_sql: AtomicBool::new(false),
        }
    }
}

impl Health {
    pub fn touch(&self) {
        self.last_reply
            .store(self.started.elapsed().as_secs(), Ordering::Relaxed);
    }

    pub fn note_sql(&self) {
        self.used_sql.store(true, Ordering::Relaxed);
    }

    pub fn needs_loss_notice(&self) -> bool {
        self.used_sql.load(Ordering::Relaxed)
    }

    pub fn on_loss(&self) -> DriverResult<bool> {
        // getAutoCommit() cannot rule out a SQL BEGIN or session-local state.
        if self.needs_loss_notice() {
            Err(Problem::Lost.error(""))
        } else {
            Ok(false)
        }
    }

    pub async fn probe(&self, driver: &JdbcDriver, background: bool) -> bool {
        // Never queue a background check behind a running statement or block cancellation.
        let Ok(mut slot) = driver.child.try_lock() else {
            return true;
        };
        let Some(mut child) = slot.take() else {
            return false;
        };
        let idle = self
            .started
            .elapsed()
            .as_secs()
            .saturating_sub(self.last_reply.load(Ordering::Relaxed));
        let alive = if !matches!(child.try_wait(), Ok(None)) {
            false
        } else if !background && idle < 30 {
            true
        } else {
            // A partial frame must never be read as a later SQL response.
            matches!(
                timeout(
                    Duration::from_secs(8),
                    JdbcDriver::exchange(&mut child, &["ping"], None)
                )
                .await,
                Ok(Ok(serde_json::Value::Bool(true)))
            )
        };
        if alive {
            if background || idle >= 30 {
                self.touch();
            }
            *slot = Some(child);
        } else {
            drop(child);
            driver.tunnel.lock().await.take();
        }
        alive
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{db::drivers::DatabaseDriver, models::ConnectionForm};

    #[tokio::test]
    #[ignore = "Requires Java 17+ and H2_JAR"]
    async fn jdbc_h2_health_skips_busy_and_detects_dead_agent() {
        let dir = tempfile::tempdir().unwrap();
        let jar = std::fs::canonicalize(std::env::var("H2_JAR").unwrap()).unwrap();
        let profile =
            serde_json::json!({"url":"jdbc:h2:mem:health","class":"org.h2.Driver","jars":[jar]});
        std::fs::write(dir.path().join("health.json"), profile.to_string()).unwrap();
        let form = ConnectionForm {
            driver: "jdbc".into(),
            host: Some("health".into()),
            ..Default::default()
        };
        let db = JdbcDriver::open(&form, dir.path()).await.unwrap();
        assert!(db.keep_session_when_idle());
        let mut busy = db.child.lock().await;
        timeout(Duration::from_secs(1), db.keep_alive())
            .await
            .unwrap()
            .unwrap();
        busy.as_mut().unwrap().kill().await.unwrap();
        drop(busy);
        assert!(db.keep_alive().await.is_err());
        assert!(!db.prepare_session().await.unwrap());
    }
}
