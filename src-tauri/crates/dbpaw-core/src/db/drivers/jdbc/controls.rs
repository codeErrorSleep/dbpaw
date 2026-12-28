use super::{AppError, DriverResult, JdbcDriver};
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SessionAction {
    Status,
    Connect,
    Manual { revision: String },
    Commit { revision: String },
    Rollback { revision: String },
    Auto { revision: String },
    Timeout { revision: String, seconds: u16 },
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfo {
    pub revision: String,
    pub auto_commit: bool,
    pub timeout_seconds: u16,
    pub pending: bool,
    pub busy: bool,
    pub lost: bool,
}

pub(super) struct Controls(Mutex<SessionInfo>);

impl Default for Controls {
    fn default() -> Self {
        Self(Mutex::new(SessionInfo {
            revision: Uuid::new_v4().to_string(),
            auto_commit: true,
            timeout_seconds: 0,
            pending: false,
            busy: false,
            lost: false,
        }))
    }
}

impl Controls {
    // The child lock orders validation, revision changes and agent I/O. The
    // short snapshot lock lets a status read return while SQL is in flight.
    pub fn validate(&self, action: &str, revision: &str) -> DriverResult<()> {
        let state = self.0.lock().unwrap();
        if state.revision != revision {
            return Err(AppError::validation(
                "JDBC session changed. Review the latest state and retry.",
            ));
        }
        if action != "timeout" && (action == "manual") != state.auto_commit {
            return Err(AppError::validation("Invalid JDBC transaction mode"));
        }
        Ok(())
    }
    pub fn set_mode(&self, auto: bool) {
        let mut state = self.0.lock().unwrap();
        if auto {
            state.pending = false;
        } else if state.auto_commit {
            state.pending = true;
        }
        state.auto_commit = auto;
    }
    pub fn begin_work(&self, fields: &[&str]) {
        let mut state = self.0.lock().unwrap();
        state.revision = Uuid::new_v4().to_string();
        if !state.auto_commit
            && (fields[0] == "edits"
                || crate::sql::risk::analyze_sql_risk(fields[1]).requires_confirmation)
        {
            state.pending = true;
        }
    }
    pub fn advance(&self) {
        self.0.lock().unwrap().revision = Uuid::new_v4().to_string();
    }
    pub fn update(&self, auto: bool, fields: &[&str]) {
        let mut state = self.0.lock().unwrap();
        state.auto_commit = auto;
        if matches!(fields[1], "commit" | "rollback" | "auto") {
            state.pending = false;
        }
        if fields[1] == "timeout" {
            state.timeout_seconds = fields[2].parse().expect("validated seconds");
        }
    }
}

impl JdbcDriver {
    pub(super) async fn manage_session(&self, action: SessionAction) -> DriverResult<SessionInfo> {
        use SessionAction::*;
        let (name, revision, seconds) = match action {
            Status | Connect => return Ok(self.snapshot()),
            Manual { revision } => ("manual", revision, 0),
            Auto { revision } => ("auto", revision, 0),
            Rollback { revision } => ("rollback", revision, 0),
            Commit { revision } => ("commit", revision, 0),
            Timeout { revision, seconds } => {
                if seconds > 110 {
                    return Err(AppError::validation(
                        "JDBC query timeout must be 0–110 seconds",
                    ));
                }
                ("timeout", revision, seconds)
            }
        };
        self.call::<bool>(&["control", name, &seconds.to_string(), &revision])
            .await?;
        Ok(self.snapshot())
    }

    pub(super) fn snapshot(&self) -> SessionInfo {
        let mut slot = self.child.try_lock();
        let mut state = self.controls.0.lock().unwrap().clone();
        match &mut slot {
            Ok(child) => {
                state.lost = !matches!(child.as_mut().map(|c| c.try_wait()), Some(Ok(None)))
            }
            Err(_) => state.busy = true,
        }
        state
    }
}

#[cfg(test)]
pub(super) async fn check_transactions(db: &JdbcDriver) {
    use super::DatabaseDriver;
    use SessionAction::*;
    let control = |a| db.jdbc_session(a);
    let sql = |text: &str| db.execute_query(text.to_owned());
    sql("CREATE TABLE tx_probe (id INT PRIMARY KEY)")
        .await
        .unwrap();
    let initial = control(Status).await.unwrap();
    assert!(initial.auto_commit);
    assert!(control(Commit {
        revision: initial.revision.clone()
    })
    .await
    .is_err());
    let manual = control(Manual {
        revision: initial.revision,
    })
    .await
    .unwrap();
    assert!(!manual.auto_commit);
    sql("INSERT INTO tx_probe VALUES (1)").await.unwrap();
    assert!(control(Commit {
        revision: manual.revision
    })
    .await
    .is_err());
    let revision = control(Status).await.unwrap().revision;
    assert!(!control(Rollback { revision }).await.unwrap().auto_commit);
    assert!(sql("SELECT id FROM tx_probe")
        .await
        .unwrap()
        .data
        .is_empty());
    sql("INSERT INTO tx_probe VALUES (2)").await.unwrap();
    let revision = control(Status).await.unwrap().revision;
    assert!(!control(Commit { revision }).await.unwrap().auto_commit);
    sql("INSERT INTO tx_probe VALUES (3)").await.unwrap();
    let revision = control(Status).await.unwrap().revision;
    assert!(control(Auto { revision }).await.unwrap().auto_commit);
    assert_eq!(sql("SELECT id FROM tx_probe").await.unwrap().data.len(), 1);
    assert_eq!(
        sql("SELECT id FROM tx_probe WHERE id=2")
            .await
            .unwrap()
            .data
            .len(),
        1
    );
    let revision = control(Status).await.unwrap().revision;
    assert!(control(Timeout {
        revision: revision.clone(),
        seconds: 111
    })
    .await
    .is_err());
    assert_eq!(
        control(Timeout {
            revision,
            seconds: 5
        })
        .await
        .unwrap()
        .timeout_seconds,
        5
    );
    assert!(sql("SELECT id FROM tx_probe").await.is_ok());
    let revision = control(Status).await.unwrap().revision;
    control(Timeout {
        revision,
        seconds: 0,
    })
    .await
    .unwrap();
    sql("DROP TABLE tx_probe").await.unwrap();
}
