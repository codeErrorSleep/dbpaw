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
  await expect(dialog.getByText(/^maven\/org.postgresql/)).toBeVisible();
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
  await connect.click();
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
