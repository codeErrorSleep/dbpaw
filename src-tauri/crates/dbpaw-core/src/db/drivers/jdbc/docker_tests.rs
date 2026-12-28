// Run through IT_DB=jdbc bun run test:integration. Never use a saved user connection.
use super::preset_tests::preset;
use super::{downloads, manager, ConnectionForm, DatabaseDriver, JdbcDriver, Profile};
use std::{
    path::Path,
    process::Command,
    time::{Duration, Instant},
};
use uuid::Uuid;

struct Container(String);

impl Drop for Container {
    fn drop(&mut self) {
        let _ = Command::new("docker").args(["rm", "-fv", &self.0]).output();
    }
}

fn docker(cmd: &mut Command) -> String {
    let out = cmd.output().expect("Docker CLI required");
    assert!(
        out.status.success(),
        "docker: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

async fn exercise(
    name: &str,
    image: &str,
    port: u16,
    user: &str,
    password_key: &str,
    schema: &str,
) {
    assert_eq!(std::env::var("IT_DB").as_deref(), Ok("jdbc"));
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let preset = preset(name);
    let jar = downloads::maven(root, &preset.coordinate, &|_| {})
        .await
        .unwrap();
    assert_eq!(
        downloads::cached(root, &preset.coordinate)
            .unwrap()
            .as_ref(),
        Some(&jar)
    );
    let password = format!("Aa!{}", Uuid::new_v4().simple());
    let prefix = std::env::var("IT_CONTAINER_PREFIX").unwrap_or_else(|_| "dbpaw-it-".into());
    let mut run = Command::new("docker");
    run.args([
        "run",
        "--rm",
        "-d",
        "--name",
        &format!("{prefix}jdbc-{}", Uuid::new_v4()),
        "-p",
        &format!("127.0.0.1::{port}"),
        "-e",
        password_key,
    ])
    .env(password_key, &password);
    let mssql = name == "SQL Server";
    match name {
        "MySQL" => run.args(["-e", "MYSQL_DATABASE=example"]),
        "MariaDB" => run.args(["-e", "MARIADB_DATABASE=example"]),
        "SQL Server" => run.args([
            "--platform",
            "linux/amd64",
            "-e",
            "ACCEPT_EULA=Y",
            "-e",
            "MSSQL_PID=Developer",
        ]),
        _ => &mut run,
    };
    let container = Container(docker(run.arg(image)));
    let binding =
        docker(Command::new("docker").args(["port", &container.0, &format!("{port}/tcp")]));
    assert!(binding.starts_with("127.0.0.1:"));
    let endpoint = format!("localhost:{port}");
    assert!(preset.url.contains(&endpoint));
    let mut profile = Profile {
        properties: Default::default(),
        class: preset.driver,
        url: preset.url.replace(&endpoint, &binding),
        jars: vec![jar],
    };
    let form = ConnectionForm {
        driver: "jdbc".into(),
        host: Some("probe".into()),
        username: Some(user.into()),
        password: Some(password),
        ..Default::default()
    };
    if mssql {
        let mut bootstrap = profile.clone();
        bootstrap.url = bootstrap
            .url
            .replace("databaseName=example", "databaseName=master");
        bootstrap.url.push_str(";trustServerCertificate=true");
        manager::store(root, "probe", bootstrap, false).unwrap();
        let init = wait_for_connection(&form, root).await;
        init.execute_query("CREATE DATABASE example".into())
            .await
            .unwrap();
        init.close().await;
        manager::store(root, "probe", profile.clone(), true).unwrap();
        let error = JdbcDriver::open(&form, root)
            .await
            .err()
            .expect("self-signed certificate must fail");
        assert!(error.to_string().contains("trusted CA"), "{error}");
        profile.url.push_str(";trustServerCertificate=true");
    }
    manager::store(root, "probe", profile, mssql).unwrap();
    let db = wait_for_connection(&form, root).await;
    db.test_connection().await.unwrap();
    if name == "PostgreSQL" {
        let long = db.execute_query_with_id("SELECT pg_sleep(12)".into(), Some("sleep"));
        let stop = async {
            tokio::time::sleep(Duration::from_millis(300)).await;
            db.cancel_query("sleep").await.unwrap()
        };
        let (result, confirmed) = tokio::join!(long, stop);
        assert!(confirmed);
        assert_eq!(
            result.unwrap_err().code(),
            crate::error::codes::QUERY_CANCELLED
        );
        db.test_connection().await.unwrap();
    }
    if name == "PostgreSQL" {
        for kind in ["http", "socks5"] {
            proxy_roundtrip(&form, root, &binding, kind).await;
        }
        if let Ok(port) = std::env::var("IT_JDBC_SSH_PORT") {
            let mut ssh = form.clone();
            ssh.ssh_enabled = Some(true);
            ssh.ssh_host = Some("127.0.0.1".into());
            ssh.ssh_port = Some(port.parse().unwrap());
            ssh.ssh_username = Some("jdbc-it".into());
            ssh.ssh_password = Some(std::env::var("IT_JDBC_SSH_PASSWORD").unwrap());
            let via = JdbcDriver::open(&ssh, root).await.unwrap();
            let result = via
                .execute_query("SELECT 'forwarded' AS label".into())
                .await
                .unwrap();
            assert_eq!(result.data[0]["label"], "forwarded");
            via.close().await;
        }
    }
    super::controls::check_transactions(&db).await;
    let query = |sql: &str| db.execute_query(sql.to_owned());
    let (ty, prefix) = if mssql {
        ("NVARCHAR", "N")
    } else {
        ("VARCHAR", "")
    };
    query(&format!(
        "CREATE TABLE paw_one(id BIGINT PRIMARY KEY, txt {ty}(40))"
    ))
    .await
    .unwrap();
    let write = query(&format!(
        "INSERT INTO paw_one VALUES(9007199254740993,{prefix}'你好'),(2,NULL)"
    ))
    .await
    .unwrap();
    assert_eq!(write.row_count, 2);
    query("CREATE TABLE child(pid BIGINT, CONSTRAINT fk_child FOREIGN KEY (pid) REFERENCES paw_one(id) ON DELETE CASCADE)")
        .await
        .unwrap();
    query("CREATE INDEX idx_child ON child(pid)").await.unwrap();
    let tables = db.list_tables(Some(schema.into())).await.unwrap();
    assert!(tables.iter().any(|t| t.name == "paw_one"));
    let meta = db
        .get_table_metadata(schema.into(), "paw_one".into())
        .await
        .unwrap();
    assert_eq!(meta.columns.len(), 2);
    assert!(meta.columns[0].primary_key);
    assert!(meta.indexes.iter().any(|i| i.unique && i.columns == ["id"]));
    let edits = serde_json::from_value::<Vec<super::TableEdit>>(serde_json::json!([
        {"op":"insert","keys":{},"values":{"id":"3","txt":"test"}},
        {"op":"update","keys":{"id":"3"},"values":{"txt":"O'Reilly"}},
        {"op":"delete","keys":{"id":"3"},"values":{}}
    ]))
    .unwrap();
    db.apply_table_edits(schema, "paw_one", &edits)
        .await
        .unwrap();
    assert!(query("SELECT id FROM paw_one WHERE id=3")
        .await
        .unwrap()
        .data
        .is_empty());
    check_grid_transaction(&db, schema, &edits).await;
    let child = db
        .get_table_metadata(schema.into(), "child".into())
        .await
        .unwrap();
    assert_eq!(child.foreign_keys[0].referenced_table, "paw_one");
    assert_eq!(child.foreign_keys[0].on_delete.as_deref(), Some("CASCADE"));
    assert!(child
        .indexes
        .iter()
        .any(|idx| idx.name == "idx_child" && idx.index_type.is_some()));
    assert!(
        meta.columns[1].r#type.contains("(40)"),
        "{:?}",
        meta.columns
    );
    let ddl = db
        .get_table_ddl(schema.into(), "child".into())
        .await
        .unwrap();
    assert!(
        ddl.contains("fk_child") && ddl.contains("ON DELETE CASCADE") && ddl.contains("idx_child"),
        "{ddl}"
    );
    assert_eq!(
        ddl.contains("JDBC metadata preview"),
        !schema.is_empty(),
        "{ddl}"
    );
    let page = db
        .get_table_data(
            schema.into(),
            "paw_one".into(),
            2,
            1,
            Some("id".into()),
            None,
            None,
            None,
            true,
        )
        .await
        .unwrap();
    assert_eq!(page.total, Some(2));
    assert_eq!(page.data[0]["id"], "9007199254740993");
    assert_eq!(page.data[0]["txt"], "你好");
    query("INSERT INTO paw_one VALUES(3,'same'),(4,'same'),(5,'other')")
        .await
        .unwrap();
    let filtered = db
        .get_table_data(
            schema.into(),
            "paw_one".into(),
            2,
            1,
            Some("id".into()),
            Some("asc".into()),
            Some("id BETWEEN 3 AND 5 AND txt LIKE 'sam%'".into()),
            Some("\"txt\" ASC, id DESC".into()),
            true,
        )
        .await
        .unwrap();
    assert_eq!(filtered.total, Some(2));
    assert_eq!(filtered.data.len(), 1);
    assert_eq!(filtered.data[0]["id"], "3");
    let chunk = db
        .get_table_data_chunk(
            schema.into(),
            "paw_one".into(),
            1,
            2,
            None,
            None,
            Some("txt IS NULL OR id IN (3,4)".into()),
            Some("id DESC".into()),
        )
        .await
        .unwrap();
    assert_eq!(chunk.total, None);
    assert_eq!(chunk.data[0]["id"], "4");
    assert_eq!(chunk.data[1]["id"], "3");
    assert!(query("INVALID SQL").await.is_err());
    assert!(query("SELECT txt FROM paw_one WHERE id=2")
        .await
        .unwrap()
        .data[0]["txt"]
        .is_null());
    assert_eq!(
        query("UPDATE paw_one SET txt='ok' WHERE id=2")
            .await
            .unwrap()
            .row_count,
        1
    );
    assert_eq!(
        query("DELETE FROM paw_one WHERE id=2")
            .await
            .unwrap()
            .row_count,
        1
    );
    db.close().await;
    assert!(db.test_connection().await.is_err());
}

async fn proxy_roundtrip(form: &ConnectionForm, root: &Path, binding: &str, kind: &'static str) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut config = form.clone();
    config.proxy = Some(
        serde_json::from_value(serde_json::json!({
            "enabled":true, "kind":kind, "host":"127.0.0.1",
            "port":listener.local_addr().unwrap().port()
        }))
        .unwrap(),
    );
    let target = binding.parse::<std::net::SocketAddr>().unwrap();
    let proxy = tokio::spawn(async move {
        let (mut client, _) = listener.accept().await.unwrap();
        let mut server = TcpStream::connect(target).await.unwrap();
        if kind == "socks5" {
            let mut hello = [0; 3];
            client.read_exact(&mut hello).await.unwrap();
            assert_eq!(hello, [5, 1, 0]);
            client.write_all(&[5, 0]).await.unwrap();
            let mut request = [0; 8];
            client.read_exact(&mut request).await.unwrap();
            assert_eq!(request, [5, 1, 0, 1, 127, 0, 0, 1]);
            assert_eq!(client.read_u16().await.unwrap(), target.port());
            client
                .write_all(&[5, 0, 0, 1, 127, 0, 0, 1, 0, 0])
                .await
                .unwrap();
        } else {
            let mut header = Vec::new();
            while !header.ends_with(b"\r\n\r\n") {
                header.push(client.read_u8().await.unwrap());
            }
            assert!(String::from_utf8(header)
                .unwrap()
                .starts_with(&format!("CONNECT {target} HTTP/1.1")));
            client.write_all(b"HTTP/1.1 200 OK\r\n\r\n").await.unwrap();
        }
        let _ = tokio::io::copy_bidirectional(&mut client, &mut server).await;
    });
    let db = JdbcDriver::open(&config, root).await.unwrap();
    let rows = db
        .execute_query("SELECT 'forwarded' AS label".into())
        .await
        .unwrap();
    assert_eq!(rows.data[0]["label"], "forwarded");
    db.close().await;
    tokio::time::timeout(Duration::from_secs(5), proxy)
        .await
        .unwrap()
        .unwrap();
}

async fn wait_for_connection(form: &ConnectionForm, root: &Path) -> JdbcDriver {
    let deadline = Instant::now() + Duration::from_secs(90);
    loop {
        match JdbcDriver::open(form, root).await {
            Ok(db) => return db,
            Err(err) if Instant::now() >= deadline => panic!("database startup failed: {err}"),
            Err(_) => tokio::time::sleep(Duration::from_secs(2)).await,
        }
    }
}

#[tokio::test]
#[ignore = "requires Docker, Java and Maven Central"]
async fn mysql() {
    exercise(
        "MySQL",
        "mysql:8.4",
        3306,
        "root",
        "MYSQL_ROOT_PASSWORD",
        "",
    )
    .await
}

#[tokio::test]
#[ignore = "requires Docker, Java and Maven Central"]
async fn mariadb() {
    exercise(
        "MariaDB",
        "mariadb:11",
        3306,
        "root",
        "MARIADB_ROOT_PASSWORD",
        "",
    )
    .await
}

#[tokio::test]
#[ignore = "requires Docker, Java and Maven Central"]
async fn postgres() {
    exercise(
        "PostgreSQL",
        "postgres:16-alpine",
        5432,
        "postgres",
        "POSTGRES_PASSWORD",
        "public",
    )
    .await
}

#[tokio::test]
#[ignore = "requires Docker, Java and Maven Central"]
async fn sql_server() {
    exercise(
        "SQL Server",
        "mcr.microsoft.com/mssql/server:2022-latest",
        1433,
        "sa",
        "MSSQL_SA_PASSWORD",
        "dbo",
    )
    .await
}

async fn check_grid_transaction(db: &JdbcDriver, schema: &str, edits: &[super::TableEdit]) {
    use super::SessionAction::*;
    let status = || db.jdbc_session(Status);
    let apply =
        |range: std::ops::Range<usize>| db.apply_table_edits(schema, "paw_one", &edits[range]);
    let rows = || db.execute_query("SELECT txt FROM paw_one WHERE id=3".into());
    let revision = status().await.unwrap().revision;
    let manual = db.jdbc_session(Manual { revision }).await.unwrap();
    apply(0..1).await.unwrap();
    let pending = status().await.unwrap();
    assert!(pending.pending);
    assert_ne!(pending.revision, manual.revision);
    // Update succeeds, duplicate insert fails. Only this batch should roll back.
    let invalid = serde_json::from_value::<Vec<super::TableEdit>>(serde_json::json!([
        {"op":"update","keys":{"id":"3"},"values":{"txt":"discard"}},
        {"op":"insert","keys":{},"values":{"id":"3","txt":"duplicate"}}
    ]))
    .unwrap();
    assert!(db
        .apply_table_edits(schema, "paw_one", &invalid)
        .await
        .is_err());
    assert_eq!(rows().await.unwrap().data[0]["txt"], "test");
    apply(1..2).await.unwrap();
    let revision = status().await.unwrap().revision;
    assert!(!db.jdbc_session(Commit { revision }).await.unwrap().pending);
    apply(2..3).await.unwrap();
    assert!(rows().await.unwrap().data.is_empty());
    let revision = status().await.unwrap().revision;
    assert!(
        !db.jdbc_session(Rollback { revision })
            .await
            .unwrap()
            .pending
    );
    assert_eq!(rows().await.unwrap().data[0]["txt"], "O'Reilly");
    apply(2..3).await.unwrap();
    let revision = status().await.unwrap().revision;
    let committed = db.jdbc_session(Commit { revision }).await.unwrap();
    db.jdbc_session(Auto {
        revision: committed.revision,
    })
    .await
    .unwrap();
    assert!(rows().await.unwrap().data.is_empty());
}
