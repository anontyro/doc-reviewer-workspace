// @vitest-environment jsdom
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, describe, expect, it } from "vitest";
import { listVersions, readVersion, type OpenedDocument, type VersionsView } from "../api";
import { fakeBackend } from "../review/fakeBackend";
import { useVersions } from "./useVersions";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const make = (name: string, id: string): OpenedDocument => ({
  path: `/p/${name}`,
  name,
  document_id: id,
  version_id: "ver_aaaaaaaaaaaaaaaa",
  source_hash: "a".repeat(64),
  source: "# T\n\nAlpha beta.\n",
  html: "<h1>T</h1><p>Alpha beta.</p>",
});
const plan = make("plan.md", "doc_1111111111111111");
const notes = make("notes.md", "doc_2222222222222222");

let root: Root | undefined;
let host: HTMLElement | undefined;
afterEach(() => {
  act(() => root?.unmount());
  host?.remove();
  clearMocks();
});

/** Mounts a component that shows what `useVersions` returns, and hands back a way to read it. */
async function mountHook(initial: OpenedDocument | null) {
  const seen: { view: VersionsView | null; error: string | null; reload: () => void }[] = [];
  function Probe({ doc }: { doc: OpenedDocument | null }) {
    seen.push(useVersions(doc));
    return null;
  }
  host = document.createElement("div");
  root = createRoot(host);
  const render = (doc: OpenedDocument | null) => act(async () => root!.render(<Probe doc={doc} />));
  await render(initial);
  return { render, last: () => seen[seen.length - 1] };
}

function backend() {
  const b = fakeBackend(plan);
  b.state.docs = { "plan.md": plan, "notes.md": notes };
  mockIPC(b.handler);
  return b;
}
const open = (b: ReturnType<typeof backend>, path: string) =>
  b.handler("open_project_document", { relativePath: path });

describe("version commands", () => {
  it("send the document id and version id with the names Rust expects", async () => {
    const b = backend();
    open(b, "plan.md");
    await listVersions(plan.document_id);
    await readVersion(plan.document_id, plan.version_id);
    expect(
      b.state.calls.filter((c) => c.cmd.endsWith("_versions") || c.cmd === "read_version"),
    ).toEqual([
      { cmd: "list_versions", args: { documentId: plan.document_id } },
      { cmd: "read_version", args: { documentId: plan.document_id, versionId: plan.version_id } },
    ]);
  });

  it("make version 1 on first open, and keep old comments readable after an import", async () => {
    const b = backend();
    open(b, "plan.md");
    let v = await listVersions(plan.document_id);
    expect(v.versions.map((x) => [x.version_number, x.origin, x.round_id])).toEqual([
      [1, "added", "rnd_0001"],
    ]);

    await b.handler("create_annotation", {
      selected: "Alpha",
      prefix: "",
      suffix: " beta",
      text: "n",
    });
    expect((await listVersions(plan.document_id)).versions[0].comments).toBe(1);

    b.importVersion(plan.document_id, "# T\n\nAlpha gamma.\n");
    v = await listVersions(plan.document_id);
    expect(v.versions.map((x) => [x.version_number, x.origin, x.round_id, x.comments])).toEqual([
      [1, "added", "rnd_0001", 1],
      [2, "imported", "rnd_0002", 0],
    ]);
    expect(v.rounds.map((r) => r.state)).toEqual(["completed", "open"]);
    expect(v.active_version_id).toBe(v.versions[1].id);
    // The new round starts empty, and the first one is still readable through its version.
    expect(await b.handler("list_annotations")).toEqual([]);
    const old = await readVersion(plan.document_id, v.versions[0].id);
    expect(old.annotations).toHaveLength(1);
    expect(old.round.id).toBe("rnd_0001");
    const now = await readVersion(plan.document_id, v.versions[1].id);
    expect(now.doc.source).toBe("# T\n\nAlpha gamma.\n");
    // A comment made now goes to the new round.
    await b.handler("create_annotation", {
      selected: "gamma",
      prefix: "Alpha ",
      suffix: ".",
      text: "m",
    });
    const created = (await b.handler("list_annotations")) as { annotation: { round_id: string } }[];
    expect(created[0].annotation.round_id).toBe("rnd_0002");
  });

  it("refuse a document that is not the active one and an unknown version", async () => {
    const b = backend();
    open(b, "plan.md");
    await expect(listVersions(notes.document_id)).rejects.toMatchObject({ kind: "invalid" });
    await expect(readVersion(plan.document_id, "ver_0000000000000000")).rejects.toMatchObject({
      kind: "invalid",
    });
  });
});

describe("useVersions", () => {
  it("loads the history of a document, and reload reads it again", async () => {
    const b = backend();
    open(b, "plan.md");
    const h = await mountHook(plan);
    expect(h.last().view?.versions).toHaveLength(1);
    b.importVersion(plan.document_id, "# T\n\nnew\n");
    await act(async () => h.last().reload());
    expect(h.last().view?.versions).toHaveLength(2);
    expect(h.last().error).toBeNull();
  });

  it("reloads when the document object changes, as it does after a save", async () => {
    const b = backend();
    open(b, "plan.md");
    const h = await mountHook(plan);
    b.state.workingDiffers = true;
    await h.render({ ...plan, source_hash: "b".repeat(64) });
    expect(h.last().view?.working_differs).toBe(true);
  });

  it("does nothing for a Quick Open file (null) and asks for no history", async () => {
    const b = backend();
    const h = await mountHook(null);
    expect(h.last().view).toBeNull();
    expect(b.state.calls.some((c) => c.cmd === "list_versions")).toBe(false);
  });

  it("drops the answer for a document the user has already left", async () => {
    const b = backend();
    open(b, "plan.md");
    let release!: () => void;
    const gate = new Promise<void>((r) => (release = r));
    mockIPC(async (cmd, args) => {
      // The answer is worked out while plan.md is active, then delivered late.
      const answer = b.handler(cmd, args);
      if (
        cmd === "list_versions" &&
        (args as { documentId: string }).documentId === plan.document_id
      ) {
        await gate;
      }
      return answer;
    });
    const h = await mountHook(plan);
    open(b, "notes.md");
    await h.render(notes);
    await act(async () => release());
    expect(h.last().view?.versions[0].document_id).toBe(notes.document_id);
  });

  it("clears the list and shows the message when the backend fails", async () => {
    const b = backend();
    open(b, "plan.md");
    const h = await mountHook(plan);
    expect(h.last().view).not.toBeNull();
    b.state.failWith = { kind: "io", message: "the version index is unusable" };
    await act(async () => h.last().reload());
    expect(h.last().view).toBeNull();
    expect(h.last().error).toBe("the version index is unusable");
  });

  it("shows a Quick Open file no history even if an earlier document had one", async () => {
    const b = backend();
    open(b, "plan.md");
    const h = await mountHook(plan);
    expect(h.last().view).not.toBeNull();
    await h.render(null);
    expect(h.last().view).toBeNull();
    expect(h.last().error).toBeNull();
  });
});
