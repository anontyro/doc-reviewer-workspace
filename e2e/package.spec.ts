import { expect, test, type Page } from "@playwright/test";
import { installFakeTauri, selectPhrase, type FakeProject } from "./fakeTauri";

const alpha: FakeProject = {
  project_id: "proj_a",
  name: "Alpha",
  root_path: "/Users/me/Alpha",
  last_opened_at: new Date().toISOString(),
  missing: false,
};

test.beforeEach(async ({ page }) => {
  await installFakeTauri(page, { library: [alpha] });
  await page.goto("/");
  await page.getByRole("button", { name: "Open Alpha" }).click();
  await page
    .getByRole("navigation", { name: "Documents" })
    .getByRole("button", { name: "plan.md" })
    .click();
  await expect(page.locator("article h1")).toHaveText("Plan");
  await selectPhrase(page, "Use the cache");
  await page.keyboard.press("Meta+Shift+M");
  await page.getByLabel("Comment", { exact: true }).fill("plan note");
  await page.keyboard.press("Meta+Enter");
  await expect(page.locator(".comment-text")).toHaveText("plan note");
  await page.getByRole("button", { name: "Export feedback" }).click();
  await page.getByLabel("Whole project").check();
});

const saved = (page: Page) =>
  page.evaluate(() => (window as unknown as { __packages: string[] }).__packages);

test("Save package saves the previewed export and says so", async ({ page }) => {
  const id = (await page.getByLabel("Feedback prompt").inputValue()).match(/Export: (exp_\w+)/)![1];
  await page.getByRole("button", { name: "Save package" }).click();
  await expect(page.getByRole("status").filter({ hasText: "Package saved" })).toBeVisible();
  expect(await saved(page)).toEqual([id]);
});

test("a cancelled save dialog writes nothing and says nothing", async ({ page }) => {
  await page.evaluate(() => ((window as never as { __saveDialog: boolean }).__saveDialog = false));
  await page.getByRole("button", { name: "Save package" }).click();
  await expect(page.getByRole("status").filter({ hasText: "Package saved" })).toHaveCount(0);
  await expect(page.getByRole("alert")).toHaveCount(0);
  expect(await saved(page)).toEqual([]);
});
