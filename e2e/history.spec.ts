import { expect, test, type Page } from "@playwright/test";
import { installFakeTauri, selectPhrase, type FakeProject } from "./fakeTauri";

const alpha: FakeProject = {
  project_id: "proj_a",
  name: "Alpha",
  root_path: "/Users/me/Alpha",
  last_opened_at: new Date().toISOString(),
  missing: false,
};

const calls = (page: Page, cmd: string) =>
  page.evaluate(
    (c) => (window as unknown as { __calls: { cmd: string }[] }).__calls.filter((x) => x.cmd === c),
    cmd,
  );

test.beforeEach(async ({ page }) => {
  await installFakeTauri(page, { library: [alpha] });
  await page.goto("/");
  await page.getByRole("button", { name: "Open Alpha" }).click();
  await page
    .getByRole("navigation", { name: "Documents" })
    .getByRole("button", { name: "plan.md" })
    .click();
  await expect(page.locator("article h1")).toHaveText("Plan");
});

const comment = async (page: Page, phrase: string, text: string) => {
  await selectPhrase(page, phrase);
  await page.keyboard.press("Meta+Shift+M");
  await page.getByLabel("Comment", { exact: true }).fill(text);
  await page.keyboard.press("Meta+Enter");
  await expect(page.locator(".comment-text")).toHaveText(text);
};

test("a document added to a project has version 1, and it opens read-only with its comments", async ({
  page,
}) => {
  await comment(page, "Use the cache", "make this clearer");
  await page.getByRole("button", { name: "History", exact: true }).click();

  const row = page.getByRole("button", { name: /^Version 1/ });
  await expect(row).toContainText("Added");
  await expect(row).toContainText("Round 1");
  await expect(row).toContainText("1 comment");
  await expect(row).toContainText("Current");

  const tabsBefore = await page.getByRole("tab").allTextContents();
  const opened = (await calls(page, "open_project_document")).length;
  await row.click();

  const old = page.locator('article[aria-label="Version of plan.md"]');
  await expect(old).toContainText("Use the cache when offline");
  await expect(page.getByText("Read only")).toBeVisible();
  await expect(page.locator(".history-comments")).toContainText("make this clearer");
  // Nothing can be written from here.
  for (const name of ["Rendered", "Source", "Save", "Comment"])
    await expect(page.getByRole("button", { name, exact: true })).toHaveCount(0);
  await expect(page.getByRole("button", { name: /revert|restore/i })).toHaveCount(0);

  // Rust's active document and the tabs are unchanged.
  expect((await calls(page, "open_project_document")).length).toBe(opened);
  expect(await page.getByRole("tab").allTextContents()).toEqual(tabsBefore);
  // The live reader is kept but hidden, so only the old version is on show.
  await expect(page.locator("article:not([aria-label])")).toBeHidden();

  await page.getByRole("button", { name: "Back to the current text" }).click();
  await expect(page.locator("article h1")).toHaveText("Plan");
  await expect(page.getByRole("button", { name: "Rendered" })).toBeVisible();
});

test("after a new version, the old one still shows the comments made on it", async ({ page }) => {
  await comment(page, "Use the cache", "first round note");
  await page.getByRole("button", { name: "History", exact: true }).click();
  await page.evaluate(() =>
    (window as unknown as { __importVersion: (n: string, t: string) => void }).__importVersion(
      "plan.md",
      "Brand new text",
    ),
  );
  // Choosing the document again reloads its history.
  const explorer = page.getByRole("navigation", { name: "Documents" });
  await explorer.getByRole("button", { name: "notes.md" }).click();
  await explorer.getByRole("button", { name: "plan.md" }).click();

  const rows = page.locator('section[aria-label="History"] > ul > li');
  await expect(rows).toHaveCount(2);
  await expect(rows.nth(0)).toContainText("Version 2 · Imported");
  await expect(rows.nth(0)).toContainText("0 comments");
  await expect(rows.nth(1)).toContainText("Version 1 · Added");
  await expect(rows.nth(1)).toContainText("1 comment");

  await rows.nth(1).getByRole("button").click();
  await expect(page.locator(".history-comments")).toContainText("first round note");
  await expect(page.locator('article[aria-label="Version of plan.md"]')).toContainText(
    "Use the cache",
  );
  await rows.nth(0).getByRole("button").click();
  await expect(page.locator('article[aria-label="Version of plan.md"]')).toContainText(
    "Brand new text",
  );
  await expect(page.locator(".history-comments")).toHaveCount(1);
  await expect(page.getByText("No comments in this round.")).toBeVisible();
});

test("a Quick Open file has no history", async ({ page }) => {
  await page.getByRole("button", { name: "Back to projects" }).click();
  await page.getByRole("button", { name: "Quick open" }).click();
  await page.locator("article h1").waitFor();
  await page.getByRole("button", { name: "History", exact: true }).click();
  await expect(page.getByText("No history")).toBeVisible();
  await expect(page.locator('section[aria-label="History"] button')).toHaveCount(0);
});
