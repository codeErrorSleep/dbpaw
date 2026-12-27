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

test("four vendor endpoints and optional Dameng schema", () => {
  for (const [name, url] of [
    ["Dameng", "jdbc:dm://db.test:5236?schema=DEV"],
    ["KingbaseES", "jdbc:kingbase8://db.test:54321/DEV"],
    ["OceanBase", "jdbc:oceanbase://db.test:2881/DEV"],
    ["openGauss", "jdbc:opengauss://db.test:5432/DEV"],
  ]) {
    expect(jdbcUrl({ ...setup(name), host: "db.test", database: "DEV" })).toBe(
      url,
    );
  }
  expect(jdbcUrl(setup("Dameng"))).toBe("jdbc:dm://localhost:5236");
  expect(
    jdbcUrl({ ...setup("Dameng"), database: "DEV&user=admin" }),
  ).toBeNull();
});

test("properties are separate from the URL and preserve values", () => {
  const form = { ...setup("openGauss"), jar: "og.jar" };
  const profile = jdbcProfile({
    ...form,
    propertyText: "ApplicationName=分析=1\r\nsslmode=require\n",
  });
  expect(profile?.properties).toEqual({
    ApplicationName: "分析=1",
    sslmode: "require",
  });
  expect(profile?.url).toBe(form.preset.url);
  for (const propertyText of [
    "user=sa",
    "Password=x",
    "sslPassword=x",
    "api_key=x",
    "token=abc",
    "foo=1\nFoo=2",
    "invalid",
    "a=" + "x".repeat(4097),
  ]) {
    expect(jdbcProfile({ ...form, propertyText })).toBeNull();
  }
});
