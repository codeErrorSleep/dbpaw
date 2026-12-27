#!/usr/bin/env bash
# Read-only report for macOS and Linux. Cargo resolves custom target directories.
set -euo pipefail
cd "$(dirname "$0")/.."
target="$(cargo metadata --manifest-path src-tauri/Cargo.toml --no-deps --format-version 1 --offline --locked |
  bun -e 'console.log(JSON.parse(await Bun.stdin.text()).target_directory)')"

if [[ ! -d "$target" ]]; then
  echo "No build directory at $target"
  exit 0
fi

echo "Cargo target directory"
du -sh "$target"
df -h "$target"

# Each line is a breakdown of the total above. Do not sum parent and child rows.
shopt -s nullglob
for profile in debug release; do
  dir="$target/$profile"
  [[ -d "$dir" ]] || continue
  printf '\n%s output\n' "$profile"
  parts=()
  for part in build deps incremental examples; do
    if [[ -d "$dir/$part" ]]; then
      parts+=("$dir/$part")
    fi
  done
  # Count shared inodes only once across deps and incremental.
  if (( ${#parts[@]} )); then
    du -sh "${parts[@]}"
  fi
  outputs=("$dir"/build/libduckdb-sys-*/out)
  libs=("$dir"/deps/liblibduckdb_sys-*.rlib)
  echo "Bundled DuckDB output directories (${#outputs[@]}) and Rust archives (${#libs[@]})"
  if (( ${#outputs[@]} + ${#libs[@]} )); then
    du -sch "$dir"/build/libduckdb-sys-*/out "$dir"/deps/liblibduckdb_sys-*.rlib
  fi
done
