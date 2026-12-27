import { expect, test } from "bun:test";
import { jdbcChanges, jdbcDeletes } from "./jdbcEdits";

const rows = [{ id: "9007199254740993", part: 2, txt: "old" }];
const pk = ["id", "part"];
test("JDBC groups updates by source row and retains original composite keys", () => {
  const change = {
    rowIndex: 3,
    sourceRowIndex: 0,
    column: "txt",
    originalValue: "old",
    newValue: "O'Reilly",
  };
  expect(
    jdbcChanges(
      rows,
      [change, { ...change, column: "part", newValue: "3" }],
      [],
      pk,
    ),
  ).toEqual([
    {
      op: "update",
      keys: { id: rows[0].id, part: "2" },
      values: { txt: "O'Reilly", part: "3" },
    },
  ]);
});
test("JDBC leaves defaults unset and distinguishes SQL NULL", () => {
  expect(
    jdbcChanges(
      [],
      [],
      [{ tempId: "a", values: { id: "", txt: "NULL", part: "2" } }],
      pk,
    ),
  ).toEqual([{ op: "insert", keys: {}, values: { txt: null, part: "2" } }]);
});
test("JDBC deletes require complete original keys", () => {
  expect(jdbcDeletes(rows, new Set([0]), pk)[0].keys).toEqual({
    id: rows[0].id,
    part: "2",
  });
  expect(() => jdbcDeletes(rows, new Set([0]), ["other"])).toThrow();
  expect(() => jdbcDeletes(rows, new Set([0]), [])).toThrow();
});

test("JDBC refuses to apply edits to replacement rows after refresh", () => {
  const change = {
    rowIndex: 0,
    sourceRowIndex: 0,
    sourceRow: rows[0],
    column: "txt",
    originalValue: "old",
    newValue: "edited",
  };
  expect(() => jdbcChanges([{ id: "2", part: 2 }], [change], [], pk)).toThrow();
});
