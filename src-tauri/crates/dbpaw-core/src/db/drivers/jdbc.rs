mod cache;
mod cancellation;
mod ddl;
mod diagnostics;
mod dialect;
use diagnostics::Problem;
#[cfg(test)]
mod docker_tests;
mod downloads;
mod edits;
pub use edits::TableEdit;
mod controls;
pub mod manager;
#[cfg(test)]
mod preset_tests;
mod properties;
mod repository;
mod session;
pub use controls::{SessionAction, SessionInfo};
mod transport;
mod tunnel;
mod uninstall;

use super::{conn_failed_error, DatabaseDriver, DriverCapabilities, DriverResult};
use crate::{error::AppError, models::*};
use async_trait::async_trait;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{de::DeserializeOwned, Deserialize};
use serde_json::Value;
use std::{path::Path, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::{Child, ChildStdin, ChildStdout, Command},
    sync::Mutex,
    time::timeout,
};

#[derive(Deserialize, serde::Serialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    class: String,
    url: String,
    jars: Vec<String>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    properties: std::collections::BTreeMap<String, String>,
}

pub struct JdbcDriver {
    dialect: crate::sql::dialect::SqlDialect,
    child: Mutex<Option<Child>>,
    closing: tokio::sync::watch::Sender<bool>,
    session: session::Health,
    controls: controls::Controls,
    queries: cancellation::Queries,
    tunnel: Mutex<Option<crate::network::NetworkTunnel>>,
}

pub(crate) fn profile_id(form: &ConnectionForm) -> DriverResult<&str> {
    if form.ssl == Some(true) {
        return Err(AppError::unsupported(
            "Configure TLS in the local JDBC profile.",
        ));
    }
    let id = form.host.as_deref().unwrap_or_default();
    manager::validate_id(id)?;
    Ok(id)
}

impl JdbcDriver {
    pub async fn connect(form: &ConnectionForm) -> DriverResult<Self> {
        Self::open(form, &manager::root()?).await
    }

    async fn open(form: &ConnectionForm, root: &Path) -> DriverResult<Self> {
        let id = profile_id(form)?;
        let file = root.join(format!("{id}.json"));
        let bytes = std::fs::read(&file).map_err(|_| Problem::Profile.error(""))?;
        let mut profile: Profile =
            serde_json::from_slice(&bytes).map_err(|_| Problem::Profile.error(""))?;
        if !profile.url.starts_with("jdbc:") || profile.class.is_empty() || profile.jars.is_empty()
        {
            return Err(Problem::Profile.error(""));
        }
        properties::validate(&profile.properties)?;
        let jars = manager::jar_paths(root, &profile)?;
        let tunnel = tunnel::forward(form, &mut profile).await?;
        let temp = tempfile::tempdir().map_err(|e| AppError::internal(e.to_string()))?;
        std::fs::write(
            temp.path().join("DbPawJdbc.class"),
            include_bytes!(concat!(env!("OUT_DIR"), "/DbPawJdbc.class")),
        )
        .map_err(|e| AppError::internal(e.to_string()))?;
        let cp = std::env::join_paths(std::iter::once(temp.path().to_owned()).chain(jars))
            .map_err(|_| AppError::validation("Invalid JDBC classpath"))?;
        let java = manager::java_path(root);
        let child = Command::new(&java)
            .arg("-Xmx256m")
            .arg("--class-path")
            .arg(cp)
            .arg("DbPawJdbc")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|_| Problem::Java.error(""))?;
        let driver = Self {
            dialect: profile.sql_dialect(),
            child: Mutex::new(Some(child)),
            closing: tokio::sync::watch::channel(false).0,
            session: session::Health::default(),
            controls: Default::default(),
            queries: Default::default(),
            tunnel: Mutex::new(tunnel),
        };
        let mut config = vec![
            profile.class.as_str(),
            profile.url.as_str(),
            form.username.as_deref().unwrap_or(""),
            form.password.as_deref().unwrap_or(""),
        ];
        for (key, value) in &profile.properties {
            config.extend([key.as_str(), value.as_str()]);
        }
        let ready = timeout(Duration::from_secs(30), driver.call::<bool>(&config))
            .await
            .map_err(|_| Problem::Timeout.error(""))?;
        let ready = match ready {
            Ok(ready) => ready,
            Err(e) if e.code() == crate::error::codes::CONN_FAILED => {
                // An old Java or the macOS Java stub may start but exit before the first frame.
                return Err(if manager::version(&java).await.is_none() {
                    Problem::Java.error("")
                } else {
                    Problem::Unknown.error("Agent exited before initialization")
                });
            }
            Err(e) => return Err(e),
        };
        if !ready {
            return Err(conn_failed_error(&"JDBC initialization failed"));
        }
        driver.call::<bool>(&["control", "mode", "0", ""]).await?;
        Ok(driver)
    }

    async fn send(input: &mut ChildStdin, fields: &[&str]) -> std::io::Result<()> {
        let mut line = fields
            .iter()
            .map(|v| STANDARD.encode(v))
            .collect::<Vec<_>>()
            .join("\t");
        line.push('\n');
        input.write_all(line.as_bytes()).await
    }

    async fn receive(out: &mut ChildStdout) -> std::io::Result<Value> {
        let size = out.read_u32().await?;
        if size > 64 * 1024 * 1024 {
            return Err(std::io::Error::other("JDBC response too large"));
        }
        let mut bytes = vec![0; size as usize];
        out.read_exact(&mut bytes).await?;
        Ok(serde_json::from_slice(&bytes)?)
    }

    async fn call<T: DeserializeOwned>(&self, fields: &[&str]) -> DriverResult<T> {
        self.call_inner(fields, None).await
    }

    async fn exchange(
        child: &mut Child,
        fields: &[&str],
        request: Option<cancellation::Request>,
    ) -> std::io::Result<Value> {
        let input = child.stdin.as_mut().unwrap();
        Self::send(input, fields).await?;
        let reply = Self::receive(child.stdout.as_mut().unwrap());
        let Some(request) = request else {
            return reply.await;
        };
        // Never restart a partial frame read. The agent emits one response per
        // operation; the control message does not produce its own frame.
        tokio::pin!(reply);
        tokio::select! {
            biased;
            value = &mut reply => value,
            ack = request => {
                if let Ok(ack) = ack {
                    Self::send(input, &["cancel", fields[2]]).await?;
                    let value = reply.await?;
                    let _ = ack.send(value["cancelled"] == true);
                    Ok(value)
                } else {
                    reply.await
                }
            }
        }
    }

    async fn call_inner<T: DeserializeOwned>(
        &self,
        fields: &[&str],
        mut request: Option<cancellation::Request>,
    ) -> DriverResult<T> {
        // Take ownership during I/O. Dropping a cancelled future also drops the
        // child, so its pending response cannot be read by the next request.
        let control = fields.first() == Some(&"control");
        let mut slot = if control {
            self.child
                .try_lock()
                .map_err(|_| AppError::validation("JDBC session busy"))?
        } else if let Some(rx) = request.as_mut() {
            tokio::select! {
                biased;
                ack = rx => {
                    if let Ok(ack) = ack { let _ = ack.send(true); }
                    return Err(cancellation::cancelled());
                }
                guard = self.child.lock() => guard,
            }
        } else {
            self.child.lock().await
        };
        if control && fields[1] != "mode" {
            self.controls.validate(fields[1], fields[3])?;
        }
        let mut child = slot
            .take()
            .ok_or_else(|| conn_failed_error(&"JDBC session ended"))?;
        if matches!(fields.first(), Some(&"query" | &"edits")) {
            self.session.note_sql();
            self.controls.begin_work(fields);
        } else if control && fields[1] != "mode" {
            self.controls.advance();
            if fields[1] == "manual" {
                self.session.note_sql();
            }
        }
        // A disconnected agent cannot be reused. Dropping the owned child
        // interrupts I/O even when the pool no longer exposes query cancellation.
        let mut closing = self.closing.subscribe();
        let value = tokio::select! {
            biased;
            _ = closing.wait_for(|closed| *closed) => {
                return Err(conn_failed_error(&"JDBC disconnected. Execution status unknown."));
            }
            result = timeout(Duration::from_secs(120), Self::exchange(&mut child, fields, request)) => result,
        }
        .map_err(|_| conn_failed_error(&"JDBC timed out. Execution status unknown."))?
        .map_err(|_| {
            conn_failed_error(&"JDBC agent communication failed. Execution status unknown.")
        })?;
        if let Some(reason) = value.get("openingFailure") {
            let problem: Problem =
                serde_json::from_value(reason.clone()).unwrap_or(Problem::Unknown);
            return Err(problem.error(value["detail"].as_str().unwrap_or_default()));
        }
        if let Some(message) = value.get("connectionFailure").and_then(Value::as_str) {
            return Err(conn_failed_error(&format!("JDBC: {message}")));
        }
        if control {
            if let Some(auto) = value.as_bool() {
                self.controls.update(auto, fields);
                if !auto {
                    self.session.note_sql();
                }
            }
        }
        if let Some(auto) = value["jdbcAutoCommit"].as_bool() {
            self.controls.set_mode(auto);
        }
        self.session.touch();
        *slot = Some(child);
        if value.get("timeout").is_some() {
            return Err(AppError::query_timeout(
                "JDBC statement timed out. Verify transaction status before retrying.",
            ));
        }
        if value["cancelled"] == true {
            return Err(cancellation::cancelled());
        }
        if let Some(message) = value.get("failure").and_then(Value::as_str) {
            return Err(AppError::query_failed(format!("JDBC: {message}")));
        }
        serde_json::from_value(value)
            .map_err(|e| AppError::internal(format!("Invalid JDBC response: {e}")))
    }
}

#[async_trait]
impl DatabaseDriver for JdbcDriver {
    fn sql_dialect(&self) -> crate::sql::dialect::SqlDialect {
        self.dialect
    }

    fn capabilities(&self) -> DriverCapabilities {
        DriverCapabilities::QUERY_WITH_ID
    }
    async fn apply_table_edits(
        &self,
        schema: &str,
        table: &str,
        edits: &[TableEdit],
    ) -> DriverResult<()> {
        let fields = edits::encode(schema, table, edits)?;
        let args: Vec<_> = fields.iter().map(String::as_str).collect();
        self.call::<bool>(&args).await.map(|_| ())
    }
    async fn cancel_query(&self, id: &str) -> DriverResult<bool> {
        Ok(self.queries.cancel(id).await)
    }
    async fn execute_query_with_id(
        &self,
        sql: String,
        id: Option<&str>,
    ) -> DriverResult<QueryResult> {
        let Some(id) = id else {
            return self.execute_query(sql).await;
        };
        let (_guard, rx) = self.queries.register(id)?;
        self.call_inner(&["query", &sql, id], Some(rx)).await
    }
    fn pending_jdbc(&self) -> Option<String> {
        let info = self.snapshot();
        (info.pending && !info.lost).then_some(info.revision)
    }
    async fn jdbc_session(&self, action: SessionAction) -> DriverResult<SessionInfo> {
        self.manage_session(action).await
    }
    fn keep_session_when_idle(&self) -> bool {
        true
    }
    async fn prepare_session(&self) -> DriverResult<bool> {
        if self.session.probe(self, false).await {
            return Ok(true);
        }
        self.session.on_loss()
    }
    async fn keep_alive(&self) -> DriverResult<()> {
        if self.session.probe(self, true).await || self.session.needs_loss_notice() {
            // Keep a stateful session's loss marker until checkout can warn the user.
            return Ok(());
        }
        Err(conn_failed_error(&"JDBC keepalive failed"))
    }
    fn can_replay_after_disconnect(&self) -> bool {
        false
    }
    async fn test_connection(&self) -> DriverResult<()> {
        if self.call::<bool>(&["ping"]).await? {
            Ok(())
        } else {
            Err(conn_failed_error(&"Invalid JDBC session"))
        }
    }
    async fn list_databases(&self) -> DriverResult<Vec<String>> {
        self.call(&["catalog"]).await
    }
    async fn list_schemas(&self) -> DriverResult<Vec<String>> {
        self.call(&["schemas"]).await
    }
    async fn list_tables(&self, schema: Option<String>) -> DriverResult<Vec<TableInfo>> {
        self.call(&["tables", schema.as_deref().unwrap_or("")])
            .await
    }
    async fn get_table_structure(
        &self,
        schema: String,
        table: String,
    ) -> DriverResult<TableStructure> {
        self.call(&["columns", &schema, &table]).await
    }
    async fn get_table_metadata(
        &self,
        schema: String,
        table: String,
    ) -> DriverResult<TableMetadata> {
        self.call(&["metadata", &schema, &table]).await
    }
    async fn get_table_ddl(&self, schema: String, table: String) -> DriverResult<String> {
        let mode = if self.dialect == crate::sql::dialect::SqlDialect::MySql {
            "mysql"
        } else {
            "metadata"
        };
        let definition: ddl::Definition = self.call(&["definition", &schema, &table, mode]).await?;
        definition.render(&schema, &table, self.dialect)
    }
    async fn get_table_data(
        &self,
        schema: String,
        table: String,
        page: i64,
        limit: i64,
        sort_column: Option<String>,
        sort_direction: Option<String>,
        filter: Option<String>,
        order_by: Option<String>,
        include_total: bool,
    ) -> DriverResult<TableDataResponse> {
        if page < 1 || !(1..=10000).contains(&limit) {
            return Err(AppError::validation(
                "Invalid JDBC page or limit (1..10000)",
            ));
        }
        use crate::sql::{
            dialect::{PageWindow, SqlDialect},
            table_query::{filter as parse_filter, ordering, Part},
        };
        let window = PageWindow::new(page, limit)?;
        let conditions = parse_filter(filter.as_deref().unwrap_or(""))?;
        let sorts = ordering(
            order_by.as_deref().unwrap_or(""),
            sort_column.as_deref().unwrap_or(""),
            sort_direction.as_deref().unwrap_or(""),
        )?;
        // The agent appends missing primary keys and falls back to the cursor
        // if the server version or mandatory SQL Server ordering is unavailable.
        let clause = match self.dialect.page_clause(window, true) {
            Ok(sql) => sql,
            Err(AppError::Unsupported { .. }) => String::new(),
            Err(err) => return Err(err),
        };
        let min_version = match self.dialect {
            SqlDialect::SqlServer => 11,
            SqlDialect::Oracle => 12,
            _ => 0,
        };
        let mut fields = vec![
            "page".into(),
            schema,
            table,
            window.offset().to_string(),
            limit.to_string(),
            include_total.to_string(),
            clause,
            min_version.to_string(),
            (self.dialect == SqlDialect::SqlServer).to_string(),
        ];
        for part in conditions {
            let (kind, text) = match part {
                Part::Sql(s) => ("sql", s.to_owned()),
                Part::Column(s) => ("column", s),
                Part::Parameter(s) => ("value", s),
            };
            fields.extend([kind.to_owned(), text]);
        }
        for (name, desc) in sorts {
            fields.extend([if desc { "desc" } else { "asc" }.to_owned(), name]);
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Page {
            data: Vec<Value>,
            total: Option<i64>,
            time_taken_ms: i64,
        }
        let args: Vec<_> = fields.iter().map(String::as_str).collect();
        let result: Page = self.call(&args).await?;
        Ok(TableDataResponse {
            data: result.data,
            total: result.total,
            page,
            limit,
            execution_time_ms: result.time_taken_ms,
        })
    }
    async fn get_table_data_chunk(
        &self,
        schema: String,
        table: String,
        page: i64,
        limit: i64,
        sort_column: Option<String>,
        sort_direction: Option<String>,
        filter: Option<String>,
        order_by: Option<String>,
    ) -> DriverResult<TableDataResponse> {
        self.get_table_data(
            schema,
            table,
            page,
            limit,
            sort_column,
            sort_direction,
            filter,
            order_by,
            false,
        )
        .await
    }
    async fn execute_query(&self, sql: String) -> DriverResult<QueryResult> {
        self.call(&["query", &sql]).await
    }
    async fn get_schema_overview(&self, schema: Option<String>) -> DriverResult<SchemaOverview> {
        let mut tables = Vec::new();
        for t in self.list_tables(schema).await? {
            let columns = self
                .get_table_structure(t.schema.clone(), t.name.clone())
                .await?
                .columns
                .into_iter()
                .map(|c| ColumnSchema {
                    name: c.name,
                    r#type: c.r#type,
                })
                .collect();
            tables.push(TableSchema {
                schema: t.schema,
                name: t.name,
                columns,
            });
        }
        Ok(SchemaOverview { tables })
    }
    async fn close(&self) {
        self.closing.send_replace(true);
        if let Some(mut child) = self.child.lock().await.take() {
            drop(child.stdin.take());
            let _ = timeout(Duration::from_secs(2), child.wait()).await;
        }
        self.tunnel.lock().await.take();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection_input::normalize_connection_form;

    fn form(id: &str) -> ConnectionForm {
        ConnectionForm {
            driver: "jdbc".into(),
            host: Some(id.into()),
            ..Default::default()
        }
    }

    #[test]
    fn profile_is_a_local_id_and_never_bypasses_tunnels() {
        for id in [
            "",
            "../other",
            "/tmp/file",
            "file.json",
            "user:secret@host",
            "a\\b",
        ] {
            assert!(profile_id(&form(id)).is_err());
        }
        let mut saved = form("local_db-1");
        saved.port = Some(0);
        assert_eq!(normalize_connection_form(saved.clone()).unwrap().port, None);
        saved.ssh_enabled = Some(true);
        assert_eq!(profile_id(&saved).unwrap(), "local_db-1");
        saved.ssl = Some(true);
        assert!(profile_id(&saved).is_err());
        assert_eq!(
            crate::sql::query_guard::apply_default_limit("SELECT 1", Some("jdbc")),
            "SELECT 1"
        );
    }

    #[tokio::test]
    #[ignore = "Requires Java 17+ and H2_JAR"]
    async fn jdbc_h2_grid_pages() {
        let dir = tempfile::tempdir().unwrap();
        let jar = std::fs::canonicalize(std::env::var("H2_JAR").unwrap()).unwrap();
        let profile =
            serde_json::json!({"url":"jdbc:h2:mem:grid","class":"org.h2.Driver","jars":[jar]});
        std::fs::write(dir.path().join("grid.json"), profile.to_string()).unwrap();
        let mut db = JdbcDriver::open(&form("grid"), dir.path()).await.unwrap();
        for sql in [
            "SET QUERY_STATISTICS TRUE",
            "CREATE TABLE t(id INT PRIMARY KEY, \"a,b\" INT, txt VARCHAR(80))",
            "INSERT INTO t VALUES (1,2,'O''Reilly'),(2,2,'O''Reilly'),(3,1,NULL),(4,1,'other')",
        ] {
            db.execute_query(sql.into()).await.unwrap();
        }
        let page = db
            .get_table_data(
                "PUBLIC".into(),
                "T".into(),
                2,
                1,
                None,
                None,
                Some("(txt = 'O''Reilly' OR txt IS NULL) AND id > 0".into()),
                Some("\"a,b\" DESC".into()),
                true,
            )
            .await
            .unwrap();
        assert_eq!(page.total, Some(3));
        assert_eq!(page.data[0]["ID"], 2);
        let plans = db
            .execute_query("SELECT SQL_STATEMENT FROM INFORMATION_SCHEMA.QUERY_STATISTICS".into())
            .await
            .unwrap();
        assert!(plans.data.iter().any(|r| r["SQL_STATEMENT"]
            .as_str()
            .is_some_and(|q| q.contains("\"TXT\" = ?")
                && q.ends_with("ORDER BY \"a,b\" DESC, \"ID\" ASC LIMIT 1 OFFSET 1"))));
        let empty = db
            .get_table_data(
                "PUBLIC".into(),
                "T".into(),
                1,
                10,
                None,
                None,
                Some("txt = 'x'' OR 1=1 --'".into()),
                None,
                true,
            )
            .await
            .unwrap();
        assert_eq!(empty.total, Some(0));
        assert!(empty.data.is_empty());
        assert!(db
            .get_table_data_chunk(
                "PUBLIC".into(),
                "T".into(),
                1,
                1,
                None,
                None,
                None,
                Some("missing ASC".into())
            )
            .await
            .is_err());
        db.dialect = crate::sql::dialect::SqlDialect::Generic;
        let fallback = db
            .get_table_data_chunk(
                "PUBLIC".into(),
                "T".into(),
                2,
                1,
                None,
                None,
                Some("id > 1".into()),
                Some("id ASC".into()),
            )
            .await
            .unwrap();
        assert_eq!(fallback.data[0]["ID"], 3);
        assert_eq!(fallback.total, None);
        let beyond = db
            .get_table_data(
                "PUBLIC".into(),
                "T".into(),
                10,
                2,
                None,
                None,
                None,
                None,
                true,
            )
            .await
            .unwrap();
        assert!(beyond.data.is_empty());
        assert_eq!(beyond.total, Some(4));
        db.close().await;
    }

    #[tokio::test]
    #[ignore = "Requires Java 17+ and H2_JAR"]
    async fn jdbc_h2_metadata_ddl() {
        let dir = tempfile::tempdir().unwrap();
        let jar = std::fs::canonicalize(std::env::var("H2_JAR").unwrap()).unwrap();
        let profile =
            serde_json::json!({"url":"jdbc:h2:mem:ddl","class":"org.h2.Driver","jars":[jar]});
        std::fs::write(dir.path().join("ddl.json"), profile.to_string()).unwrap();
        let db = JdbcDriver::open(&form("ddl"), dir.path()).await.unwrap();
        for sql in [
            "CREATE TABLE parent(a INT, b INT, PRIMARY KEY(b,a))",
            "CREATE TABLE c_one(x INT, y INT, price DECIMAL(10,2) DEFAULT 0, CONSTRAINT fk_pair FOREIGN KEY (y,x) REFERENCES parent(b,a) ON DELETE CASCADE ON UPDATE SET NULL)",
            "CREATE UNIQUE INDEX idx_pair ON c_one(price,x)",
            "COMMENT ON COLUMN c_one.price IS 'O''Reilly; 中文'",
            "CREATE TABLE cxone(other INT)",
            "CREATE SCHEMA other",
            "CREATE TABLE other.c_one(other INT PRIMARY KEY)",
            "CREATE VIEW v AS SELECT * FROM c_one",
        ] {
            db.execute_query(sql.into()).await.unwrap();
        }
        let metadata = db
            .get_table_metadata("PUBLIC".into(), "C_ONE".into())
            .await
            .unwrap();
        assert_eq!(metadata.columns.len(), 3);
        assert_eq!(
            metadata.columns[2].comment.as_deref(),
            Some("O'Reilly; 中文")
        );
        assert_eq!(metadata.foreign_keys.len(), 2);
        assert_eq!(
            metadata.foreign_keys[0].on_update.as_deref(),
            Some("SET NULL")
        );
        let ddl = db
            .get_table_ddl("PUBLIC".into(), "C_ONE".into())
            .await
            .unwrap();
        for fragment in [
            r#""PRICE" DECIMAL(10,2) DEFAULT 0"#,
            r#"CONSTRAINT "FK_PAIR" FOREIGN KEY ("Y", "X") REFERENCES "PUBLIC"."PARENT" ("B", "A") ON DELETE CASCADE ON UPDATE SET NULL"#,
            r#"CREATE UNIQUE INDEX "IDX_PAIR" ON "PUBLIC"."C_ONE" ("PRICE", "X")"#,
            r#"COMMENT ON COLUMN "PUBLIC"."C_ONE"."PRICE" IS 'O''Reilly; 中文'"#,
        ] {
            assert!(ddl.contains(fragment), "{ddl}");
        }
        let parent = db
            .get_table_ddl("PUBLIC".into(), "PARENT".into())
            .await
            .unwrap();
        assert!(parent.contains(r#"PRIMARY KEY ("B", "A")"#));
        assert!(!parent.contains("CREATE UNIQUE INDEX"));
        assert!(matches!(
            db.get_table_ddl("PUBLIC".into(), "V".into()).await,
            Err(AppError::Unsupported { .. })
        ));
        assert!(db
            .get_table_ddl("PUBLIC".into(), "MISSING".into())
            .await
            .is_err());
        db.close().await;
    }

    #[tokio::test]
    #[ignore = "Requires Java 17+ and H2_JAR"]
    async fn jdbc_h2_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let jar = std::fs::canonicalize(std::env::var("H2_JAR").unwrap()).unwrap();
        let profile = serde_json::json!({"url":"jdbc:h2:mem:paw","class":"org.h2.Driver","jars":[jar],"properties":{"DEFAULT_NULL_ORDERING":"HIGH"}});
        std::fs::write(dir.path().join("test.json"), profile.to_string()).unwrap();
        let mut config = form("test");
        config.username = Some("sa".into());
        config.password = Some("a\tb\n密".into());
        let db = JdbcDriver::open(&config, dir.path()).await.unwrap();
        super::controls::check_transactions(&db).await;
        assert!(db
            .execute_query("SET AUTOCOMMIT FALSE; CALL 1/0".into())
            .await
            .is_err());
        let state = db.jdbc_session(super::SessionAction::Status).await.unwrap();
        assert!(!state.auto_commit);
        db.jdbc_session(super::SessionAction::Auto {
            revision: state.revision,
        })
        .await
        .unwrap();
        db.test_connection().await.unwrap();
        db.execute_query(
            "CREATE TABLE edit_probe (a BIGINT, b INT, txt VARCHAR(80), PRIMARY KEY(a,b))".into(),
        )
        .await
        .unwrap();
        let apply = |edits| serde_json::from_value::<Vec<TableEdit>>(edits).unwrap();
        let insert = serde_json::json!({"op":"insert","keys":{},"values":{"A":"9007199254740993","B":"2","TXT":"before"}});
        let update = serde_json::json!({"op":"update","keys":{"A":"9007199254740993","B":"2"},"values":{"TXT":"O'Reilly 中文"}});
        db.apply_table_edits("PUBLIC", "EDIT_PROBE", &apply(serde_json::json!([insert])))
            .await
            .unwrap();
        assert!(db
            .apply_table_edits(
                "PUBLIC",
                "EDIT_PROBE",
                &apply(serde_json::json!([update, insert]))
            )
            .await
            .is_err());
        assert_eq!(
            db.execute_query("SELECT txt FROM edit_probe".into())
                .await
                .unwrap()
                .data[0]["TXT"],
            "before"
        );
        db.apply_table_edits("PUBLIC", "EDIT_PROBE", &apply(serde_json::json!([update])))
            .await
            .unwrap();
        assert_eq!(
            db.execute_query("SELECT txt FROM edit_probe".into())
                .await
                .unwrap()
                .data[0]["TXT"],
            "O'Reilly 中文"
        );
        let mut delete =
            serde_json::json!({"op":"delete","keys":{"A":"9007199254740993"},"values":{}});
        assert!(db
            .apply_table_edits("PUBLIC", "EDIT_PROBE", &apply(serde_json::json!([delete])))
            .await
            .is_err());
        delete["keys"]["B"] = serde_json::json!("2");
        db.apply_table_edits("PUBLIC", "EDIT_PROBE", &apply(serde_json::json!([delete])))
            .await
            .unwrap();
        assert!(db
            .execute_query("SELECT * FROM edit_probe".into())
            .await
            .unwrap()
            .data
            .is_empty());
        db.execute_query("DROP TABLE edit_probe".into())
            .await
            .unwrap();
        let ordering = db.execute_query("SELECT SETTING_VALUE FROM INFORMATION_SCHEMA.SETTINGS WHERE SETTING_NAME='DEFAULT_NULL_ORDERING'".into()).await.unwrap();
        assert_eq!(ordering.data[0]["SETTING_VALUE"], "HIGH");
        assert!(!db.can_replay_after_disconnect());
        assert_eq!(db.sql_dialect(), crate::sql::dialect::SqlDialect::H2);
        assert_eq!(db.list_databases().await.unwrap(), ["PAW"]);
        assert!(db
            .list_schemas()
            .await
            .unwrap()
            .contains(&"PUBLIC".to_string()));
        db.execute_query("CREATE TABLE t_one(id BIGINT PRIMARY KEY, txt VARCHAR(40))".into())
            .await
            .unwrap();
        let write = db
            .execute_query("INSERT INTO t_one VALUES(9007199254740993,'你好'),(2,NULL)".into())
            .await
            .unwrap();
        assert_eq!(write.row_count, 2);
        assert_eq!(
            db.list_tables(Some("PUBLIC".into())).await.unwrap()[0].name,
            "T_ONE"
        );
        let meta = db
            .get_table_metadata("PUBLIC".into(), "T_ONE".into())
            .await
            .unwrap();
        assert!(meta.columns[0].primary_key);
        assert_eq!(meta.columns.len(), 2);
        assert!(meta.indexes.iter().any(|i| i.unique && i.columns == ["ID"]));
        db.execute_query("CREATE TABLE child (parent BIGINT REFERENCES t_one(id))".into())
            .await
            .unwrap();
        let child = db
            .get_table_metadata("PUBLIC".into(), "CHILD".into())
            .await
            .unwrap();
        assert_eq!(child.foreign_keys[0].referenced_table, "T_ONE");
        let page = db
            .get_table_data(
                "PUBLIC".into(),
                "T_ONE".into(),
                2,
                1,
                Some("ID".into()),
                None,
                None,
                None,
                true,
            )
            .await
            .unwrap();
        assert_eq!(page.total, Some(2));
        assert_eq!(page.data[0]["ID"], "9007199254740993");
        assert_eq!(page.data[0]["TXT"], "你好");
        assert!(db.execute_query("INVALID SQL".into()).await.is_err());
        let res = db
            .execute_query("SELECT txt FROM t_one WHERE id=2".into())
            .await
            .unwrap();
        assert!(res.data[0]["TXT"].is_null());
        let too_many = db
            .execute_query("SELECT * FROM SYSTEM_RANGE(1, 10001)".into())
            .await
            .unwrap_err();
        assert!(too_many.message().contains("10000"));
        db.close().await;
        assert!(db.test_connection().await.is_err());
    }
}
