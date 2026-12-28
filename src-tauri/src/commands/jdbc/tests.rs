// Run through IT_DB=jdbc-h2. The launcher isolates HOME before starting the tests.
use super::*;
use crate::{
    commands::{connection, metadata, query},
    db::local::LocalDb,
    models::ConnectionForm,
};
use std::{env, fs, path::PathBuf, sync::Arc};

fn fixture(name: &str) -> (PathBuf, ConnectionForm, Profile) {
    fixture_with_options(name, "")
}

fn fixture_with_options(name: &str, options: &str) -> (PathBuf, ConnectionForm, Profile) {
    assert_eq!(env::var("IT_DB").as_deref(), Ok("jdbc-h2"));
    let home = PathBuf::from(env::var_os("DBPAW_JDBC_TEST_HOME").unwrap());
    assert_eq!(manager::root().unwrap(), home.join(".dbpaw/jdbc"));
    let jar = fs::canonicalize(env::var_os("H2_JAR").unwrap()).unwrap();
    let profile = serde_json::from_value(serde_json::json!({
        "class": "org.h2.Driver",
        "url": format!("jdbc:h2:mem:{name}{options}"),
        "jars": [jar],
    }))
    .unwrap();
    let form = ConnectionForm {
        name: Some(name.into()),
        driver: "jdbc".into(),
        host: Some(name.into()),
        username: Some("sa".into()),
        ..Default::default()
    };
    (home, form, profile)
}

#[tokio::test]
#[ignore = "IT_DB=jdbc-h2 with a temporary HOME and H2_JAR"]
async fn jdbc_h2_ephemeral_commands() {
    let (_, form, profile) = fixture("probe");
    manager::save("probe", profile, false).unwrap();
    let probe = connection::test_connection_ephemeral(form.clone())
        .await
        .unwrap();
    assert!(probe.success);
    let row = query::execute_by_conn_direct(form.clone(), "SELECT '就绪' AS LABEL".into())
        .await
        .unwrap();
    assert_eq!(row.data[0]["LABEL"], "就绪");
    manager::remove("probe").unwrap();
    assert!(connection::test_connection_ephemeral(form).await.is_err());
}

#[tokio::test]
#[ignore = "IT_DB=jdbc-h2 with a temporary HOME and H2_JAR"]
async fn jdbc_h2_saved_connection_shares_catalog_and_invalidates_sessions() {
    let (home, form, profile) = fixture("saved");
    let state = AppState::new();
    let db = LocalDb::init_with_app_dir(&home.join("local"))
        .await
        .unwrap();
    *state.local_db.lock().await = Some(Arc::new(db));
    save_profile(&state, "saved", profile.clone(), false)
        .await
        .unwrap();
    let id = connection::create_connection_direct(&state, form)
        .await
        .unwrap()
        .id;
    assert!(remove_profile(&state, "saved").await.is_err());
    let catalogs = connection::list_databases_by_id_direct(&state, id)
        .await
        .unwrap();
    assert_eq!(catalogs, ["SAVED"]);
    let execute = |sql: &str, database| {
        query::execute_query_by_id_direct(&state, id, sql.to_owned(), database, None, None)
    };
    execute(
        "CREATE TABLE demo (id BIGINT PRIMARY KEY, label VARCHAR(40))",
        None,
    )
    .await
    .unwrap();
    execute(
        "INSERT INTO demo VALUES (1, '共享会话')",
        Some(catalogs[0].clone()),
    )
    .await
    .unwrap();
    let meta = metadata::get_table_metadata_direct(
        &state,
        id,
        Some(catalogs[0].clone()),
        "PUBLIC".into(),
        "DEMO".into(),
    )
    .await
    .unwrap();
    assert!(meta.columns[0].primary_key);
    let rows = execute("SELECT label FROM demo", None).await.unwrap();
    assert_eq!(rows.data[0]["LABEL"], "共享会话");

    let batch = serde_json::from_value::<Vec<dbpaw_core::db::drivers::jdbc::TableEdit>>(
        serde_json::json!([
            {"op":"update","keys":{"ID":"1"},"values":{"LABEL":"edited"}}
        ]),
    )
    .unwrap();
    apply_edits(&state, id, "PUBLIC", "DEMO", &batch)
        .await
        .unwrap();
    let rows = execute("SELECT label FROM demo", None).await.unwrap();
    assert_eq!(rows.data[0]["LABEL"], "edited");

    let action = |a| Box::pin(session(&state, id, a));
    let revision = action(SessionAction::Status)
        .await
        .unwrap()
        .unwrap()
        .revision;
    let manual = action(SessionAction::Manual { revision })
        .await
        .unwrap()
        .unwrap();
    assert!(!manual.pending);
    let change = serde_json::from_value::<Vec<dbpaw_core::db::drivers::jdbc::TableEdit>>(
        serde_json::json!([
            {"op":"update","keys":{"ID":"1"},"values":{"LABEL":"draft"}}
        ]),
    )
    .unwrap();
    apply_edits(&state, id, "PUBLIC", "DEMO", &change)
        .await
        .unwrap();
    assert_eq!(
        execute("SELECT label FROM demo", None).await.unwrap().data[0]["LABEL"],
        "draft"
    );
    assert!(disconnect(&state, id).await.is_err());
    assert!(save_profile(&state, "saved", profile.clone(), true)
        .await
        .is_err());
    assert!(crate::jdbc_exit::check_update(&state, true).await.is_err());
    let mut pending = state.pool_manager.pending_jdbc().await;
    assert_eq!(pending.len(), 1);
    let (_, driver, revision) = pending.pop().unwrap();
    driver
        .jdbc_session(SessionAction::Rollback { revision })
        .await
        .unwrap();
    assert!(state.pool_manager.pending_jdbc().await.is_empty());
    assert_eq!(
        execute("SELECT label FROM demo", None).await.unwrap().data[0]["LABEL"],
        "edited"
    );
    // Leave manual mode deliberately. Profile replacement must not silently
    // resume an interrupted manual session in auto-commit.
    let revision = action(SessionAction::Status)
        .await
        .unwrap()
        .unwrap()
        .revision;
    action(SessionAction::Auto { revision }).await.unwrap();
    // Replacing a profile closes its JVM. A fresh H2 memory database has no demo table.
    save_profile(&state, "saved", profile, true).await.unwrap();
    assert!(state
        .pool_manager
        .get_connection(&id.to_string())
        .await
        .is_none());
    assert!(execute("SELECT label FROM demo", None).await.is_err());
    let rows = execute("SELECT 'ready' AS LABEL", None).await.unwrap();
    assert_eq!(rows.data[0]["LABEL"], "ready");
    connection::delete_connection_direct(&state, id)
        .await
        .unwrap();
    remove_profile(&state, "saved").await.unwrap();
    assert!(connection::get_connections_direct(&state)
        .await
        .unwrap()
        .is_empty());
}

#[tokio::test]
#[ignore = "IT_DB=jdbc-h2 with a temporary HOME and H2_JAR"]
async fn jdbc_h2_cancel_active_and_queued_queries() {
    use tokio::time::{sleep, timeout, Duration};
    let (home, form, profile) = fixture("cancel");
    let state = AppState::new();
    let db = LocalDb::init_with_app_dir(&home.join("cancel-local"))
        .await
        .unwrap();
    *state.local_db.lock().await = Some(Arc::new(db));
    save_profile(&state, "cancel", profile, false)
        .await
        .unwrap();
    let id = connection::create_connection_direct(&state, form)
        .await
        .unwrap()
        .id;
    let execute = |sql: &str, key: &str| {
        Box::pin(query::execute_query_by_id_direct(
            &state,
            id,
            sql.to_owned(),
            Some("CANCEL".into()),
            None,
            Some(key.to_owned()),
        ))
    };
    let cancel = |key: &str| {
        Box::pin(query::cancel_query_direct(
            &state,
            id.to_string(),
            key.to_owned(),
        ))
    };
    execute("CREATE TABLE markers(id INT)", "setup")
        .await
        .unwrap();
    let pool = state
        .pool_manager
        .get_connection(&id.to_string())
        .await
        .unwrap();
    assert!(pool
        .capabilities()
        .contains(crate::db::drivers::DriverCapabilities::QUERY_WITH_ID));
    let long = execute("SELECT SUM(X) FROM SYSTEM_RANGE(1, 1000000000)", "long");
    let queued = async {
        sleep(Duration::from_millis(150)).await;
        execute("INSERT INTO markers VALUES (1)", "queued").await
    };
    let control = async {
        sleep(Duration::from_millis(300)).await;
        assert!(!cancel("wrong-id").await.unwrap());
        assert!(cancel("queued").await.unwrap());
        assert!(!cancel("queued").await.unwrap());
        assert!(cancel("long").await.unwrap());
    };
    let (long, queued, ()) = timeout(Duration::from_secs(12), async {
        tokio::join!(long, queued, control)
    })
    .await
    .unwrap();
    for result in [long, queued] {
        assert_eq!(
            result.unwrap_err().code(),
            crate::error::codes::QUERY_CANCELLED
        );
    }
    assert!(!cancel("long").await.unwrap());
    let rows = execute("SELECT 'ready' AS LABEL FROM markers", "verify")
        .await
        .unwrap();
    assert!(rows.data.is_empty());
    let rows = execute("SELECT 'ready' AS LABEL", "long").await.unwrap();
    assert_eq!(rows.data[0]["LABEL"], "ready");
    let running = execute(
        "SELECT SUM(X) FROM SYSTEM_RANGE(1, 1000000000)",
        "interrupt",
    );
    let stop = async {
        sleep(Duration::from_millis(250)).await;
        disconnect(&state, id).await.unwrap();
    };
    let (interrupted, ()) = timeout(Duration::from_secs(4), async {
        tokio::join!(running, stop)
    })
    .await
    .expect("disconnect must interrupt active JDBC I/O");
    assert!(interrupted.is_err());
    assert!(state
        .pool_manager
        .get_connection(&id.to_string())
        .await
        .is_none());
    connection::delete_connection_direct(&state, id)
        .await
        .unwrap();
    remove_profile(&state, "cancel").await.unwrap();
}

#[tokio::test]
#[ignore = "IT_DB=jdbc-h2 with a temporary HOME and H2_JAR"]
async fn jdbc_h2_session_recovery_before_dispatch_never_replays_sql() {
    let (home, form, profile) = fixture("recovery");
    let state = AppState::new();
    let db = LocalDb::init_with_app_dir(&home.join("recovery-local"))
        .await
        .unwrap();
    *state.local_db.lock().await = Some(Arc::new(db));
    save_profile(&state, "recovery", profile, false)
        .await
        .unwrap();
    let id = connection::create_connection_direct(&state, form)
        .await
        .unwrap()
        .id;
    let key = id.to_string();
    let catalog = || connection::list_databases_by_id_direct(&state, id);
    catalog().await.unwrap();
    let old = state.pool_manager.get_connection(&key).await.unwrap();
    old.close().await;
    let (a, b) = tokio::join!(catalog(), catalog());
    assert_eq!(a.unwrap(), ["RECOVERY"]);
    assert_eq!(b.unwrap(), ["RECOVERY"]);
    let live = state.pool_manager.get_connection(&key).await.unwrap();
    assert!(!Arc::ptr_eq(&old, &live));
    state.pool_manager.remove_if_current(&key, &old).await;
    assert!(Arc::ptr_eq(
        &live,
        &state.pool_manager.get_connection(&key).await.unwrap()
    ));
    let execute =
        |sql: &str| query::execute_query_by_id_direct(&state, id, sql.into(), None, None, None);
    execute("CREATE TABLE probe (id INT)").await.unwrap();
    live.keep_alive().await.unwrap();
    execute("SELECT * FROM probe").await.unwrap();
    execute("SET AUTOCOMMIT FALSE").await.unwrap();
    live.close().await;
    live.keep_alive().await.unwrap();
    let error = execute("COMMIT").await.err().unwrap();
    assert_eq!(error.code(), dbpaw_core::error::codes::JDBC_SESSION_LOST);
    assert!(state.pool_manager.get_connection(&key).await.is_none());
    execute("SELECT 'fresh' AS LABEL").await.unwrap();
    let checkout = state.session_gate(id).await.read_owned().await;
    let closing = disconnect(&state, id);
    tokio::pin!(closing);
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(30), &mut closing)
            .await
            .is_err()
    );
    drop(checkout);
    closing.await.unwrap();
    assert!(state.pool_manager.get_connection(&key).await.is_none());
    assert_eq!(catalog().await.unwrap(), ["RECOVERY"]);
    state.pool_manager.close_all().await;
}

#[tokio::test]
#[ignore = "IT_DB=jdbc-h2 with a temporary HOME and H2_JAR"]
async fn jdbc_h2_session_controls_timeout_and_disconnect() {
    use SessionAction::*;
    let (home, form, profile) = fixture_with_options("controls", ";QUERY_TIMEOUT=2000");
    let state = AppState::new();
    let db = LocalDb::init_with_app_dir(&home.join("controls-local"))
        .await
        .unwrap();
    *state.local_db.lock().await = Some(Arc::new(db));
    save_profile(&state, "controls", profile, false)
        .await
        .unwrap();
    let id = connection::create_connection_direct(&state, form)
        .await
        .unwrap()
        .id;
    let act = |action| Box::pin(session(&state, id, action));
    assert!(act(Status).await.unwrap().is_none());
    let initial = act(Connect).await.unwrap().unwrap();
    let first = act(Timeout {
        revision: initial.revision,
        seconds: 1,
    })
    .await
    .unwrap()
    .unwrap();
    assert_eq!(first.timeout_seconds, 1);
    let run =
        |sql: &str| query::execute_query_by_id_direct(&state, id, sql.into(), None, None, None);
    let slow = Box::pin(run("SELECT SUM(X) FROM SYSTEM_RANGE(1, 1000000000)"));
    let check = async {
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        let info = act(Status).await.unwrap().unwrap();
        assert!(info.busy);
        assert!(act(Timeout {
            revision: info.revision.clone(),
            seconds: 9
        })
        .await
        .is_err());
        assert!(act(Manual {
            revision: info.revision
        })
        .await
        .is_err());
    };
    let (result, ()) = tokio::time::timeout(std::time::Duration::from_secs(8), async {
        tokio::join!(slow, check)
    })
    .await
    .unwrap();
    assert_eq!(
        result.unwrap_err().code(),
        crate::error::codes::QUERY_TIMEOUT
    );
    run("SELECT 'ready' AS LABEL").await.unwrap();
    let revision = act(Status).await.unwrap().unwrap().revision;
    act(Timeout {
        revision,
        seconds: 0,
    })
    .await
    .unwrap();
    let start = std::time::Instant::now();
    let restored = tokio::time::timeout(
        std::time::Duration::from_secs(8),
        Box::pin(run("SELECT SUM(X) FROM SYSTEM_RANGE(1, 1000000000)")),
    )
    .await
    .unwrap()
    .unwrap_err();
    assert_eq!(restored.code(), crate::error::codes::QUERY_TIMEOUT);
    assert!(start.elapsed() >= std::time::Duration::from_millis(1700));
    let revision = act(Status).await.unwrap().unwrap().revision;
    let timeout = act(Timeout {
        revision,
        seconds: 7,
    })
    .await
    .unwrap()
    .unwrap();
    let revision = timeout.revision;
    let manual = act(Manual { revision }).await.unwrap().unwrap();
    let key = id.to_string();
    let driver = state.pool_manager.get_connection(&key).await.unwrap();
    state.pool_manager.remove_if_current(&key, &driver).await;
    assert!(act(Commit {
        revision: manual.revision.clone()
    })
    .await
    .is_err());
    assert!(act(Status).await.unwrap().is_none());
    assert!(run("SELECT 'blocked'").await.is_err());
    assert!(act(Status).await.unwrap().unwrap().lost);
    let file = home.join("blocked.csv");
    let export = Box::pin(crate::commands::transfer::export_query_result_direct(
        &state,
        id,
        None,
        "SELECT 'blocked'".into(),
        "jdbc".into(),
        crate::commands::transfer::ExportFormat::Csv,
        Some(file.to_string_lossy().into_owned()),
    ))
    .await;
    assert!(export.is_err());
    assert!(!file.exists());
    let fresh = act(Connect).await.unwrap().unwrap();
    assert!(fresh.auto_commit);
    assert_eq!(fresh.timeout_seconds, 7);
    assert!(act(Rollback {
        revision: manual.revision
    })
    .await
    .is_err());
    disconnect(&state, id).await.unwrap();
}
