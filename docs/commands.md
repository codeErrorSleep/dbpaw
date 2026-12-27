# Commands Reference

## Development
- `bun install` - Install dependencies
- `bun dev:mock` - Frontend-only development with mock data (recommended for UI work)
- `bun tauri dev` - Full Tauri app with Rust backend (for end-to-end testing)
- `bun tauri build` - Production build

## Testing
See [testing.md](./testing.md) for full documentation.

Quick reference:
- `bun run test:all` - Run all tests (unit, service, Rust, integration)
- `bun run test:unit` - Run TypeScript unit tests (files: `*.unit.test.ts`)
- `bun run test:service` - Run service layer tests (files: `*.service.test.ts`)
- `bun run test:rust:unit` - Run Rust unit tests (`cargo test --workspace --lib`)
- `bun run test:integration` - Run database integration tests (requires Docker)
  - `IT_DB=mysql bun run test:integration` - Test specific database
  - `IT_DB=jdbc bun run test:integration` - Run the opt-in [four-database JDBC suite](jdbc.md) with Docker, Maven Central and JDK 17+
  - `IT_DB=all bun run test:integration` - Run the native database suites
  - `IT_REUSE_LOCAL_DB=1` - Reuse existing local database containers
- `bun run test:smoke` - Quick validation (typecheck, lint, unit tests)
- `bun run test:ci` - Full CI test suite

## Code Quality
- `bun run typecheck` - TypeScript type checking
- `bun run lint` - Lint TypeScript/JSON files with Prettier
- `bun run lint:rust` - Check Rust code (`cargo check`)
- `bun run format` - Format TypeScript files with Prettier

## Rust disk usage

Run `bun run rust:disk` on macOS or Linux to inspect the Cargo target directory, free space and bundled DuckDB outputs. This works with `CARGO_TARGET_DIR`. The report is read-only. The DuckDB subtotal is already included in the build and dependency directories.

Check usage when changing toolchains or dependency features. Multiple build hashes can be active at once. If space runs low, stop builds first and review incremental outputs. Cleaning `libduckdb-sys` also removes active artifacts and forces an expensive C++ rebuild. Avoid automatic full cleans.

Development and test builds omit debug symbols for `libduckdb-sys` only. To debug DuckDB internals, temporarily override the package profile with `cargo test --config 'profile.dev.package.libduckdb-sys.debug=2' --manifest-path src-tauri/Cargo.toml --lib duckdb`. Changing the profile can create another set of build artifacts.

## Website
- `bun run website:dev` - Run Astro marketing site locally
- `bun run website:build` - Build marketing site

## Rust build disk usage

Check usage periodically, especially after switching Rust toolchains, profiles or feature sets. These commands only inspect files.

```sh
df -h .
du -sh src-tauri/target
du -sh src-tauri/target/debug/{build,deps,incremental}
du -sh src-tauri/target/debug/build/libduckdb-sys-*/out
cargo clean --manifest-path src-tauri/Cargo.toml --dry-run -p libduckdb-sys
```

The bundled DuckDB build can have several active variants. A package clean preview may count duplicate paths. Use directory sizes to assess the cost. Keep the shared target directory during active development. If disk space is tight, stop builds and consider clearing incremental outputs first. Cleaning libduckdb-sys forces an expensive native rebuild. Avoid routine full cleans.
