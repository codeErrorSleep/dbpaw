import { expect, test } from "@playwright/test";
import { collectRuntimeErrors } from "./runtime-errors";

test("manage a JDBC driver from the connection form", async ({ page }) => {
  await page.setViewportSize({ width: 1024, height: 640 });
  const errors = collectRuntimeErrors(page);
  await page.goto("/");
  await page.getByRole("button", { name: "New Connection" }).click();
  await page.getByText("JDBC", { exact: true }).click();
  const manage = page.getByRole("button", { name: "Manage drivers" });
  await manage.click();
  const dialog = page.getByRole("dialog", { name: "JDBC driver manager" });
  await dialog.getByRole("button", { name: "Install JRE 21" }).click();
  await expect(
    dialog.getByRole("progressbar", { name: "Download progress" }),
  ).toHaveAttribute("value", "50");
  await expect(dialog.getByRole("progressbar")).toBeInViewport();
  await expect(dialog.getByText(/DbPaw managed/)).toBeVisible();
  await dialog.getByLabel("Database preset").selectOption("PostgreSQL");
  await expect(dialog.getByLabel("Driver class")).toHaveValue(
    "org.postgresql.Driver",
  );
  await expect(dialog.getByLabel("Maven Central coordinate")).toHaveValue(
    /^org.postgresql:postgresql:/,
  );
  await dialog.getByText("Advanced JDBC properties").click();
  await dialog
    .getByLabel("Driver properties")
    .fill("ApplicationName=reporting\nsslmode=require");
  const save = dialog.getByRole("button", { name: "Download and use" });
  await dialog.getByPlaceholder("h2_dev").fill("../escape");
  await expect(save).toBeDisabled();
  await dialog.getByPlaceholder("h2_dev").fill("pg_dev");
  await dialog.getByLabel("JDBC URL").press("Enter");
  await expect(dialog).toBeVisible();
  await save.click();
  await expect(dialog).toBeHidden();
  await expect(page.locator("#jdbc-profile")).toHaveValue("pg_dev");
  await manage.click();
  await expect(dialog.getByLabel("Saved profiles")).toHaveValue("pg_dev");
  await dialog.getByText(/Advanced JDBC properties/).click();
  await expect(dialog.getByLabel("Driver properties")).toHaveValue(
    "ApplicationName=reporting\nsslmode=require",
  );
  await dialog
    .getByLabel("JDBC URL")
    .fill("jdbc:postgresql://localhost:5432/changed");
  await dialog.getByRole("button", { name: "Save and use" }).click();
  await manage.click();
  await expect(dialog.getByLabel("JDBC URL")).toHaveValue(/changed$/);
  const remove = dialog.getByRole("button", { name: "Delete" });
  await remove.click();
  await expect(dialog.getByText(/Delete this profile/)).toBeVisible();
  await remove.click();
  await expect(dialog.getByLabel("Saved profiles")).toHaveValue("");
  // Removing a profile keeps the versioned JAR available for offline reuse.
  const cache = dialog.getByLabel("Local driver cache");
  await expect(cache).toBeVisible();
  await expect(dialog.getByText("1 JAR · 1.0 MiB")).toBeVisible();
  const coordinate = await cache.locator("option").last().getAttribute("value");
  expect(coordinate).toMatch(/^org.postgresql:postgresql:/);
  await cache.selectOption(coordinate!);
  await expect(dialog.getByLabel("Maven Central coordinate")).toHaveValue(
    coordinate!,
  );
  await dialog.getByRole("button", { name: "Verify and add" }).click();
  await expect(dialog.getByText(/^maven\/org\/postgresql/)).toBeVisible();
  await expect(dialog.getByLabel("Maven Central coordinate")).toHaveValue("");
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await expect(page.locator("#jdbc-profile")).toHaveValue("");
  errors.assertClean("JDBC manager");
});

test("create from JDBC presets, install once and reuse the cached driver", async ({
  page,
}) => {
  const errors = collectRuntimeErrors(page);
  await page.goto("/");
  await page.getByRole("button", { name: "New Connection" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("button", { name: "PostgreSQL · JDBC" }).click();
  await expect(dialog.locator("#jdbc-profile")).toHaveCount(0);
  await dialog.locator("#name").fill("Analytics JDBC");
  await dialog.locator("#jdbc-host").fill("pg.internal");
  await dialog.locator("#jdbc-port").fill("5433");
  await dialog.locator("#jdbc-database").fill("reporting");
  await dialog.locator("#username").fill("reporter");
  await dialog.locator("#password").fill("do-not-copy");
  const url = "jdbc:postgresql://pg.internal:5433/reporting";
  await expect(dialog.locator("output")).toHaveText(url);
  const connect = dialog.getByRole("button", { name: "Connect", exact: true });
  const probe = dialog.getByRole("button", { name: "Test", exact: true });
  await expect(connect).toBeDisabled();
  await expect(probe).toBeDisabled();
  await expect(
    dialog.getByText(/Temurin JRE 21.*org.postgresql/),
  ).toBeVisible();
  await dialog
    .getByRole("button", { name: "Install missing components" })
    .click();
  await expect(
    dialog.getByRole("progressbar", { name: "Download progress" }),
  ).toBeVisible();
  await expect(dialog.getByText("Java and driver ready")).toBeVisible();
  await dialog.locator("#jdbc-port").fill("65536");
  await expect(connect).toBeDisabled();
  await dialog.locator("#jdbc-port").fill("5433");
  await probe.click();
  await expect(
    dialog.getByText("Connection Test Successful", { exact: true }),
  ).toBeVisible();
  await dialog.locator("#jdbc-database").fill("reporting2");
  await expect(
    dialog.getByText("Connection Test Successful", { exact: true }),
  ).toBeHidden();
  // Simulate WebKit throttling the exit animation in a background window.
  await page.addStyleTag({
    content:
      '[data-state="closed"][data-slot^="dialog-"] { animation-play-state: paused !important; }',
  });
  await connect.click();
  await expect(
    page.locator('[data-slot="dialog-content"], [data-slot="dialog-overlay"]'),
  ).toHaveCount(0);
  await expect(dialog).toBeHidden();
  await expect(
    page.getByText("Analytics JDBC", { exact: true }).first(),
  ).toBeVisible();
  await page.getByRole("button", { name: "New Connection" }).click();
  await dialog.getByRole("button", { name: "PostgreSQL · JDBC" }).click();
  await expect(dialog.getByText("Java and driver ready")).toBeVisible();
  await dialog.getByRole("button", { name: "Back to types" }).click();
  await dialog.getByRole("button", { name: "H2 · JDBC" }).click();
  await expect(dialog.locator("#jdbc-host")).toHaveCount(0);
  await expect(dialog.locator("output")).toHaveText("jdbc:h2:mem:dbpaw");
  await expect(dialog.getByText(/com.h2database/)).toBeVisible();
  await expect(dialog.getByText(/Temurin JRE 21/)).toHaveCount(0);
  errors.assertClean("JDBC presets");
});

test("vendor presets use local options and isolate mirror caches", async ({
  page,
}) => {
  const errors = collectRuntimeErrors(page);
  await page.goto("/");
  await page.getByRole("button", { name: "New Connection" }).click();
  const dialog = page.getByRole("dialog");
  for (const [name, url] of [
    ["Dameng", "jdbc:dm://localhost:5236"],
    ["KingbaseES", "jdbc:kingbase8://localhost:54321/test"],
    ["OceanBase", "jdbc:oceanbase://localhost:2881/test"],
    ["openGauss", "jdbc:opengauss://localhost:5432/postgres"],
  ]) {
    await dialog.getByRole("button", { name: name + " · JDBC" }).click();
    await expect(dialog.locator("output")).toHaveText(url);
    if (name !== "openGauss")
      await dialog.getByRole("button", { name: "Back to types" }).click();
  }
  await dialog.locator("#name").fill("Gauss test");
  await dialog.getByText("Advanced JDBC properties").click();
  const field = dialog.getByLabel("Driver properties");
  await field.fill("password=bad");
  await expect(dialog.getByRole("alert")).toContainText("non-sensitive");
  await dialog.getByText(/Maven repository · Maven Central/).click();
  const mirror = dialog.getByLabel("HTTPS repository URL");
  await mirror.fill("http://example.com/");
  const apply = dialog.getByRole("button", { name: "Apply repository" });
  await expect(apply).toBeDisabled();
  await mirror.fill("https://example.com/repository/public");
  await apply.click();
  await expect(
    dialog.getByText(/Maven repository · https:\/\/example.com/),
  ).toBeVisible();
  await dialog
    .getByRole("button", { name: "Install missing components" })
    .click();
  await expect(dialog.getByText("Java and driver ready")).toBeVisible();
  const probe = dialog.getByRole("button", { name: "Test", exact: true });
  await expect(probe).toBeDisabled();
  await field.fill("ApplicationName=Analysis\nsslmode=require");
  await expect(probe).toBeEnabled();
  await dialog.getByText(/Maven repository · https:\/\/example.com/).click();
  await dialog.getByRole("button", { name: "Restore Maven Central" }).click();
  await expect(dialog.getByText(/org.opengauss:opengauss-jdbc/)).toBeVisible();
  await expect(probe).toBeDisabled();
  errors.assertClean("vendor presets");
});

test("upgrade, roll back and uninstall only an unused JDBC version", async ({
  page,
}) => {
  const errors = collectRuntimeErrors(page);
  await page.goto("/");
  await page.getByRole("button", { name: "New Connection" }).click();
  await page.getByText("JDBC", { exact: true }).click();
  const manage = page.getByRole("button", { name: "Manage drivers" });
  const dialog = page.getByRole("dialog", { name: "JDBC driver manager" });
  await manage.click();
  await dialog.getByRole("button", { name: "Install JRE 21" }).click();
  await dialog.getByPlaceholder("h2_dev").fill("version_test");
  const maven = dialog.getByLabel("Maven Central coordinate");
  await page.addStyleTag({
    content: '[data-state="closed"][data-slot^="dialog-"] { animation-play-state: paused !important; }',
  });
  await maven.fill("com.h2database:h2:2.2.224");
  const save = dialog.getByRole("button", { name: "Download and use" });
  await save.click();
  await expect(dialog).toBeHidden();
  await manage.click();
  const version = dialog.getByLabel("Change driver version");
  await expect(version).toHaveAttribute("placeholder", "2.2.224");
  await version.fill(" ");
  await expect(maven).toHaveValue("");
  await version.fill("2.3.232");
  await expect(maven).toHaveValue("com.h2database:h2:2.3.232");
  await save.click();
  await expect(dialog).toBeHidden();
  await manage.click();
  await expect(version).toHaveAttribute("placeholder", "2.3.232");
  await expect(dialog.getByText(/h2-2.2.224.jar/)).toHaveCount(0);
  const cache = dialog.getByLabel("Local driver cache");
  await cache.selectOption("com.h2database:h2:2.2.224");
  await dialog.getByRole("button", { name: "Verify and use" }).click();
  await expect(dialog).toBeHidden();
  await manage.click();
  await expect(version).toHaveAttribute("placeholder", "2.2.224");
  await cache.selectOption("com.h2database:h2:2.2.224");
  const uninstall = dialog.getByRole("button", { name: "Uninstall version" });
  await expect(uninstall).toHaveCount(0);
  await expect(dialog.getByText(/used by a saved profile/)).toBeVisible();
  await cache.selectOption("com.h2database:h2:2.3.232");
  await uninstall.click();
  await expect(
    dialog.getByText(/Remove com.h2database:h2:2.3.232/),
  ).toBeVisible();
  await dialog.getByRole("button", { name: "Confirm uninstall" }).click();
  await expect(cache.locator("option")).toHaveCount(2);
  await expect(version).toHaveAttribute("placeholder", "2.2.224");
  errors.assertClean("JDBC version management");
});

test("disconnect JDBC explicitly and reconnect without deleting the profile", async ({
  page,
}) => {
  const errors = collectRuntimeErrors(page);
  await page.goto("/");
  await page.getByRole("button", { name: "New Connection" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("button", { name: "H2 · JDBC" }).click();
  await dialog.locator("#name").fill("H2 session");
  await dialog
    .getByRole("button", { name: "Install missing components" })
    .click();
  await dialog.getByRole("button", { name: "Connect", exact: true }).click();
  await expect(dialog).toHaveCount(0);
  const connection = page.getByText("H2 session", { exact: true }).first();
  await connection.dblclick();
  const catalog = page.getByText("testdb", { exact: true }).first();
  await expect(catalog).toBeVisible();
  await connection.click({ button: "right" });
  await page.getByRole("button", { name: "Disconnect JDBC" }).click();
  const confirm = page.getByRole("alertdialog");
  await expect(confirm).toContainText("in-memory data");
  await confirm.getByRole("button", { name: "Disconnect JDBC" }).click();
  await expect(catalog).toBeHidden();
  await connection.dblclick();
  await expect(catalog).toBeVisible();
  errors.assertClean("JDBC disconnect");
});

test("JDBC editor controls share a session and confirm transaction changes", async ({ page }) => {
  const errors = collectRuntimeErrors(page);
  await page.goto("/");
  await page.getByRole("button", { name: "New Connection" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("button", { name: "H2 · JDBC" }).click();
  await dialog.locator("#name").fill("H2 editor");
  await dialog.getByRole("button", { name: "Install missing components" }).click();
  await dialog.getByRole("button", { name: "Connect", exact: true }).click();
  await expect(dialog).toHaveCount(0);
  const connection = page.getByText("H2 editor", { exact: true }).first();
  const button = (name:string) => page.getByRole("button", { name, exact:true });
  await connection.click({button:"right"});
  await button("New Query").click();
  await button("Connect").click();
  await expect(page.getByText("JDBC · Connected")).toBeVisible();
  const timeout = page.getByRole("spinbutton", {name:"Query timeout (s)"});
  await timeout.fill("111");
  await expect(button("Apply")).toBeDisabled();
  await timeout.fill("5");
  await button("Apply").click();
  await expect(button("Apply")).toBeDisabled();
  await button("Switch to manual commit").click();
  await expect(button("Commit")).toBeVisible();
  await connection.click({button:"right"});
  await button("New Query").click();
  await expect(timeout).toHaveValue("5");
  await button("Commit").click();
  const confirm=page.getByRole("alertdialog");
  await confirm.getByRole("button",{name:"Cancel"}).click();
  for (const name of ["Commit","Roll back","Roll back and restore auto-commit"]) {
    await button(name).click();
    await expect(confirm).toContainText("every tab");
    await confirm.getByRole("button",{name:"Confirm"}).click();
    await expect(confirm).toBeHidden();
  }
  await expect(button("Switch to manual commit")).toBeEnabled();
  await button("Switch to manual commit").click();
  await expect(button("Commit")).toBeEnabled();
  await page.locator(".cm-content").first().click();
  await page.keyboard.insertText("UPDATE users SET username = 'archived' /* dbpaw-test:affected=3 */");
  await page.getByRole("button", { name: /Run SQL/ }).click();
  await confirm.getByRole("button", { name: "Execute anyway" }).click();
  await expect(page.getByText(/Affected 3 row/)).toBeVisible();
  const pending = page.getByText(/· Uncommitted/);
  await expect(pending).toBeVisible();
  await connection.click({button:"right"});
  await button("Disconnect JDBC").click();
  await expect(confirm).toContainText("uncommitted work");
  await confirm.getByRole("button",{name:"Cancel"}).click();
  await expect(pending).toBeVisible();
  await connection.click({button:"right"});
  await button("Disconnect JDBC").click();
  await confirm.getByRole("button",{name:"Roll back and disconnect"}).click();
  await expect(pending).toBeHidden();
  await button("Connect").click();
  await expect(timeout).toHaveValue("5");
  await expect(button("Switch to manual commit")).toBeEnabled();
  errors.assertClean("JDBC editor session");
});
