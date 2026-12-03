import { expect, test, type Page } from "@playwright/test";
import { installFakeTauri, type FakeProject } from "./fakeTauri";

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
  await open(page, "plan.md");
  await expect(page.locator("article h1")).toHaveText("Plan");
});

const open = (page: Page, name: string) =>
  page.getByRole("navigation", { name: "Documents" }).getByRole("button", { name }).click();

/** Selects from `from` in the first element to `to` in the last, with a real mouse press and release. */
async function selectAcross(
  page: Page,
  selector: string,
  a: number,
  from: number,
  b: number,
  to: number,
) {
  const box = await page.locator("article").boundingBox();
  await page.mouse.move(box!.x + 5, box!.y + 5);
  await page.mouse.down();
  await page.evaluate(
    ({ selector, a, from, b, to }) => {
      const els = document.querySelectorAll(selector);
      const r = document.createRange();
      r.setStart(els[a].firstChild!, from);
      r.setEnd(els[b].firstChild!, to);
      getSelection()!.removeAllRanges();
      getSelection()!.addRange(r);
    },
    { selector, a, from, b, to },
  );
  await page.mouse.up();
}

const highlighted = (page: Page) =>
  page.evaluate(() => {
    const api = typeof CSS !== "undefined" && "highlights" in CSS ? CSS.highlights : null;
    return api
      ? [...api.values()].flatMap((h) => [...h].map((r) => (r as Range).toString()))
      : null;
  });

test("three bullets become one comment, and all three are highlighted after the document is reloaded", async ({
  page,
}) => {
  await selectAcross(page, "article li", 0, 6, 2, 5);
  await expect(page.getByRole("toolbar")).toBeVisible();
  await page.keyboard.press("Meta+Shift+M");
  await page.getByLabel("Comment", { exact: true }).fill("merge the bullets");
  await page.keyboard.press("Meta+Enter");

  // One comment in the panel, with its first line and how many blocks more it covers.
  await expect(page.locator(".comment-text")).toHaveText(["merge the bullets"]);
  await expect(page.locator(".comment-quote")).toHaveText("bullet");
  await expect(page.locator(".comment-more")).toContainText("2 more blocks");

  // Reload the document: leave it and come back. Rust gives the comment back and the three bullets are painted.
  await open(page, "notes.md");
  await expect(page.locator("article h1")).toHaveText("Notes");
  await open(page, "plan.md");
  await expect(page.locator(".comment-text")).toHaveText(["merge the bullets"]);
  const painted = await highlighted(page);
  // Where the engine has no Custom Highlight API nothing is painted and the panel still works.
  if (painted === null) test.info().annotations.push({ type: "no-highlight-api" });
  else expect(painted).toEqual(["bullet", "Second bullet", "Third"]);

  // Clicking it in the panel selects the whole passage.
  await page.evaluate(() => getSelection()!.removeAllRanges());
  await page.locator(".comment-jump").click();
  const text = await page.evaluate(() => getSelection()!.toString());
  expect(text).toContain("bullet");
  expect(text).toContain("Third");
});

test("a quote that covers a heading and its paragraph is one comment", async ({ page }) => {
  await selectAcross(page, "article h1, article h2, article p", 0, 0, 1, 4);
  await page.keyboard.press("Meta+Shift+M");
  await page.getByLabel("Comment", { exact: true }).fill("heading and text");
  await page.keyboard.press("Meta+Enter");
  await expect(page.locator(".comment-quote")).toHaveText("Plan");
  await expect(page.locator(".comment-more")).toContainText("1 more block");
});
