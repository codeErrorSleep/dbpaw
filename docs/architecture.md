# Architecture

DbPaw separates frontend (React/TypeScript) from backend (Rust) with communication via Tauri commands.

## Frontend (React + TypeScript)

**Directory Structure:**
- `src/components/ui/` - Shadcn/UI components (base UI primitives)
- `src/components/business/` - Business logic components:
  - `Editor/` - SQL editor (Monaco/CodeMirror)
  - `DataGrid/` - Query results and table data display
  - `Sidebar/` - Connection/database tree navigation
  - `Metadata/` - Table structure and schema views
  - `SqlLogs/` - Query execution history
- `src/components/settings/` - Settings dialogs
- `src/services/` - Tauri API wrapper and mocks
- `src/lib/` - Utilities (i18n, keyboard shortcuts, validation)
- `src/theme/` - Theme registry and management

**Key Patterns:**
- All Tauri backend calls go through `src/services/api.ts` which provides:
  - Mock mode (`VITE_USE_MOCK=true`) for frontend-only development
  - Type-safe wrappers around Tauri `invoke()` commands
  - Runtime detection (`isTauri()`) to handle non-Tauri environments
- Path alias: `@/` maps to `./src/`
- i18n: Files in `src/lib/i18n/locales/` (en, zh, ja supported)

## Backend (Rust + Tauri)

**Core Modules:**
- `src-tauri/src/commands/` - Tauri command handlers (exposed to frontend):
  - `connection.rs` - Connection CRUD and testing
  - `query.rs` - Query execution and cancellation
  - `metadata.rs` - Schema inspection (tables, structures, DDL)
  - `storage.rs` - Saved queries persistence
  - `ai.rs` - AI provider management and chat
  - `transfer.rs` - Import/export operations
- `src-tauri/crates/dbpaw-core/` is a standalone Rust crate with no Tauri dependency.
  - `src/db/drivers/` contains native drivers and the [generic JDBC driver](jdbc.md).
  - `src/db/pool_manager.rs` manages driver sessions.
  - `src/connection_input/`, `src/network/` and `src/ssh.rs` handle validation and transport.
  - `src/sql/` and `src/db/sql/` implement query guards, risk analysis and splitting.
- `src-tauri/src/db/local/` and migrations store desktop settings and saved connections.
- `src-tauri/src/state.rs` - Global app state (local DB + pool manager)
- `src-tauri/src/ai/` - AI provider integration (OpenAI-compatible APIs)
- `src-tauri/crates/dbpaw-core/src/models/` - Shared data types
- `src-tauri/crates/dbpaw-core/src/error.rs` - Error handling

**Key Patterns:**
- All database drivers implement `DatabaseDriver` trait (see `src-tauri/crates/dbpaw-core/src/db/drivers/traits.rs`)
- Connection pooling: Each database connection gets a managed pool via `PoolManager`
- State management: `AppState` holds `local_db` (SQLite) and `pool_manager`
- SSH tunneling: Transparent port forwarding for remote database access
- Error messages: Use `conn_failed_error()` to provide context-aware hints (TLS issues, auth failures, network problems)

## SQL dialects

Use `DatabaseDriver::sql_dialect()` for an open connection. The [SQL dialect module](../src-tauri/crates/dbpaw-core/src/sql/dialect.rs) lives in `dbpaw-core`. Native SQL drivers share a dialect constant with their query helpers. For a JDBC profile, the [JDBC mapping](../src-tauri/crates/dbpaw-core/src/db/drivers/jdbc/dialect.rs) checks both the Java driver class and URL prefix. An unknown or mismatched pair yields `Generic`. For JDBC grid reads, [table_query](../src-tauri/crates/dbpaw-core/src/sql/table_query.rs) parses filters and sorting into fixed operators, column references, literal parameters and sort keys. The agent resolves and quotes names using JDBC metadata and binds the same predicates for the page and optional count. Explicit order keys take precedence over the grid header. For native pagination the agent appends missing primary key columns as tie-breakers.

JDBC uses the dialect's page suffix when available. The agent checks server versions for Oracle and SQL Server and requires an order for SQL Server. When these checks fail or the dialect has no suffix, it skips rows with the cursor. Apply the offset exactly once.

- Pass individual names to `quote_identifier` or `qualified_table`. The driver validates names and chooses the schema first. Use `None` to omit the schema. Dots inside a name stay inside the quotes.
- Construct `PageWindow::new(page, limit)` after applying driver defaults. It checks the one-based page and guards against offset overflow. Bind the numeric values when the driver supports placeholders. For generated SQL with literal limits, `page_clause` returns the suffix without a leading space.
- SQL Server keeps its native TOP and ROW_NUMBER path. Its OFFSET/FETCH syntax requires ordering. Generic, Dameng, Kingbase and OceanBase do not generate a pagination suffix until compatibility is established. Do not treat dialect detection alone as evidence of server capabilities.
- Keep user SQL in the existing splitter and query guard. Dialect functions only build fragments from structured inputs.

## Common Frontend-Backend Communication Pattern

```typescript
// Frontend
import { api } from '@/services/api';
const result = await api.execute_query(connectionId, database, sql);
```

```rust
// Backend
#[tauri::command]
async fn execute_query(
    state: State<'_, AppState>,
    connection_id: i64,
    database: Option<String>,
    sql: String,
) -> Result<QueryResult, String> {
    // Implementation
}
```

## Build System
- Frontend: Vite with React plugin and TailwindCSS
- Backend: Cargo with sqlx (compile-time SQL checking disabled), tiberius (SQL Server), bb8 (pooling)
- Platform toolchain: Follows Tauri v2 prerequisites (see https://tauri.app/start/prerequisites/)
- Package manager: Bun (preferred) or npm/pnpm

## CI/GitHub Actions
- `.github/workflows/ci.yml` - Main CI pipeline
- Tests run on: Ubuntu (Linux), macOS, Windows
- Integration tests use Docker containers (testcontainers)
- Release builds triggered on tags

## Mock Development
- Use `bun dev:mock` for rapid UI iteration without Rust compilation
- Mocks defined in `src/services/mocks.ts`
- Useful for working on: themes, UI components, layouts, i18n

## SSH Tunneling
- Handled transparently in connection layer
- SSH config in connection form, tunnel established before database connection
- Port forwarding lifetime managed with connection pool

## Translation/i18n
- Framework: i18next + react-i18next
- Locale files: `src/lib/i18n/locales/*.ts` (TypeScript, not JSON)
- Supported: English (en), Chinese (zh)
- To add language: Create locale file and register in `src/lib/i18n/index.ts`
