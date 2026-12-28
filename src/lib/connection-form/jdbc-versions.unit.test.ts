import { expect, test } from "bun:test";
import { managedDriver, withDriverVersion } from "./jdbc-versions";

const old = "maven/org/example/db.client/1.0/db.client-1.0.jar";
const next = "mirrors/abc/org/example/db.client/2.0/db.client-2.0.jar";
const local = "/Users/test/db.client-1.0.jar";
test("switches versions across mirrors without reordering dependencies", () => {
  expect(managedDriver(next)?.coordinate).toBe("org.example:db.client:2.0");
  expect(withDriverVersion([local, old, "extra.jar", old], next)).toEqual([
    local,
    next,
    "extra.jar",
  ]);
  expect(withDriverVersion([next], old)).toEqual([old]);
});
test("local jars and unrelated artifacts stay intact", () => {
  expect(managedDriver(local)).toBeUndefined();
  expect(withDriverVersion([local], old)).toEqual([local, old]);
  const other = old.replace("org/example", "com/example");
  expect(withDriverVersion([old, other], next)).toEqual([next, other]);
});
