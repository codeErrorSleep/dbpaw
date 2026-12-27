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
    query("CREATE TABLE child(pid BIGINT, FOREIGN KEY (pid) REFERENCES paw_one(id))")
        .await
        .unwrap();
    let tables = db.list_tables(Some(schema.into())).await.unwrap();
    assert!(tables.iter().any(|t| t.name == "paw_one"));
    let meta = db
        .get_table_metadata(schema.into(), "paw_one".into())
        .await
        .unwrap();
    assert_eq!(meta.columns.len(), 2);
    assert!(meta.columns[0].primary_key);
    assert!(meta.indexes.iter().any(|i| i.unique && i.columns == ["id"]));
    let child = db
        .get_table_metadata(schema.into(), "child".into())
        .await
        .unwrap();
    assert_eq!(child.foreign_keys[0].referenced_table, "paw_one");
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
