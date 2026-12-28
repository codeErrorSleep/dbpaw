// A tab can remain cached while its table component is unmounted.
const versions = new Map<number, number>();
const loaded = new WeakMap<object, { id: number; version: number }>();

export function invalidateJdbcTables(id: number) {
  versions.set(id, (versions.get(id) ?? 0) + 1);
  window.dispatchEvent(new Event("dbpaw:jdbc-session-changed"));
}

export function needsJdbcRefresh(id: number, rows: object) {
  const previous = loaded.get(rows);
  if (!previous || previous.id !== id) {
    markJdbcLoaded(id, rows);
    return false;
  }
  return previous.version !== (versions.get(id) ?? 0);
}

export function markJdbcLoaded(id: number, rows: object) {
  loaded.set(rows, { id, version: versions.get(id) ?? 0 });
}
