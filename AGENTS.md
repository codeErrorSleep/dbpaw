# AGENTS.md

This file is an **immunity system**. Every rule below exists because an agent
once made this mistake. When you find a new failure mode, add a rule here so
it never happens again.

## Rust / Cargo

- Update `hickory-resolver`, `hickory-net`, and `hickory-proto` together. Cargo can resolve mismatched patch versions that fail to compile because the resolver expects missing network error variants.

- An uncaught JDBC worker failure must terminate the agent. Replacing the worker leaves Rust waiting forever for the missing protocol reply.

- Tauri injects `Channel<T>` as a command argument. Wrapping it in `Option` requires an unavailable Deserialize implementation. Pass a channel with a no-op listener when the caller does not need progress.

- Check actual disk usage before estimating build-cache savings. Cargo package clean dry runs can list the same DuckDB paths twice. Deduplicate paths and account for hard links before reporting reclaimable space.

- Compile the JDBC agent at build time with JDK 17+ and test it with the managed JRE. Launching a Java source file requires a compiler and fails on JRE-only installations.

- After modifying any `.rs` file, always run `cargo check` before declaring
  done. TypeScript compilation alone does not catch Rust errors.
- In a dirty worktree, do not run broad `cargo fmt` for a narrow Rust change.
  Format only the Rust files touched by the task so unrelated user WIP is not
  rewritten.
- Invoking `rustfmt` on a crate root such as `lib.rs` can recursively format
  child modules. For narrow changes to a module root, pass
  `--config skip_children=true`, then verify `git status` immediately so
  unrelated Rust files are not rewritten.
- Structured errors must cross the backend from the inside out. New or modified
  service/internal code should return `Result<T, AppError>` from
  `src-tauri/crates/dbpaw-core/src/error.rs`; Tauri commands return `Result<T, AppError>` directly
  — `AppError` implements `Serialize` and is sent as a structured JSON object
  `{code, message, hint, category}` to the frontend. Do **not** use
  `.map_err(String::from)` at the command boundary. Database drivers are
  still migrating, so do not introduce new string-tag protocols like
  `[VALIDATION_ERROR]`, `[UNSUPPORTED]`, or `[ERR-1001]`; when touching driver
  code, migrate toward `DbError` or `AppError` instead of parsing strings.
- When adding a new database driver, do **three** things — not two, not four:
  1. Add the module in `src-tauri/crates/dbpaw-core/src/db/drivers/<name>.rs`
  2. Add the `pub mod <name>;` declaration in `src-tauri/crates/dbpaw-core/src/db/drivers/mod.rs`
  3. Register it in the `connect()` match arms and imports in
     `src-tauri/crates/dbpaw-core/src/db/drivers/registry.rs`
- When a driver's type is MySQL-family (mariadb, tidb, starrocks, doris),
  update `is_mysql_family_driver()` in `src-tauri/crates/dbpaw-core/src/db/drivers/registry.rs`
  if the new driver belongs there.
- Oracle tests require the Oracle Instant Client installed locally. The
  `scripts/test-integration.sh` script detects this via `DYLD_LIBRARY_PATH` and
  common paths. Integration tests for Oracle will be **skipped** if the client
  is missing — do not try to "fix" the test to run without it.
- Error messages for connection failures **must** use `conn_failed_error()` in
  `src-tauri/crates/dbpaw-core/src/db/drivers/mod.rs`. This provides context-aware hints (TLS,
  auth, network). Raw error strings confuse users.
- Integration tests are marked `#[ignore]` and require `IT_DB=<name>` env
  variable to run. They also need Docker. Do not remove `#[ignore]` to "make
  tests pass" in CI.

## Frontend / TypeScript

- Connection dialogs must release their portal and overlay on close even when a
  background WebView pauses CSS animations. Test with paused exit animations.
- Bind JDBC install approval to the displayed Maven repository. Clear the selected JAR before switching and refresh inventory only after the new setting is saved, so old cache checks cannot re-enable a stale driver.

- Keep frontend helpers compatible with the configured TypeScript library target. Array.at is unavailable here even when the local Bun runtime supports it.

- `src/services/api/core.ts` is the **only** file that imports `@tauri-apps/api/core`, including for progress channels. Never
  call `@tauri-apps/api/core` invoke directly from components or other services.
  Domain wrappers live in `src/services/api/{query,metadata,redis,...}.ts`.
- `invoke()` in `src/services/api/core.ts` has a single typed overload
  constrained by `CommandMap`. Never write `invoke<ReturnType>(...)` — the
  return type is inferred from the command name. Explicit generics bypass
  type checking by falling through to an unconstrained overload.
- When a Tauri command's parameter types change, update **both**:
  - The Rust `#[tauri::command]` signature
  - The corresponding TypeScript wrapper in `src/services/api/`
- Mock mode (`VITE_USE_MOCK=true`) is for rapid UI iteration. The mock
  implementations live in `src/services/mocks/`. When adding a new API
  method to `api/`, always add a corresponding mock entry.
- i18n locale files are TypeScript, not JSON. After adding a new locale file
  in `src/lib/i18n/locales/`, register it in `src/lib/i18n/index.ts`.
- Until the i18n entry point composes the split domain locale modules, update
  translation keys in both `locales/{en,zh}.ts` and the matching
  `locales/{en,zh}/<domain>.ts` files. The app currently imports the monolithic
  files, so changing only a split domain file has no runtime effect.
- The keyboard-shortcut registry lives in `src/lib/shortcuts/defaults.ts`.
  The `ShortcutsProvider` in `src/contexts/ShortcutsContext.tsx` is the
  ONLY component allowed to call `getSetting`/`saveSetting` for the
  `shortcuts.v1` store key (mirrors the api.ts-invokes-Tauri rule above).
  Components must read bindings via `useShortcutBinding(id)`,
  `useShortcutBindings()`, or `useShortcutMatcher()`, never directly
  from the store. When adding a new shortcut, add an entry to
  `SHORTCUT_DEFAULTS`, a label under `settings.shortcuts.label.*` in
  every locale, and wire the matcher call in the appropriate handler
  site — do not hard-code the key.
- Render each connection settings section once and keep form control IDs unique. Duplicate IDs can make labels and Playwright locators resolve only the first control, hiding a duplicated section.
- Icon-only buttons that trigger user actions must have an accessible name
  (`aria-label`, and usually matching `title`) from i18n text. Without this,
  Playwright flow tests have to click by position and can miss the exact
  "button exists but crashes when clicked" regression they are meant to catch.
- Effects that set React state must not depend on unstable callback identities
  unless the callback is deliberately memoized. For "read latest callback but
  do not re-run" cases, store the callback in a ref. When updating `Set`/`Map`
  state inside effects, return the previous object if the key/value is already
  present so a no-op does not trigger a render loop.
- Persisted editor selections can outlive document edits. When restoring a
  CodeMirror selection, clamp both endpoints to the full `[0, doc.length]`
  range; limiting only the upper bound still allows invalid negative offsets.

## Database Drivers

- Evict a failed pooled driver only if the pool still contains that instance.
  Never send pending SQL to a replacement session after losing transaction state.
- Replace managed JARs by Maven group and artifact in classpath order. Appending
  another version can leave the older driver active.
- For JDBC connection errors, preserve nonzero vendor codes independently of
  SQLState validation. Never forward unvalidated SQLState or vendor messages.

- An SSH listener thread must hold only a weak reference to its shutdown guard. A strong reference prevents the last connection owner from releasing the listener.

- Keep dbpaw-core independent of Tauri. Run cargo tests for both workspace members so moving a module into the core does not silently drop its tests from CI.
- Preserve the full driver DDL in the metadata panel and clipboard. A regex ending at the first semicolon can truncate quoted defaults, comments and subsequent index statements.
- Apply JDBC page offsets once, in SQL or in the cursor fallback. When skipping past the last row, stop after the first false result from ResultSet.next(). Forward-only drivers may reject another call.
- Signal JDBC shutdown before waiting for the child mutex. An active exchange owns the child and cannot receive pool cancellation once detached.
- Never replay a JDBC operation after losing the agent response. The database may already have committed the write. Discard that session and reconnect on the next request.

- Decode nullable SQLite JSON columns with `try_get::<Option<String>, _>()` before parsing. Reading SQL NULL as `String` can yield an empty string and break existing connections with JSON EOF errors. Nullable ports also need `Option<i64>` decoding: SQL NULL read as an integer can become `Some(0)` and fail validation even when SSH is disabled.
- Local SQLite migrations must verify the actual table, column, index, and
  trigger they require. Never infer that every migration ran from the presence
  of `connections` or from version records alone. Check multi-column migrations
  per column and keep repairs transactional so interrupted runs can recover.
- Every driver implements the `DatabaseDriver` trait re-exported by
  `src-tauri/crates/dbpaw-core/src/db/drivers/mod.rs`.
  The trait has required methods (`connect`, `list_databases`, `list_tables`,
  `get_table_structure`, `get_table_metadata`, `get_table_ddl`,
  `get_table_data`, `get_table_data_chunk`, `execute_query`,
  `get_schema_overview`, `close`) and optional ones (`list_routines`,
  `get_routine_ddl`, `execute_query_with_id`).
- When forwarding a connection through a proxy or tunnel, rewrite every endpoint source used by the driver, including cached Redis seed nodes. Reject unsupported topology discovery modes so discovered nodes cannot silently bypass the proxy.
- Do not add driver-specific connection logic outside the driver module.
  SSH tunneling is handled transparently in the connection layer, not in
  individual drivers.
- SQL statement splitting lives in `src-tauri/crates/dbpaw-core/src/db/sql/splitter.rs`
  (`split_sql_statements`, `first_sql_keyword`). `src-tauri/crates/dbpaw-core/src/db/drivers/mod.rs`
  only re-exports splitter helpers as a compatibility layer. Do not reimplement
  SQL parsing in individual drivers.
- Keep JDBC timeout updates separate from the connection checkout lock. Holding checkout during SQL prevents explicit disconnect from interrupting an active statement.
- Track manual JDBC work independently of the SQL risk dialog. Result-producing queries can write through functions or data-modifying CTEs. Guard updater restarts before requesting restart, since they can bypass exit prevention.
- SQL safety analysis must inspect more than the first keyword:
  `EXPLAIN ANALYZE` can execute an underlying write, and `SELECT ... INTO` can
  write data. Do not classify every `EXPLAIN` or `SELECT` as read-only.
- `TableInfo.type` is a logical object category consumed by sidebar grouping,
  not a database-specific storage engine. Drivers must return the categories
  expected by the tree (`table`/`BASE TABLE` and the driver's view categories);
  expose engine details through table metadata instead.

## Testing

- Box large nested async connection and query futures in JDBC command tests. Composing setup and concurrent query controls inline can overflow the debug test thread stack.
- Manual JDBC grid writes must use a savepoint in the existing session. Never commit the caller’s transaction or roll back earlier batches on a failed edit. Restore saved query timeouts before pooling a replacement session.
- Bind JDBC transaction decisions to the exact session revision. Never create a fresh connection to finalize a transaction, and roll back before restoring auto-commit.

- For sidebar background menus, filter the connection tree to an empty state and right-click the tree itself. Offsets below a named connection can hit another row when fixtures grow.
- For asynchronous deletion, use retrying assertions on the specific item and remaining list. An immediate count after the click can read the pre-delete render.

- In hook tests, wait for a distinct response value such as a returned cursor or key. An initially false loading flag can pass before the first request starts.

- Use visible, exact connection names in editor setup. Hidden saved-query labels can contain the same connection name in parentheses and intercept a partial text locator.
- Box large Rust command futures before joining multiple queries and cancellation in a debug test. Keeping them inline can overflow the default test thread stack.

- Cross-driver connectivity probes should select a text constant. Integer query results may intentionally be returned as strings to preserve precision; do not mistake that representation for a proxy or connectivity failure.
- SQL Server containers can generate self-signed certificates. For JDBC SQLState 08S01, verify the underlying TLS exception before diagnosing a certificate issue. Scope any trustServerCertificate=true override to the disposable test container and keep certificate validation enabled in the preset.

- In Bun + happy-dom tests, initialize `window.SyntaxError` from the global
  constructor before using DOM selectors. Happy DOM's selector parser constructs
  it even for valid selectors; a missing intrinsic otherwise causes a misleading
  `undefined is not a constructor` failure (see `test-setup.ts`).
- Do not edit a shell script while it is still executing: Bash can resume
  reading at a stale byte offset and run fragments of the modified file.
  Finish or stop the process before editing, or validate an immutable copy.
- In React hook tests, do not await a Promise inside the same `act()` when that
  Promise can only resolve after React commits a state update scheduled by that
  `act()`. Commit the state update in one `act()`, then await the dependent
  Promise in a second `act()`; otherwise the test deadlocks until timeout.
- Bun's text `bun.lock` is JSON-compatible but has no inferred Prettier parser.
  Keep it package-manager controlled and out of the generic Prettier lint
  glob; dependency integrity is checked with `bun install --frozen-lockfile`.
- Architecture checks must distinguish the typed `invoke` exported by
  `src/services/api/core.ts` from Tauri's raw invoke. Domain wrappers under
  `src/services/api/` may call the typed wrapper; no other layer may do so.
- Focus new virtualized draft rows once when their input mounts. Scheduling focus on every draft value change can redirect the next column's input into the first cell.
- DataGrid editability depends on a separate asynchronous table-metadata
  request. E2E flows that edit cells or add draft rows must wait for the
  relevant control/cell to become enabled, not merely for row data to render.
- SQL editor provenance tests depend on the parent tab state observing every
  CodeMirror change before execution starts. Do not debounce the parent
  `onChange` update when `documentRevision` is used for execution snapshots;
  otherwise a just-edited query is immediately mislabeled as an older result.
- For large SQL fixtures in editor E2E tests, use `keyboard.insertText()` after
  focusing the editor. `keyboard.type(..., { delay: 0 })` still sends events
  per character and can exhaust the CI timeout before the behavior under test
  runs. Keep per-key input for tests that actually verify keyboard behavior.
- Rust integration tests follow three levels:
  - `<db>_integration.rs` — direct driver method testing
  - `<db>_command_integration.rs` — ephemeral connection commands
  - `<db>_stateful_command_integration.rs` — saved connection workflows
  All three must be added to `scripts/test-integration.sh` when adding a new
  database.
- Integration tests run with `--test-threads=1`. Do not change this —
  database containers are shared and parallel tests collide.
- Use `IT_REUSE_LOCAL_DB=1` to skip container creation during local
  development iterations.

## Release / Packaging

- Test macOS Cmd+Q separately from window close with an uncommitted JDBC write. Route the Quit menu action through the transaction guard before requesting exit.

- A packaged macOS updater may relaunch outside a temporary HOME. Verify the
  running bundle and active profile after restart before interacting with saved
  connections. Run JDBC H2 command tests via `IT_DB=jdbc-h2` and
  `scripts/test-integration.sh` so the launcher creates an isolated HOME.

- The Astro site has its own Bun lockfile. Verify `bun run website:build` from a clean checkout without relying on root dependencies or an existing website/node_modules.
- Rust cache targets are relative to the workspace root. Use `src-tauri -> target` for the default output directory in GitHub Actions.

- Before tagging a release, run a Tauri bundle build. Cargo and TypeScript checks can both pass while the Tauri CLI rejects mismatched major/minor versions of Rust crates and their JavaScript packages.
- Track GitHub release publication and third-party update-service synchronization separately. Verify the public `latest.json` and the updater endpoint in `src-tauri/tauri.conf.json`; an external service DNS failure must not be reported as a failed GitHub release or a successful service sync.
- Intel macOS release dependencies must not bootstrap Homebrew under Rosetta:
  Homebrew's current installer rejects x86_64. Build unixODBC with Xcode for
  the target architecture, verify the dylib architecture, and pass its install
  prefix to the Rust linker and pkg-config. Use `lipo <file> -verify_arch x86_64`:
  the input must precede `-verify_arch`, which consumes architecture arguments.
  Keep runtime configuration paths outside the runner's temporary prefix and
  stage installation with `DESTDIR` to avoid changing the host configuration.
- The GitHub release workflow's macOS updater path only requires the signed
  `.app.tar.gz` updater bundle. Do not let optional DMG generation block CI
  unless the release intentionally needs a DMG asset; use `tauri build
  --bundles app` for macOS updater builds.

## General

- Use `bun run rust:disk` for build-space reports on macOS and Linux. It measures deps and incremental together so shared hard links are counted once.

- `CLAUDE.md` is a **table of contents** — it points to deeper docs but does
  not duplicate them. If you need architecture details, read `docs/architecture.md`.
  If you need commands, read `docs/commands.md`.
- Do not add instructions to `CLAUDE.md` that apply only in a specific
  context. Add them here in `AGENTS.md` instead, or in a skill file under
  `.claude/skills/`.
- When you encounter a new failure mode during this session, add an entry to
  this file. The file grows as the project's institutional knowledge grows.

## Hot Files Governance

The following files are modification hotspots (most commits in last 30 days).
Before modifying them, check line count. If over threshold, suggest extracting
logic before adding more.

| File | Threshold | Extraction strategy |
|------|-----------|---------------------|
| `src/components/business/DataGrid/TableView.tsx` | 500 lines | Extract to hooks in `tableView/hooks/` |
| `src/components/business/Sidebar/ConnectionList.tsx` | 500 lines | Split tree state, dialog state, action handlers |
| `src-tauri/src/commands/query.rs` | 600 lines | Extract helpers to `db/` or `services/` |
| `src-tauri/src/commands/metadata.rs` | 600 lines | Extract helpers to `db/` or `services/` |
| `src-tauri/src/lib.rs` | 500 lines | Move command registration to module-level helpers |
| `src/lib/i18n/locales/*.ts` | 800 lines | Split by domain, re-export from index |

**Rules:**
1. When modifying a hot file, first check `wc -l`. If over threshold, inform the
   user and suggest extraction targets before proceeding.
2. Do not add new top-level functions or handlers to hot files. Extract to
   hooks, helpers, or service modules first, then import.
3. For `TableView.tsx`: only orchestration and layout belong here. State logic,
   event handlers, and data transformations go in `tableView/hooks/`.
4. For `ConnectionList.tsx`: split into `useTreeState`, `useDialogState`,
   `useConnectionActions` hooks.
5. For `lib.rs`: prefer `commands::<module>::register(builder)` pattern over
   listing every command inline.
