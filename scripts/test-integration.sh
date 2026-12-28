#!/usr/bin/env bash
set -euo pipefail

it_db="${IT_DB:-all}"
it_reuse_local_db="${IT_REUSE_LOCAL_DB:-0}"
it_container_prefix="${IT_CONTAINER_PREFIX:-dbpaw-it-$$-}"
export IT_CONTAINER_PREFIX="${it_container_prefix}"

oracle_client_detected() {
  local dyld_path="${DYLD_LIBRARY_PATH:-}"
  if [[ -n "${dyld_path}" ]]; then
    local old_ifs="${IFS}"
    IFS=':'
    for dir in ${dyld_path}; do
      if [[ -f "${dir}/libclntsh.dylib" ]]; then
        IFS="${old_ifs}"
        return 0
      fi
    done
    IFS="${old_ifs}"
  fi

  [[ -f "/opt/homebrew/lib/libclntsh.dylib" ]] && return 0
  [[ -f "/usr/local/lib/libclntsh.dylib" ]] && return 0
  [[ -f "${HOME}/lib/libclntsh.dylib" ]] && return 0

  return 1
}

print_oracle_preflight_notice() {
  echo "[oracle] Oracle integration tests require a local Oracle instance and Oracle Instant Client."

  if [[ "${it_reuse_local_db}" != "1" ]]; then
    echo "[oracle] IT_REUSE_LOCAL_DB=1 is not enabled; Oracle tests will be skipped."
    echo "[oracle] Real run example:"
    echo "          IT_REUSE_LOCAL_DB=1 ORACLE_HOST=127.0.0.1 ORACLE_PORT=1521 ORACLE_USER=system ORACLE_PASSWORD=... ORACLE_SERVICE=FREE IT_DB=oracle bun run test:integration"
    return 0
  fi

  if [[ -z "${ORACLE_PASSWORD:-}" ]]; then
    echo "[oracle] ORACLE_PASSWORD is not set; Oracle tests may skip during preflight."
  fi

  if ! oracle_client_detected; then
    echo "[oracle] Oracle Instant Client was not detected from DYLD_LIBRARY_PATH/common paths."
    echo "[oracle] If tests skip with DPI-1047, install Instant Client and export DYLD_LIBRARY_PATH to the directory containing libclntsh.dylib."
  fi
}

cleanup_it_containers() {
  if [[ "${it_reuse_local_db}" == "1" ]]; then
    return 0
  fi
  if ! command -v docker >/dev/null 2>&1; then
    return 0
  fi

  local ids
  ids="$(docker ps -aq --filter "name=${it_container_prefix}" || true)"
  if [[ -n "${ids}" ]]; then
    echo "[cleanup] removing leftover integration containers: ${it_container_prefix}*"
    local container_id
    while IFS= read -r container_id; do
      docker rm -fv "$container_id" >/dev/null 2>&1 || true
    done <<< "$ids"
  fi
}

if [[ "${it_db}" == jdbc-h2 ]]; then
  # Keep the developer's profiles and local SQLite database out of the tests.
  : "${H2_JAR:?Set H2_JAR to a trusted local H2 JAR}"
  [[ -f "$H2_JAR" ]] || { echo "H2_JAR is not a file" >&2; exit 1; }
  H2_JAR="$(cd "$(dirname "$H2_JAR")" && pwd)/$(basename "$H2_JAR")"
  export H2_JAR
  DBPAW_JDBC_TEST_HOME="$(mktemp -d "${TMPDIR:-/tmp}/dbpaw-jdbc.XXXXXXXX")"
  export DBPAW_JDBC_TEST_HOME
  trap 'rm -rf -- "$DBPAW_JDBC_TEST_HOME"' EXIT
  export CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}"
  export RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}"
  agent_dir=src-tauri/crates/dbpaw-core/agent
  "${JAVA_HOME:+$JAVA_HOME/bin/}javac" --release 17 -proc:none -encoding UTF-8 -d "$DBPAW_JDBC_TEST_HOME" \
    "$agent_dir/DbPawJdbc.java" "$agent_dir/DiagnosticsProbe.java"
  "${JAVA_HOME:+$JAVA_HOME/bin/}java" -cp "$DBPAW_JDBC_TEST_HOME" DiagnosticsProbe
  HOME="$DBPAW_JDBC_TEST_HOME" cargo test --locked --manifest-path src-tauri/Cargo.toml \
    --workspace --lib jdbc_h2_ -- --ignored --test-threads=1
  exit 0
fi

if [[ "${it_db}" == jdbc ]]; then
  if [[ "${it_reuse_local_db}" == 1 ]]; then
    echo "[jdbc] Requires disposable Docker containers. Unset IT_REUSE_LOCAL_DB." >&2
    exit 1
  fi
  # Restrict the exit trap to this run even if a caller supplied a broad prefix.
  it_container_prefix="dbpaw-jdbc-$$-${RANDOM}-"
  export IT_CONTAINER_PREFIX="${it_container_prefix}"
  trap cleanup_it_containers EXIT
  # CI already compiled both workspace test binaries. Keep standalone driver
  # development independent of desktop libraries on other machines.
  packages=(-p dbpaw-core)
  if [[ "${CI:-}" == true ]]; then
    packages=(--workspace)
  fi
  cargo test --locked --manifest-path src-tauri/Cargo.toml "${packages[@]}" --lib \
    db::drivers::jdbc::docker_tests:: -- --ignored --nocapture --test-threads=1
  exit 0
fi

cleanup_it_containers
trap cleanup_it_containers EXIT

case "${it_db}" in
  oracle|all)
    print_oracle_preflight_notice
    ;;
esac

run_integration_test() {
  local test_name="$1"
  echo "[run] integration test: ${test_name} (IT_REUSE_LOCAL_DB=${it_reuse_local_db})"
  local ignored_flag="--ignored"
  # redis_integration tests no longer use #[ignore]
  if [[ "${test_name}" == "redis_integration" ]]; then
    ignored_flag=""
  fi
  cargo test \
    --manifest-path src-tauri/Cargo.toml \
    --test "${test_name}" -- ${ignored_flag} --nocapture --test-threads=1
}

run_db2() {
  echo "=== Db2 ==="
  local container="db2_it"
  local password="testpass"
  local dbname="testdb"

  docker rm -fv "$container" 2>/dev/null || true
  docker run -d --name "$container" \
    -e LICENSE=accept \
    -e DB2INST1_PASSWORD="$password" \
    -e DBNAME="$dbname" \
    -p 50000:50000 \
    icr.io/db2_community/db2:11.5.9.0

  echo "Waiting for Db2 to initialize (this takes 60-90 seconds)..."
  sleep 90

  export IT_DB=db2
  export DB2_DATABASE="$dbname"
  export DB2_USERNAME="db2inst1"
  export DB2_PASSWORD="$password"
  run_integration_test "db2_integration"

  docker rm -fv "$container" 2>/dev/null || true
}

case "${it_db}" in
  proxy)
    run_integration_test "network_proxy_integration"
    ;;
  mysql)
    run_integration_test "mysql_integration"
    run_integration_test "mysql_command_integration"
    run_integration_test "mysql_stateful_command_integration"
    ;;
  starrocks)
    run_integration_test "starrocks_integration"
    run_integration_test "starrocks_command_integration"
    run_integration_test "starrocks_stateful_command_integration"
    ;;
  doris)
    run_integration_test "doris_integration"
    run_integration_test "doris_command_integration"
    ;;
  mariadb)
    run_integration_test "mariadb_integration"
    run_integration_test "mariadb_command_integration"
    run_integration_test "mariadb_stateful_command_integration"
    ;;
  postgres)
    run_integration_test "postgres_integration"
    run_integration_test "postgres_command_integration"
    run_integration_test "postgres_stateful_command_integration"
    ;;
  clickhouse)
    run_integration_test "clickhouse_integration"
    run_integration_test "clickhouse_command_integration"
    ;;
  mssql)
    run_integration_test "mssql_integration"
    run_integration_test "mssql_command_integration"
    run_integration_test "mssql_stateful_command_integration"
    ;;
  duckdb)
    run_integration_test "duckdb_integration"
    run_integration_test "duckdb_command_integration"
    ;;
  sqlite)
    run_integration_test "sqlite_integration"
    run_integration_test "sqlite_command_integration"
    run_integration_test "sqlite_stateful_command_integration"
    ;;
  oracle)
    run_integration_test "oracle_integration"
    run_integration_test "oracle_command_integration"
    ;;
  redis)
    if [[ "${it_reuse_local_db}" == "1" && -z "${REDIS_CLUSTER_HOSTS:-}" ]]; then
      echo "[redis] IT_REUSE_LOCAL_DB=1 detected but REDIS_CLUSTER_HOSTS is not set."
      echo "[redis] Cluster tests will be skipped. To run them, start the test environment first:"
      echo "[redis]   docker compose -f docker-compose.redis.yml up -d --wait"
    fi
    run_integration_test "redis_integration"
    ;;
  elasticsearch)
    run_integration_test "elasticsearch_integration"
    ;;
  mongodb)
    run_integration_test "mongodb_integration"
    ;;
  cassandra)
    run_integration_test "cassandra_integration"
    ;;
  db2)
    run_db2
    ;;
  all)
    IT_DB=proxy run_integration_test "network_proxy_integration"
    run_integration_test "mysql_integration"
    run_integration_test "mysql_command_integration"
    run_integration_test "mysql_stateful_command_integration"
    run_integration_test "mariadb_integration"
    run_integration_test "mariadb_command_integration"
    run_integration_test "mariadb_stateful_command_integration"
    run_integration_test "doris_integration"
    run_integration_test "doris_command_integration"
    run_integration_test "starrocks_integration"
    run_integration_test "starrocks_command_integration"
    run_integration_test "starrocks_stateful_command_integration"
    run_integration_test "postgres_integration"
    run_integration_test "postgres_command_integration"
    run_integration_test "postgres_stateful_command_integration"
    run_integration_test "clickhouse_integration"
    run_integration_test "clickhouse_command_integration"
    run_integration_test "mssql_integration"
    run_integration_test "mssql_command_integration"
    run_integration_test "mssql_stateful_command_integration"
    run_integration_test "duckdb_integration"
    run_integration_test "duckdb_command_integration"
    run_integration_test "sqlite_integration"
    run_integration_test "sqlite_command_integration"
    run_integration_test "sqlite_stateful_command_integration"
    run_integration_test "oracle_integration"
    run_integration_test "oracle_command_integration"
    run_integration_test "redis_integration"
    run_integration_test "elasticsearch_integration"
    run_integration_test "mongodb_integration"
    run_integration_test "cassandra_integration"
    run_db2
    ;;
  *)
    echo "[error] Invalid IT_DB='${it_db}'. Expected one of: jdbc-h2|jdbc|proxy|mysql|starrocks|doris|mariadb|postgres|clickhouse|mssql|duckdb|sqlite|oracle|redis|elasticsearch|mongodb|cassandra|db2|all"
    exit 1
    ;;
esac
