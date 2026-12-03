// @vitest-environment jsdom
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { AnnotationView, OpenedDocument } from "../api";
import Reader from "../reader/Reader";
import { fakeBackend } from "./fakeBackend";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const doc: OpenedDocument = {
  path: "/tmp/a.md",
  name: "a.md",
  document_id: "doc_0123456789abcdef",
  version_id: "ver_0123456789abcdef",
  source_hash: "0".repeat(64),
  source: "",
  html: "<h1>Title</h1><p>Alpha beta gamma.</p>",
};

let root: Root | undefined;
let host: HTMLElement;
let backend: ReturnType<typeof fakeBackend>;
let copied: string[];

async function mount() {
  backend = fakeBackend(doc);
  copied = [];
  Object.defineProperty(navigator, "clipboard", {
    configurable: true,
    value: { writeText: async (t: string) => void copied.push(t) },
  });
  mockIPC(backend.handler);
  host = document.createElement("div");
  document.body.appendChild(host);
  root = createRoot(host);
  await act(async () => root!.render(<Reader doc={doc} />));
}

afterEach(() => {
  window.getSelection()?.removeAllRanges();
  act(() => root?.unmount());
  host?.remove();
  clearMocks();
});

const panel = () => host.querySelector(".export-panel")!;
const shown = () => (panel().querySelector("textarea") as HTMLTextAreaElement | null)?.value;
const click = (label: string) =>
  act(async () => {
    [...panel().querySelectorAll("button")].find((b) => b.textContent!.startsWith(label))!.click();
  });

describe("export panel", () => {
  it("is closed until asked for, and then shows the prompt Rust generates", async () => {
    await mount();
    expect(panel().querySelector("textarea")).toBeNull();
    await click("Export feedback");
    expect(shown()).toBe("# Review Instructions\n\n0 comment(s)\n");
  });

  it("copies exactly the text it shows, byte for byte", async () => {
    await mount();
    const awkward = "# Review\n\n````\n  spaces and `ticks` é😀\t\n````\n\n";
    backend.state.feedback = () => awkward;
    await click("Export feedback");
    expect(shown()).toBe(awkward);
    await click("Copy");
    expect(copied).toEqual([awkward]);
  });

  it("refreshes while open when a comment is added", async () => {
    await mount();
    await click("Export feedback");
    expect(shown()).toContain("0 comment(s)");

    const text = host.querySelector("article p")!.firstChild!;
    const range = document.createRange();
    range.setStart(text, 6);
    range.setEnd(text, 10);
    window.getSelection()!.removeAllRanges();
    window.getSelection()!.addRange(range);
    await act(async () => {
      host.querySelector("article")!.dispatchEvent(new MouseEvent("mouseup", { bubbles: true }));
    });
    await act(async () => {
      document.dispatchEvent(
        new KeyboardEvent("keydown", { key: "m", metaKey: true, shiftKey: true, bubbles: true }),
      );
    });
    const box = host.querySelector(".composer textarea") as HTMLTextAreaElement;
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")!.set!.call(
        box,
        "a comment",
      );
      box.dispatchEvent(new Event("input", { bubbles: true }));
    });
    await act(async () => {
      box.dispatchEvent(
        new KeyboardEvent("keydown", { key: "Enter", metaKey: true, bubbles: true }),
      );
    });

    expect(shown()).toContain("1 comment(s)");
  });

  it("shows the error and disables Copy when no prompt can be generated", async () => {
    await mount();
    backend.state.failWith = { kind: "no_document", message: "no document is open" };
    await click("Export feedback");
    expect(panel().querySelector("[role=alert]")?.textContent).toBe("no document is open");
    expect((panel().querySelectorAll("button")[1] as HTMLButtonElement).disabled).toBe(true);
    await click("Copy");
    expect(copied).toEqual([]);
  });

  it("says so when the clipboard refuses", async () => {
    await mount();
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: {
        writeText: async () => {
          throw new Error("denied");
        },
      },
    });
    await click("Export feedback");
    await click("Copy");
    expect(panel().querySelector("[role=alert]")?.textContent).toContain("denied");
    expect(panel().querySelector("[role=status]")).toBeNull();
  });
});

const two: OpenedDocument = {
  ...doc,
  path: "/p/b.md",
  name: "b.md",
  document_id: "doc_bbbbbbbbbbbbbbbb",
  html: "<h1>B</h1><p>Beta.</p>",
};
const one: OpenedDocument = { ...doc, document_id: "doc_aaaaaaaaaaaaaaaa" };
const project = {
  documents: [
    { document_id: one.document_id, relative_path: "a.md", name: "a.md" },
    { document_id: two.document_id, relative_path: "b.md", name: "b.md" },
  ],
  active: "a.md",
};
const note = (id: string, quote: string, text: string): AnnotationView =>
  ({
    annotation: { id, text, anchor: { exact: quote, prefix: "", suffix: "" } },
    current: { confidence: "resolved", candidates: 1 },
    stale: false,
  }) as unknown as AnnotationView;

const called = (cmd: string) => backend.state.calls.filter((c) => c.cmd === cmd);
const lastPreview = () => called("preview_export").at(-1)!.args as Record<string, unknown>;
const tick = (label: string | RegExp) =>
  act(async () => {
    const box = [...panel().querySelectorAll("label")]
      .find((l) =>
        typeof label === "string" ? l.textContent!.includes(label) : label.test(l.textContent!),
      )!
      .querySelector("input")!;
    box.click();
  });

/** a.md is open with one comment, b.md holds another, as in a project. */
async function mountProject(
  wrap?: (h: ReturnType<typeof fakeBackend>["handler"]) => (c: string, a?: unknown) => unknown,
) {
  backend = fakeBackend(one);
  backend.state.docs = { "a.md": one, "b.md": two };
  backend.state.active = "a.md";
  backend.state.views = [note("rev_0001", "Alpha", "fix alpha")];
  backend.state.parked = { "b.md": [note("rev_0001", "Beta", "fix beta")] };
  copied = [];
  Object.defineProperty(navigator, "clipboard", {
    configurable: true,
    value: { writeText: async (t: string) => void copied.push(t) },
  });
  mockIPC(wrap ? wrap(backend.handler) : backend.handler);
  host = document.createElement("div");
  document.body.appendChild(host);
  root = createRoot(host);
  await act(async () => root!.render(<Reader doc={one} exportProject={project} />));
  await click("Export feedback");
}

describe("export panel in a project", () => {
  it("previews this document by default, with its size and a labelled token estimate", async () => {
    await mountProject();
    expect(lastPreview()).toMatchObject({ scope: "document", documentIds: [], excluded: [] });
    expect(shown()).toContain("fix alpha");
    expect(shown()).not.toContain("fix beta");
    expect(panel().textContent).toMatch(
      /1 comment in 1 document · \d+ bytes · about \d+ tokens \(an estimate\)/,
    );
  });

  it("has no scope choice for a Quick Open file", async () => {
    await mount();
    await click("Export feedback");
    expect(panel().querySelector('[role="radiogroup"]')).toBeNull();
    expect(called("preview_export")).toHaveLength(0);
  });

  it("previews chosen documents only, and asks for a choice before anything is previewed", async () => {
    await mountProject();
    await tick("Chosen documents");
    expect(panel().textContent).toContain("Choose at least one document");
    expect(shown()).toBe("");
    const before = called("preview_export").length;
    expect((panel().querySelectorAll("button")[1] as HTMLButtonElement).disabled).toBe(true);

    await tick("b.md");
    expect(called("preview_export").length).toBe(before + 1);
    expect(lastPreview()).toMatchObject({ scope: "selected", documentIds: [two.document_id] });
    expect(shown()).toContain("fix beta");
    expect(shown()).not.toContain("fix alpha");
  });

  it("previews the whole project, comments of documents that are not open included", async () => {
    await mountProject();
    await tick("Whole project");
    expect(lastPreview()).toMatchObject({ scope: "project" });
    expect(shown()).toContain("fix alpha");
    expect(shown()).toContain("fix beta");
    expect(panel().textContent).toContain("2 comments in 2 documents");
  });

  it("leaves a comment out when unticked, names its document, and puts it back when ticked", async () => {
    await mountProject();
    await tick("Whole project");
    await tick("fix beta");
    // Both comments are rev_0001, so the document is part of what is left out.
    expect(lastPreview().excluded).toEqual([
      { document_id: two.document_id, annotation_id: "rev_0001" },
    ]);
    expect(shown()).toContain("fix alpha");
    expect(shown()).not.toContain("fix beta");
    // Still listed, so it can be ticked again.
    expect(panel().textContent).toContain("fix beta");
    await tick("fix beta");
    expect(lastPreview().excluded).toEqual([]);
    expect(shown()).toContain("fix beta");
  });

  it("shows every warning the preview carries", async () => {
    await mountProject((h) => (cmd, args) => {
      const r = h(cmd, args) as { warnings?: string[] };
      return cmd === "preview_export"
        ? { ...r, warnings: ["a.md: rev_0001: this quote matches 2 places in the document"] }
        : r;
    });
    expect(panel().querySelector('[aria-label="Warnings"]')?.textContent).toContain(
      "matches 2 places",
    );
  });

  it("copies exactly the previewed prompt, then records that export", async () => {
    await mountProject();
    await tick("Whole project");
    const prompt = shown()!;
    await click("Copy");
    expect(copied).toEqual([prompt]);
    expect(called("record_export")).toHaveLength(1);
    expect(called("record_export")[0].args).toMatchObject({
      scope: "project",
      exportId: prompt.match(/Export: (exp_\w+)/)![1],
    });
    expect(backend.state.recorded).toHaveLength(1);
    expect(panel().textContent).toContain("Copied");
  });

  it("does not record when the clipboard refuses, and says why", async () => {
    await mountProject();
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: { writeText: vi.fn().mockRejectedValue(new Error("denied")) },
    });
    await click("Copy");
    expect(panel().querySelector("[role=alert]")?.textContent).toContain("denied");
    expect(called("record_export")).toHaveLength(0);
  });

  it("keeps the copy but reports a record that failed", async () => {
    await mountProject((h) => (cmd, args) => {
      if (cmd === "record_export") throw { kind: "io", message: "disk full" };
      return h(cmd, args);
    });
    await click("Copy");
    expect(copied).toHaveLength(1);
    expect(panel().querySelector("[role=alert]")?.textContent).toBe(
      "Copied, but the export could not be recorded: disk full",
    );
  });

  it("drops a slow answer for a scope the user has already left", async () => {
    let release!: () => void;
    const gate = new Promise<void>((r) => (release = r));
    let n = 0;
    await mountProject((h) => (cmd, args) => {
      if (cmd !== "preview_export") return h(cmd, args);
      const answer = h(cmd, args);
      return n++ === 0 ? gate.then(() => answer) : answer;
    });
    // The first preview (this document) is still on its way when the scope changes.
    await tick("Whole project");
    await act(async () => release());
    expect(shown()).toContain("fix beta");
  });

  it("shows the error when a preview fails, with no stale prompt", async () => {
    await mountProject();
    backend.state.failWith = { kind: "invalid", message: "choose at least one document" };
    await tick("Whole project");
    expect(panel().querySelector("[role=alert]")?.textContent).toBe("choose at least one document");
    expect(shown()).toBe("");
  });

  it("saves a package of exactly the previewed export, and says so", async () => {
    await mountProject();
    await tick("Whole project");
    const id = shown()!.match(/Export: (exp_\w+)/)![1];
    await click("Save package");
    expect(called("save_package")[0].args).toMatchObject({ scope: "project", exportId: id });
    expect(backend.state.packages).toEqual([id]);
    expect(panel().textContent).toContain("Package saved");
  });

  it("says nothing when the save dialog is cancelled", async () => {
    await mountProject();
    backend.state.savePackage = false;
    await click("Save package");
    expect(called("save_package")).toHaveLength(1);
    expect(panel().textContent).not.toContain("Package saved");
    expect(panel().querySelector("[role=alert]")).toBeNull();
  });

  it("shows why a package could not be saved", async () => {
    await mountProject((h) => (cmd, args) => {
      if (cmd === "save_package") throw { kind: "io", message: "the package failed its check" };
      return h(cmd, args);
    });
    await click("Save package");
    expect(panel().querySelector("[role=alert]")?.textContent).toBe(
      "Could not save the package: the package failed its check",
    );
    expect(panel().textContent).not.toContain("Package saved");
  });

  it("has no Save package for a Quick Open file", async () => {
    await mount();
    await click("Export feedback");
    expect(panel().textContent).not.toContain("Save package");
  });
});
