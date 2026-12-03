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
  await page.addInitScript(() => {
    const copied: string[] = [];
    (window as unknown as { __copied: string[] }).__copied = copied;
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: { writeText: async (t: string) => void copied.push(t) },
    });
  });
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
  await expect(page.locator(".comment-text").filter({ hasText: text })).toHaveCount(1);
};

const pick = (page: Page, name: string, text: string) =>
  page.evaluate(
    ([n, t]) =>
      ((window as never as { __importPick: unknown }).__importPick = { name: n, text: t }),
    [name, text],
  );

test("the two-version cycle: comment, copy the export, import a revision, review again, read version 1", async ({
  page,
}) => {
  await comment(page, "Use the cache", "first round note");

  // Export this document's comments.
  await page.getByRole("button", { name: "Export feedback" }).click();
  const prompt = await page.getByLabel("Feedback prompt").inputValue();
  await page.getByRole("button", { name: "Copy", exact: true }).click();
  await expect(page.getByRole("status").filter({ hasText: "Copied" })).toBeVisible();
  const copied = await page.evaluate(() => (window as unknown as { __copied: string[] }).__copied);
  expect(copied).toEqual([prompt]);
  expect(prompt).toContain("first round note");

  // The LLM's revision comes back.
  await page.getByRole("button", { name: "History", exact: true }).click();
  await pick(page, "revised.md", "Revised plan text");
  await page.getByRole("button", { name: "Import as new version" }).click();
  const dialog = page.getByRole("alertdialog", { name: "Import as new version" });
  await expect(dialog).toContainText("revised.md");
  await expect(dialog.getByRole("button", { name: "Cancel" })).toBeFocused();
  await dialog.getByRole("button", { name: "Yes, import it" }).click();

  // The tab shows the new text and History has version 2 in a new, empty round.
  await expect(page.locator("article p")).toHaveText("Revised plan text");
  const rows = page.locator('section[aria-label="History"] > ul > li');
  await expect(rows).toHaveCount(2);
  await expect(rows.nth(0)).toContainText("Version 2 · Imported");
  await expect(rows.nth(0)).toContainText("Round 2");
  await expect(rows.nth(0)).toContainText("0 comments");
  await expect(rows.nth(1)).toContainText("1 comment");

  // Review again on version 2.
  await page.getByRole("button", { name: "Review", exact: true }).click();
  await expect(page.locator(".comment-text")).toHaveCount(0);
  await comment(page, "Revised plan", "second round note");

  // Version 1 is still there, read only, with the comment made on it.
  await page.getByRole("button", { name: "History", exact: true }).click();
  await rows.nth(1).getByRole("button").click();
  await expect(page.locator('article[aria-label="Version of plan.md"]')).toContainText(
    "Use the cache",
  );
  await expect(page.locator(".history-comments")).toContainText("first round note");
  await expect(page.locator(".history-comments")).not.toContainText("second round note");
});

test("a cancelled file dialog, the same file, and a changed file import nothing", async ({
  page,
}) => {
  await page.getByRole("button", { name: "History", exact: true }).click();
  const rows = page.locator('section[aria-label="History"] > ul > li');
  await expect(rows).toHaveCount(1);

  // Cancelled: no confirmation.
  await page.getByRole("button", { name: "Import as new version" }).click();
  await expect(page.getByRole("alertdialog")).toHaveCount(0);

  // The same bytes as the current version.
  await pick(page, "same.md", "# Plan\n\nThe system must be local-first.\n");
  await page.getByRole("button", { name: "Import as new version" }).click();
  await expect(page.getByText("same as the current version")).toBeVisible();
  await expect(page.getByRole("alertdialog")).toHaveCount(0);

  // The file changed on disk after it was opened: refused, and the tab is as it was.
  await pick(page, "revised.md", "Revised");
  await page.getByRole("button", { name: "Import as new version" }).click();
  await page.evaluate(() => (window as never as { __externalEdit: () => void }).__externalEdit());
  await page.getByRole("alertdialog").getByRole("button", { name: "Yes, import it" }).click();
  await expect(page.getByRole("alert").filter({ hasText: "changed on disk" })).toBeVisible();
  await expect(rows).toHaveCount(1);
  await expect(page.locator("article h1")).toHaveText("Plan");
});
