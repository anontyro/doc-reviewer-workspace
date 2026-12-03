// @vitest-environment jsdom
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, describe, expect, it, vi } from "vitest";
import ImportVersion from "./ImportVersion";
import type { AnnotationView, OpenedDocument, ProjectView } from "../api";
import { fakeBackend } from "../review/fakeBackend";
import Workspace from "./Workspace";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const plan: OpenedDocument = {
  path: "/p/plan.md",
  name: "plan.md",
  document_id: "doc_0123456789abcdef",
  version_id: "ver_0123456789abcdef",
  source_hash: "a".repeat(64),
  source: "# Plan\n\nAlpha beta.\n",
  html: "<h1>Plan</h1><p>Alpha beta.</p>",
};
const project: ProjectView = {
  id: "proj_0123456789abcdef",
  name: "Alpha",
  root_path: "/p",
  documents: [{ document_id: "doc_planmd0000000000", relative_path: "plan.md", name: "plan.md" }],
};
const comment = (id: string, exact: string, text: string): AnnotationView => ({
  annotation: {
    schema_version: "1.0.0",
    id,
    round_id: "rnd_0001",
    action_type: "comment",
    text,
    anchor: {
      exact,
      prefix: "",
      suffix: "",
      heading_path: ["Plan"],
      source_range: { start: 8, end: 19 },
      source_hash: plan.source_hash,
      confidence: "resolved",
    },
    status: "open",
    created_at: "2026-12-03T10:00:00Z",
    updated_at: "2026-12-03T10:00:00Z",
  } as AnnotationView["annotation"],
  current: {
    confidence: "resolved",
    heading_path: ["Plan"],
    source_range: { start: 8, end: 19 },
    candidates: 1,
  },
  stale: false,
});

let root: Root | undefined;
let host: HTMLElement;
let backend: ReturnType<typeof fakeBackend>;

/** A project with plan.md open. With `twoVersions`, one comment was made on version 1 and version 2 was imported. */
async function mount({ twoVersions = false, quick = false } = {}) {
  backend = fakeBackend(plan);
  backend.state.docs = { "plan.md": plan };
  mockIPC(backend.handler);
  if (twoVersions) {
    backend.state.views = [comment("rev_0001", "Alpha beta.", "on the first version")];
    backend.importVersion(plan.document_id, "# Plan\n\nAlpha gamma.\n");
  }
  host = document.createElement("div");
  document.body.appendChild(host);
  root = createRoot(host);
  await act(async () =>
    root!.render(
      quick ? (
        <Workspace onHome={() => {}} quickDoc={plan} />
      ) : (
        <Workspace onHome={() => {}} project={project} />
      ),
    ),
  );
  if (!quick) await click(host.querySelector<HTMLElement>("nav button")!);
}

afterEach(() => {
  act(() => root?.unmount());
  host?.remove();
  clearMocks();
  vi.restoreAllMocks();
});

const click = (el: Element) => act(async () => (el as HTMLElement).click());
/** A button the user can see: not inside anything `hidden`, such as the review panel while History shows. */
const button = (name: string | RegExp) =>
  [...host.querySelectorAll("button")].find(
    (b) =>
      !b.closest("[hidden]") &&
      (typeof name === "string" ? b.textContent === name : name.test(b.textContent ?? "")),
  )!;
const history = () => click(button("History"));
const rows = () =>
  [...host.querySelectorAll('section[aria-label="History"] > ul > li')].map((li) => li.textContent);
const called = (cmd: string) => backend.state.calls.filter((c) => c.cmd === cmd);

describe("History panel", () => {
  it("lists versions newest first with number, origin, date, round and comment count", async () => {
    await mount({ twoVersions: true });
    await history();
    expect(rows()).toEqual([
      "Version 2 · Imported · 2026-12-03 · Round 2 · 0 comments · Current",
      "Version 1 · Added · 2026-12-03 · Round 1 · 1 comment",
    ]);
  });

  it("says when the file on disk differs from the current version", async () => {
    await mount();
    await history();
    expect(host.textContent).not.toContain("differs from the current version");
    backend.state.workingDiffers = true;
    await click(button("Review"));
    await history();
    expect(host.querySelector('[role="status"]')?.textContent).toContain(
      "differs from the current version",
    );
  });

  it("shows an old version's own text and its round's comments, with nothing that writes", async () => {
    await mount({ twoVersions: true });
    await history();
    const opened = called("open_project_document").length;
    await click(button(/^Version 1/));

    const article = host.querySelector('article[aria-label="Version of plan.md"]')!;
    expect(article.textContent).toContain("Alpha beta.");
    expect(host.textContent).toContain("Version 1 of plan.md");
    expect(host.textContent).toContain("Read only");
    // The comment of that round is listed, with its text as typed.
    expect(host.querySelector(".history-comments")?.textContent).toContain("on the first version");

    // No view toggle, no save, no comment menu, no edit or delete.
    for (const name of [
      "Rendered",
      "Source",
      "Save",
      "Comment",
      "Edit",
      "Delete",
      "Export feedback",
    ]) {
      expect(button(name), name).toBeUndefined();
    }
    // Rust's active document did not change and nothing was written.
    expect(called("open_project_document")).toHaveLength(opened);
    for (const cmd of [
      "create_annotation",
      "update_annotation",
      "delete_annotation",
      "save_document",
    ])
      expect(called(cmd), cmd).toHaveLength(0);
    expect(called("read_version")).toHaveLength(1);
  });

  it("shows no comment, edit or save control for a selection made in an old version", async () => {
    await mount({ twoVersions: true });
    await history();
    await click(button(/^Version 1/));
    const article = host.querySelector('article[aria-label="Version of plan.md"] p')!;
    const range = document.createRange();
    range.selectNodeContents(article);
    await act(async () => {
      getSelection()!.removeAllRanges();
      getSelection()!.addRange(range);
      document.dispatchEvent(new Event("selectionchange"));
    });
    expect(host.querySelector('[role="toolbar"]')).toBeNull();
    expect(button("Comment")).toBeUndefined();
  });

  it("copies exactly the snapshot's text, and has no revert", async () => {
    await mount({ twoVersions: true });
    await history();
    const write = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, "clipboard", {
      value: { writeText: write },
      configurable: true,
    });
    await click(button(/^Version 1/));
    await click(button("Copy text"));
    expect(write).toHaveBeenCalledExactlyOnceWith(plan.source);
    expect(host.textContent).toContain("Copied");
    expect(button(/revert|restore/i)).toBeUndefined();
  });

  it("reports a copy that the clipboard refuses", async () => {
    await mount({ twoVersions: true });
    await history();
    Object.defineProperty(navigator, "clipboard", {
      value: { writeText: vi.fn().mockRejectedValue(new Error("denied")) },
      configurable: true,
    });
    await click(button(/^Version 1/));
    await click(button("Copy text"));
    expect(host.textContent).toContain("Could not copy: denied");
  });

  it("goes back to the current text, which was never replaced", async () => {
    await mount({ twoVersions: true });
    await history();
    await click(button(/^Version 1/));
    await click(button("Back to the current text"));
    expect(host.querySelector('article[aria-label^="Version of"]')).toBeNull();
    expect(button("Rendered")).toBeDefined();
    expect(host.querySelector("article h1")?.textContent).toBe("Plan");
  });

  it("drops an answer for the version the user has already moved on from", async () => {
    await mount({ twoVersions: true });
    await history();
    // The first click's answer is held back until the second click has been answered.
    let release!: () => void;
    const gate = new Promise<void>((r) => (release = r));
    let n = 0;
    mockIPC(async (cmd, args) => {
      if (cmd === "read_version" && n++ === 0) {
        const slow = backend.handler(cmd, args);
        await gate;
        return slow;
      }
      return backend.handler(cmd, args);
    });
    await click(button(/^Version 1/));
    await click(button(/^Version 2/));
    await act(async () => release());
    expect(host.textContent).toContain("Version 2 of plan.md");
    expect(host.textContent).not.toContain("Version 1 of plan.md");
  });

  it("hides the old version when another tab or document is chosen", async () => {
    await mount({ twoVersions: true });
    await history();
    await click(button(/^Version 1/));
    await click(host.querySelector("nav button")!); // activates the document again
    expect(host.querySelector('article[aria-label^="Version of"]')).toBeNull();
  });

  it("says there is no history for a Quick Open file and shows no controls", async () => {
    await mount({ quick: true });
    await history();
    expect(host.textContent).toContain("No history");
    expect(host.querySelectorAll('section[aria-label="History"] button')).toHaveLength(0);
    expect(called("list_versions")).toHaveLength(0);
  });

  it("shows the error when the history cannot be read, and no stale list", async () => {
    await mount({ twoVersions: true });
    backend.state.failWith = { kind: "io", message: "index.json is unreadable" };
    await history();
    expect(host.querySelector('[role="alert"]')?.textContent).toContain("index.json is unreadable");
    expect(rows()).toEqual([]);
  });
});

const REVISED = "# Plan\n\nAlpha gamma, revised.\n";

describe("Import as new version", () => {
  const pickFile = (text = REVISED) => (backend.state.importPick = { name: "revised.md", text });
  const dialog = () => host.querySelector('[role="alertdialog"]');

  it("does nothing when the file dialog is cancelled", async () => {
    await mount();
    await history();
    backend.state.importPick = null;
    await click(button("Import as new version"));
    expect(called("pick_import")).toHaveLength(1);
    expect(dialog()).toBeNull();
    expect(called("confirm_import")).toHaveLength(0);
  });

  it("asks first, names the file and the document, and defaults to Cancel", async () => {
    await mount();
    await history();
    pickFile();
    await click(button("Import as new version"));
    expect(dialog()!.textContent).toContain("revised.md");
    expect(dialog()!.textContent).toContain("plan.md");
    expect(dialog()!.textContent).toContain("stays in History");
    expect(dialog()!.textContent).toContain("backed up");
    expect(document.activeElement?.textContent).toBe("Cancel");
    expect(called("confirm_import")).toHaveLength(0);

    await click(button("Cancel"));
    expect(dialog()).toBeNull();
    expect(called("confirm_import")).toHaveLength(0);
  });

  it("imports on the second press, reloads the document and shows the new version and round", async () => {
    await mount();
    backend.state.views = [comment("rev_0001", "Alpha beta.", "first round note")];
    await history();
    pickFile();
    await click(button("Import as new version"));
    const opened = called("open_project_document").length;
    await click(button("Yes, import it"));

    expect(called("confirm_import")).toHaveLength(1);
    expect(called("confirm_import")[0].args).toMatchObject({
      relativePath: "plan.md",
      expectedHash: plan.source_hash,
    });
    expect(called("open_project_document").length).toBe(opened + 1); // the tab reloads
    expect(host.querySelector("article h1, article p")?.textContent).toContain("revised");
    expect(rows()).toEqual([
      "Version 2 · Imported · 2026-12-03 · Round 2 · 0 comments · Current",
      "Version 1 · Added · 2026-12-03 · Round 1 · 1 comment",
    ]);
    // The old version still opens, with the comment made on it.
    await click(button(/^Version 1/));
    expect(host.querySelector(".history-comments")?.textContent).toContain("first round note");
  });

  it("drops the confirmation when a second pick is cancelled, because Rust no longer holds the first", async () => {
    await mount();
    await history();
    pickFile();
    await click(button("Import as new version"));
    expect(dialog()).not.toBeNull();
    backend.state.importPick = null;
    await click(button("Import as new version"));
    expect(dialog()).toBeNull();
  });

  it("says so when the file is the same as the current version, and asks nothing", async () => {
    await mount();
    await history();
    pickFile(plan.source);
    await click(button("Import as new version"));
    expect(host.textContent).toContain("same as the current version");
    expect(dialog()).toBeNull();
    expect(called("confirm_import")).toHaveLength(0);
  });

  it("shows a refused import and leaves the tab and the history as they were", async () => {
    await mount();
    await history();
    const before = rows();
    const opened = called("open_project_document").length;
    pickFile();
    mockIPC((cmd, args) => {
      if (cmd === "confirm_import")
        throw { kind: "conflict", message: "the file changed on disk since it was opened" };
      return backend.handler(cmd, args);
    });
    await click(button("Import as new version"));
    await click(button("Yes, import it"));
    expect(host.querySelector('[role="alert"]')?.textContent).toBe(
      "the file changed on disk since it was opened",
    );
    expect(rows()).toEqual(before);
    expect(called("open_project_document")).toHaveLength(opened);
    expect(host.querySelector("article h1")?.textContent).toBe("Plan");
  });

  it("shows the error for a file that cannot be read, with no confirmation", async () => {
    await mount();
    await history();
    pickFile();
    mockIPC((cmd, args) => {
      if (cmd === "pick_import") throw { kind: "not_utf8", message: "file is not UTF-8 text" };
      return backend.handler(cmd, args);
    });
    await click(button("Import as new version"));
    expect(host.querySelector('[role="alert"]')?.textContent).toBe("file is not UTF-8 text");
    expect(dialog()).toBeNull();
  });

  it("waits for unsaved text to be saved or discarded", async () => {
    mockIPC(() => null);
    host = document.createElement("div");
    document.body.appendChild(host);
    root = createRoot(host);
    await act(async () =>
      root!.render(
        <ImportVersion doc={plan} relativePath="plan.md" dirty={true} onImported={() => {}} />,
      ),
    );
    expect((button("Import as new version") as HTMLButtonElement).disabled).toBe(true);
    expect(host.textContent).toContain("Save or discard your unsaved edits to plan.md first.");
  });
});
