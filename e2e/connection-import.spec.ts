import { expect, test, type Page } from "@playwright/test";
import { collectRuntimeErrors } from "./runtime-errors";

async function openImportDialog(page: Page) {
  // Filter out all rows so the right-click targets the tree background.
  const tree = page.getByTestId("connection-tree");
  await page.getByPlaceholder("Find tables...").fill("__no_matching_connection__");
  await expect(tree).toBeEmpty();
  await tree.click({ button: "right" });
  await page.getByRole("button", { name: "Import Connections" }).click();
  await expect(
    page.getByRole("dialog", { name: "Import Database Connections" }),
  ).toBeVisible();
}

test.describe("Connection Import", () => {
  test.beforeEach(async ({ page }) => {
    await page.goto("/");
    await expect(
      page.getByRole("heading", { name: "Connections" }),
    ).toBeVisible();
  });

  test("import dialog shows correct options", async ({ page }) => {
    const runtimeErrors = collectRuntimeErrors(page);

    await openImportDialog(page);

    // Verify Navicat option
    await expect(page.getByText("Navicat")).toBeVisible();
    await expect(page.getByText("Import .ncx files")).toBeVisible();

    // Verify DBeaver option
    await expect(page.getByText("DBeaver")).toBeVisible();
    await expect(page.getByText("Import .json files")).toBeVisible();

    // Verify Cancel button
    await expect(page.getByRole("button", { name: "Cancel" })).toBeVisible();

    // Click Cancel
    await page.getByRole("button", { name: "Cancel" }).click();

    // Verify dialog closes
    await expect(page.getByRole("dialog")).toBeHidden();

    runtimeErrors.assertClean("import dialog shows correct options");
  });

  test("navicat import shows desktop only toast", async ({ page }) => {
    const runtimeErrors = collectRuntimeErrors(page);

    await openImportDialog(page);

    // Click Navicat button
    await page.getByText("Navicat", { exact: true }).click();

    // Verify "Desktop only" toast appears
    await expect(
      page.getByText("SQL import is only available in Tauri desktop mode."),
    ).toBeVisible({ timeout: 5000 });

    runtimeErrors.assertClean("navicat import shows desktop only toast");
  });

  test("dbeaver import shows desktop only toast", async ({ page }) => {
    const runtimeErrors = collectRuntimeErrors(page);

    await openImportDialog(page);

    // Click DBeaver button
    await page.getByText("DBeaver", { exact: true }).click();

    // Verify "Desktop only" toast appears
    await expect(
      page.getByText("SQL import is only available in Tauri desktop mode."),
    ).toBeVisible({ timeout: 5000 });

    runtimeErrors.assertClean("dbeaver import shows desktop only toast");
  });
});
