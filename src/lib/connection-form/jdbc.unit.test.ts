import { expect, test } from "bun:test";
import { jdbcChoices, jdbcUrl, jdbcProfile, newJdbcSetup } from "./jdbc";

for (const preset of jdbcChoices) {
  test("round-trip " + preset.name + " defaults", () => {
    const setup = newJdbcSetup(preset);
    expect(jdbcUrl(setup)).toBe(preset.url);
    expect(jdbcProfile(setup)).toBeNull();
    expect(jdbcProfile({ ...setup, jar: "driver.jar" })).toEqual({
      class: preset.driver,
      url: preset.url,
      jars: ["driver.jar"],
    });
  });
}
function setup(name: string) {
  return newJdbcSetup(jdbcChoices.find((p) => p.name === name)!);
}
test("vendor URL syntax and IPv6", () => {
  expect(
    jdbcUrl({
      ...setup("SQL Server"),
      host: "db.test",
      port: "1444",
      database: "Finance",
    }),
  ).toBe("jdbc:sqlserver://db.test:1444;databaseName=Finance;encrypt=true");
  expect(jdbcUrl({ ...setup("Oracle"), host: "::1", database: "DEV" })).toBe(
    "jdbc:oracle:thin:@//[::1]:1521/DEV",
  );
  expect(jdbcUrl({ ...setup("H2"), database: "demo" })).toBe(
    "jdbc:h2:mem:demo",
  );
});
test("reject embedded properties, credentials and invalid ports", () => {
  const pg = setup("PostgreSQL");
  for (const host of [
    "",
    "invalid host",
    "a:b@db",
    "host/path",
    "host:5432",
    "host?ssl=false",
    "[::zz]",
  ])
    expect(jdbcUrl({ ...pg, host })).toBeNull();
  for (const port of ["", "0", "65536", "-1", "1e3", "3.2"])
    expect(jdbcUrl({ ...pg, port })).toBeNull();
  for (const database of [
    "",
    "x?password=123",
    "x;INIT=run",
    "x;encrypt=false",
    "a/b",
    "a#b",
  ])
    expect(jdbcUrl({ ...pg, database })).toBeNull();
});
