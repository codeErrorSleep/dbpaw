import { expect, test } from "@playwright/test";
import { collectRuntimeErrors } from "./runtime-errors";

test("manage a JDBC driver from the connection form", async ({ page }) => {
  const errors = collectRuntimeErrors(page);
  await page.goto("/");
  await page.getByRole("button", { name: "New Connection" }).click();
  await page.getByText("JDBC", { exact: true }).click();
  const manage = page.getByRole("button", { name: "Manage drivers" });
  await manage.click();
  const dialog = page.getByRole("dialog", { name: "JDBC driver manager" });
  await dialog.getByRole("button", { name: "Install JRE 21" }).click();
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
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await expect(page.locator("#jdbc-profile")).toHaveValue("");
  errors.assertClean("JDBC manager");
});
