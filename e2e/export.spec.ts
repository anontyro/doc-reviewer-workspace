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
  // The clipboard is replaced by a list, so the copied text can be compared with the preview.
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
});

const comment = async (page: Page, phrase: string, text: string) => {
  await selectPhrase(page, phrase);
  await page.keyboard.press("Meta+Shift+M");
  await page.getByLabel("Comment", { exact: true }).fill(text);
  await page.keyboard.press("Meta+Enter");
  await expect(page.locator(".comment-text").filter({ hasText: text })).toHaveCount(1);
};

const open = (page: Page, name: string) =>
  page.getByRole("navigation", { name: "Documents" }).getByRole("button", { name }).click();

test("a two-document project exports both, leaves one comment out, and copies what the preview shows", async ({
  page,
}) => {
  await open(page, "plan.md");
  await comment(page, "Use the cache", "plan note");
  await open(page, "notes.md");
  await comment(page, "Second document", "notes note");

  await page.getByRole("button", { name: "Export feedback" }).click();
  const prompt = page.getByLabel("Feedback prompt");
  // The open document only, at first.
  await expect(prompt).toContainText("notes note");
  await expect(prompt).not.toContainText("plan note");

  await page.getByLabel("Whole project").check();
  await expect(prompt).toContainText("plan note");
  await expect(prompt).toContainText("notes note");
  await expect(page.getByText("2 comments in 2 documents")).toBeVisible();
  await expect(page.getByText(/about \d+ tokens \(an estimate\)/)).toBeVisible();

  await page.getByLabel(/Use the cache.*plan note/).uncheck();
  await expect(prompt).not.toContainText("plan note");
  await expect(prompt).toContainText("notes note");

  const shown = await prompt.inputValue();
  await page.getByRole("button", { name: "Copy", exact: true }).click();
  await expect(page.getByRole("status").filter({ hasText: "Copied" })).toBeVisible();
  const copied = await page.evaluate(() => (window as unknown as { __copied: string[] }).__copied);
  expect(copied).toEqual([shown]);
  const recorded = await page.evaluate(
    () => (window as unknown as { __recorded: string[] }).__recorded,
  );
  expect(recorded).toEqual([shown.match(/Export: (exp_\w+)/)![1]]);
});

test("chosen documents asks for a choice, then exports only that document", async ({ page }) => {
  await open(page, "plan.md");
  await comment(page, "Use the cache", "plan note");
  await page.getByRole("button", { name: "Export feedback" }).click();
  await page.getByLabel("Chosen documents").check();
  await expect(page.getByText("Choose at least one document to export.")).toBeVisible();
  await expect(page.getByRole("button", { name: "Copy", exact: true })).toBeDisabled();
  await page.getByLabel("notes.md", { exact: true }).check();
  await expect(page.getByLabel("Feedback prompt")).toContainText("notes.md");
  await expect(page.getByLabel("Feedback prompt")).not.toContainText("plan note");
});

test("a Quick Open file keeps the plain export panel", async ({ page }) => {
  await page.getByRole("button", { name: "Back to projects" }).click();
  await page.getByRole("button", { name: "Quick open" }).click();
  await page.locator("article h1").waitFor();
  await page.getByRole("button", { name: "Export feedback" }).click();
  await expect(page.getByRole("radiogroup", { name: "Export scope" })).toHaveCount(0);
  await expect(page.getByLabel("Feedback prompt")).toBeVisible();
});
