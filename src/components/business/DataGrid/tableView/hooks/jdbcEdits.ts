import type { JdbcEdit } from "@/services/types/jdbc";
import type { TableRow } from "../types";
import type { InsertDraftRow, PendingChange } from "./useCellEditing";

function keyOf(row: TableRow, pk: string[]) {
  if (!row || !pk.length) throw new Error("Missing JDBC row or primary key");
  return Object.fromEntries(
    pk.map((name) => {
      const value = row[name];
      if (
        !Object.prototype.hasOwnProperty.call(row, name) ||
        value == null ||
        typeof value === "object"
      )
        throw new Error("Incomplete JDBC primary key");
      return [name, String(value)];
    }),
  );
}

export function jdbcDeletes(
  rows: TableRow[],
  selected: Set<number>,
  pk: string[],
): JdbcEdit[] {
  return Array.from(selected, (i) => ({
    op: "delete",
    keys: keyOf(rows[i], pk),
    values: {},
  }));
}

export function jdbcChanges(
  rows: TableRow[],
  changes: Iterable<PendingChange>,
  drafts: InsertDraftRow[],
  pk: string[],
): JdbcEdit[] {
  const updates = new Map<number, JdbcEdit>();
  for (const change of changes) {
    const index = change.sourceRowIndex;
    if (change.sourceRow && change.sourceRow !== rows[index]) {
      throw new Error("Table data changed. Refresh before editing this row.");
    }
    const edit = updates.get(index) ?? {
      op: "update",
      keys: keyOf(rows[index], pk),
      values: Object.create(null),
    };
    edit.values[change.column] = change.newValue;
    updates.set(index, edit);
  }
  const result = [...updates.values()];
  for (const draft of drafts) {
    const fields = Object.entries(draft.values).filter(
      ([, value]) => value.trim() !== "",
    );
    if (!fields.length) throw new Error("Enter at least one column value");
    result.push({
      op: "insert",
      keys: {},
      values: Object.fromEntries(
        fields.map(([k, v]) => [
          k,
          v.trim().toUpperCase() === "NULL" ? null : v,
        ]),
      ),
    });
  }
  return result;
}
