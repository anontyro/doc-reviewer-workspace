import type { Page } from "@playwright/test";

export const HTML = `<h1>Plan</h1>
<p>The system must be local-first.</p>
<p>The system must be local-first.</p>
<h2>Details</h2>
<p>Use the cache when offline. The cache is local.</p>
<p>See <a href="https://example.com/out" id="ext">the docs</a> for more.</p>
<ul><li>First bullet</li><li>Second bullet</li><li>Third bullet</li></ul>`;

/** Replaces the Tauri bridge with a small in-page Rust stand-in. Resolves by counting the quote with its context. */
export interface FakeProject {
  project_id: string;
  name: string;
  root_path: string;
  last_opened_at: string;
  missing: boolean;
}

/** The second document of a fake project. */
export const NOTES_HTML = `<h1>Notes</h1>
<p>Second document text.</p>`;

/**
 * Replaces the Tauri bridge with a small in-page Rust stand-in. Resolves by counting the quote with its context.
 * Like Rust it has one active document, and comments belong to the document they were made on.
 */
export async function installFakeTauri(
  page: Page,
  opts: { failOpen?: boolean; library?: FakeProject[]; pick?: unknown } = {},
) {
  await page.addInitScript(
    ({ html, notes, failOpen, library, pick }) => {
      const pages: Record<string, string> = { "plan.md": html, "notes.md": notes };
      // The text of the blocks, one per line, so a quote that crosses blocks is a quote with newlines in it.
      const textOf = (h: string) =>
        [
          ...new DOMParser()
            .parseFromString(h, "text/html")
            .body.querySelectorAll("li,p,h1,h2,h3,h4,h5,h6"),
        ]
          .map((b) => b.textContent)
          .join("\n");
      type View = { annotation: Record<string, unknown>; current: unknown; stale: boolean };
      const comments: Record<string, View[]> = {};
      let active = "plan.md";
      let next = 1;
      const resolve = (a: { selected: string; prefix: string; suffix: string }) => {
        const n = textOf(pages[active]).split(a.prefix + a.selected + a.suffix).length - 1;
        return {
          confidence: n === 1 ? "resolved" : n === 0 ? "orphaned" : "ambiguous",
          heading_path: ["Plan"],
          source_range: n === 1 ? { start: 0, end: 1 } : null,
          candidates: n,
        };
      };
      // The files as "disk" has them. A save changes the text and hash, and __externalEdit changes the hash only.
      const sources: Record<string, string> = {
        "plan.md": "# Plan\n\nThe system must be local-first.\n",
        "notes.md": "# Notes\n",
      };
      const hashes: Record<string, string> = {};
      const loaded: Record<string, string> = {}; // the hash Rust read last, per document
      const drafts: Record<string, { text: string; base_hash: string }> = {};
      const gone = new Set<string>();
      let saves = 0;
      const hash = (name: string) => hashes[name] ?? "0".repeat(64);
      const docId = (name: string) =>
        `doc_${[...name]
          .reduce((h, c) => (h * 31 + c.charCodeAt(0)) % 0xffffffff, 7)
          .toString(16)
          .padStart(16, "0")}`;
      const opened = (name: string) => (
        (loaded[name] = hash(name)),
        {
          path: `/tmp/${name}`,
          name,
          document_id: docId(name),
          version_id: "ver_0123456789abcdef",
          source_hash: hash(name),
          source: sources[name],
          html: pages[name],
        }
      );
      // Versions, like Rust's index: version 1 is made when a project document is first added or opened.
      type Ver = Record<string, unknown> & { id: string; version_number: number };
      type Rnd = Record<string, unknown> & {
        id: string;
        document_version_id: string;
        state: string;
      };
      const files: Record<
        string,
        {
          versions: Ver[];
          rounds: Rnd[];
          active: string;
          history: Record<string, View[]>;
          snapshots: Record<string, { source: string; html: string }>;
        }
      > = {};
      let quick = false;
      const T = "2026-12-03T10:00:00Z";
      const fileOf = (name: string) =>
        (files[name] ??= {
          versions: [
            {
              schema_version: "1.0.0",
              id: "ver_0123456789abcdef",
              document_id: docId(name),
              version_number: 1,
              content_hash: hash(name),
              snapshot_path: `v0001-${hash(name).slice(0, 8)}.md`,
              created_at: T,
              origin: "added",
            },
          ],
          rounds: [
            {
              schema_version: "1.0.0",
              id: "rnd_0001",
              document_version_id: "ver_0123456789abcdef",
              state: "open",
              created_at: T,
            },
          ],
          active: "ver_0123456789abcdef",
          history: {},
          snapshots: { ver_0123456789abcdef: { source: sources[name], html: pages[name] } },
        });
      const openRound = (name: string) =>
        fileOf(name)
          .rounds.filter((r) => r.state === "open")
          .at(-1)!;
      const numberOf = (name: string, id: string) =>
        fileOf(name).versions.find((v) => v.id === id)!.version_number;
      const roundOf = (name: string, v: Ver) =>
        fileOf(name)
          .rounds.filter((r) => numberOf(name, r.document_version_id) <= v.version_number)
          .sort(
            (a, b) => numberOf(name, a.document_version_id) - numberOf(name, b.document_version_id),
          )
          .at(-1)!;
      const countIn = (name: string, round: string) =>
        round === openRound(name).id
          ? (comments[name] ?? []).length
          : (fileOf(name).history[round]?.length ?? 0);
      const w = window as unknown as Record<string, unknown>;
      // Does what an import does in Rust, for tests: a new version, a completed round and a new empty one.
      w.__importVersion = (name: string, text: string) => {
        const f = fileOf(name);
        const n = f.versions.length + 1;
        const h = String(n).repeat(64).slice(0, 64);
        const id = `ver_${h.slice(0, 16)}`;
        const open = openRound(name);
        f.history[open.id] = comments[name] ?? [];
        comments[name] = [];
        open.state = "completed";
        open.completed_at = T;
        f.versions.push({
          schema_version: "1.0.0",
          id,
          document_id: docId(name),
          version_number: n,
          content_hash: h,
          snapshot_path: `v${String(n).padStart(4, "0")}-${h.slice(0, 8)}.md`,
          created_at: T,
          origin: "imported",
        });
        f.rounds.push({
          schema_version: "1.0.0",
          id: `rnd_${String(f.rounds.length + 1).padStart(4, "0")}`,
          document_version_id: id,
          state: "open",
          created_at: T,
        });
        f.active = id;
        f.snapshots[id] = { source: text, html: `<p>${text}</p>` };
        sources[name] = text;
        pages[name] = `<p>${text}</p>`;
        hashes[name] = h;
      };
      // Every command the app sends, so a test can check what was and was not called.
      const calls: { cmd: string; args: unknown }[] = [];
      w.__calls = calls;
      w.__recorded = [] as string[]; // the ids of the exports recorded
      w.__packages = [] as string[]; // the ids of the packages saved
      w.__saveDialog = true; // false: the save dialog is cancelled
      w.__importPick = null; // { name, text }: the file the import dialog picks
      let pending: { relativePath: string; hash: string; text: string } | null = null;
      w.__externalEdit = () => (hashes[active] = "e".repeat(64));
      w.__deleteFile = () => gone.add(active);
      w.__setDraft = (name: string, text: string, base: string) =>
        (drafts[name] = { text, base_hash: base });
      let items = library as FakeProject[];
      const view = (i: FakeProject) => ({
        id: i.project_id,
        name: i.name,
        root_path: i.root_path,
        documents: [
          { document_id: docId("plan.md"), relative_path: "plan.md", name: "plan.md" },
          { document_id: docId("notes.md"), relative_path: "notes.md", name: "notes.md" },
          {
            document_id: docId(".plan.md.tmp-1"),
            relative_path: ".plan.md.tmp-1",
            name: ".plan.md.tmp-1",
          },
        ],
      });
      w.__TAURI_INTERNALS__ = {
        transformCallback: () => 0,
        invoke: async (cmd: string, args: Record<string, string>) => {
          calls.push({ cmd, args });
          if (cmd === "list_library") return items;
          if (cmd === "create_project" || cmd === "open_project") return pick;
          if (cmd === "open_project_at" || cmd === "rename_project") {
            const item = items.find((i) => i.project_id === args.projectId);
            if (!item || (cmd === "open_project_at" && item.missing))
              throw { kind: "missing", message: "that folder is gone" };
            if (cmd === "rename_project") item.name = args.name;
            return view(item);
          }
          if (cmd === "remove_from_library") {
            items = items.filter((i) => i.project_id !== args.projectId);
            return null;
          }
          if (cmd === "open_markdown") {
            if (failOpen) throw { kind: "not_utf8", message: "not valid UTF-8" };
            active = "plan.md";
            quick = true;
            return opened("plan.md");
          }
          if (cmd === "open_project_document") {
            if (!(args.relativePath in pages)) throw { kind: "invalid", message: "not a document" };
            active = args.relativePath;
            quick = false;
            fileOf(active);
            return opened(active);
          }
          if (cmd === "check_document") {
            if (gone.has(active)) return { status: "missing" };
            return hash(active) === loaded[active]
              ? { status: "unchanged" }
              : { status: "changed", disk_hash: hash(active) };
          }
          if (cmd === "backup_text") return null;
          if (cmd === "save_draft") {
            drafts[active] = { text: args.text, base_hash: args.baseHash };
            return null;
          }
          if (cmd === "read_draft")
            return drafts[active]
              ? {
                  schema_version: "1.0.0",
                  document_id: opened(active).document_id,
                  saved_at: "2026-11-20T10:00:00Z",
                  ...drafts[active],
                }
              : null;
          if (cmd === "clear_draft") {
            delete drafts[active];
            return null;
          }
          if (cmd === "save_document") {
            if (args.expectedHash !== hash(active))
              throw { kind: "conflict", message: "the file changed on disk since it was opened" };
            sources[active] = args.text;
            hashes[active] = String(++saves).padStart(64, "0");
            pages[active] = `<p>${args.text.replace(/</g, "&lt;")}</p>`;
            return opened(active);
          }
          if (cmd === "list_versions" || cmd === "read_version") {
            if (quick || args.documentId !== docId(active))
              throw { kind: "invalid", message: "only the active project document has versions" };
            const f = fileOf(active);
            if (cmd === "list_versions")
              return {
                versions: f.versions.map((v) => ({
                  ...v,
                  round_id: roundOf(active, v).id,
                  comments: countIn(active, roundOf(active, v).id),
                })),
                rounds: f.rounds,
                active_version_id: f.active,
                working_differs:
                  hash(active) !== f.versions.find((v) => v.id === f.active)!.content_hash,
              };
            const v = f.versions.find((x) => x.id === args.versionId);
            if (!v) throw { kind: "invalid", message: `no version ${args.versionId}` };
            const round = roundOf(active, v);
            const snap = f.snapshots[v.id];
            const keep = loaded[active]; // reading a version must not count as reading the file
            const base = opened(active);
            loaded[active] = keep;
            return {
              version: v,
              round,
              doc: {
                ...base,
                ...snap,
                version_id: v.id,
                source_hash: v.content_hash as string,
              },
              annotations:
                round.id === openRound(active).id
                  ? (comments[active] ?? [])
                  : (f.history[round.id] ?? []),
            };
          }
          if (cmd === "preview_export" || cmd === "record_export") {
            const a = args as unknown as {
              scope: string;
              documentIds: string[];
              excluded: { document_id: string; annotation_id: string }[];
              exportId?: string;
            };
            if (quick)
              throw { kind: "invalid", message: "a Quick Open file has no project export" };
            const all = ["plan.md", "notes.md"];
            const names =
              a.scope === "document"
                ? [active]
                : a.scope === "project"
                  ? all
                  : all.filter((n) => a.documentIds.includes(docId(n)));
            if (names.length === 0)
              throw { kind: "invalid", message: "choose at least one document to export" };
            const documents = names.map((n) => {
              const candidates = (comments[n] ?? []).map((v) => ({
                annotation_id: v.annotation.id as string,
                quote: (v.annotation.anchor as { exact: string }).exact,
                text: v.annotation.text as string,
                included: !a.excluded.some(
                  (x) => x.document_id === docId(n) && x.annotation_id === v.annotation.id,
                ),
              }));
              return {
                document_id: docId(n),
                name: n,
                version_number: 1,
                comments: candidates.filter((c) => c.included).length,
                candidates,
                warnings: [] as string[],
              };
            });
            const body = documents
              .map(
                (d) =>
                  `## ${d.name}\n` +
                  d.candidates
                    .filter((c) => c.included)
                    .map((c) => `- ${c.text}`)
                    .join("\n"),
              )
              .join("\n\n");
            const sum = [...body].reduce((h, c) => (h * 31 + c.charCodeAt(0)) % 0xffffffffff, 7);
            const export_id = `exp_${sum.toString(16).padStart(12, "0")}`;
            const prompt = `# Review Instructions\nExport: ${export_id}\n\n${body}\n`;
            if (cmd === "preview_export")
              return {
                export_id,
                prompt,
                documents,
                action_count: documents.reduce((n, d) => n + d.comments, 0),
                warnings: [],
                bytes: prompt.length,
                token_estimate: Math.ceil(prompt.length / 4),
              };
            if (export_id !== a.exportId)
              throw { kind: "conflict", message: "the comments changed since the preview" };
            (w.__recorded as string[]).push(export_id);
            return { id: export_id, format: "prompt" };
          }
          if (cmd === "save_package") {
            const preview = (await (
              w.__TAURI_INTERNALS__ as {
                invoke: (c: string, a: unknown) => Promise<{ export_id: string }>;
              }
            ).invoke("preview_export", args)) as { export_id: string };
            if (preview.export_id !== (args as unknown as { exportId: string }).exportId)
              throw { kind: "conflict", message: "the comments changed since the preview" };
            if (!w.__saveDialog) return null;
            (w.__packages as string[]).push(preview.export_id);
            return { id: preview.export_id, format: "package" };
          }
          if (cmd === "pick_import") {
            const pick = w.__importPick as { name: string; text: string } | null;
            if (!pick) {
              pending = null;
              return null;
            }
            const h = `${pick.text.length}`.padStart(64, "9");
            pending = { relativePath: args.relativePath, hash: h, text: pick.text };
            return {
              name: pick.name,
              bytes: pick.text.length,
              hash: h,
              same_as_active: pick.text === sources[active],
            };
          }
          if (cmd === "confirm_import") {
            if (
              !pending ||
              pending.relativePath !== args.relativePath ||
              pending.hash !== args.candidateHash
            )
              throw { kind: "invalid", message: "no file is waiting to be imported" };
            if (args.expectedHash !== hash(active))
              throw { kind: "conflict", message: "the file changed on disk since it was opened" };
            (w.__importVersion as (n: string, t: string) => void)(active, pending.text);
            pending = null;
            loaded[active] = hash(active);
            return opened(active);
          }
          if (cmd === "resolve_selection") return resolve(args as never);
          if (cmd === "list_annotations") return comments[active] ?? [];
          if (cmd === "generate_feedback")
            return (comments[active] ?? []).map((v) => `- ${v.annotation.text}`).join("\n");
          if (cmd === "create_annotation") {
            const id = `rev_${String(next++).padStart(4, "0")}`;
            const annotation = {
              schema_version: "1.0.0",
              id,
              round_id: quick ? "rnd_0001" : openRound(active).id,
              action_type: "comment",
              text: args.text,
              anchor: {
                exact: args.selected,
                prefix: args.prefix,
                suffix: args.suffix,
                heading_path: ["Plan"],
                source_range: { start: 0, end: 1 },
                source_hash: "0".repeat(64),
                confidence: "resolved",
              },
              status: "open",
              created_at: "2026-11-20T10:00:00Z",
              updated_at: "2026-11-20T10:00:00Z",
            };
            comments[active] = [
              ...(comments[active] ?? []),
              { annotation, current: resolve(args as never), stale: false },
            ];
            return annotation;
          }
          throw new Error(`unexpected command ${cmd}`);
        },
      };
    },
    {
      html: HTML,
      notes: NOTES_HTML,
      failOpen: opts.failOpen ?? false,
      library: opts.library ?? [],
      pick: opts.pick ?? null,
    },
  );
}

/** Selects `phrase` inside the article with a real mouse press and release, so the app sees a real mouseup. */
export async function selectPhrase(page: Page, phrase: string, nth = 0) {
  const box = await page.locator("article").boundingBox();
  await page.mouse.move(box!.x + 5, box!.y + 5);
  await page.mouse.down();
  await page.evaluate(
    ({ phrase, nth }) => {
      const walker = document.createTreeWalker(
        document.querySelector("article")!,
        NodeFilter.SHOW_TEXT,
      );
      let seen = 0;
      for (let n = walker.nextNode(); n; n = walker.nextNode()) {
        const i = n.textContent!.indexOf(phrase);
        if (i >= 0 && seen++ === nth) {
          const r = document.createRange();
          r.setStart(n, i);
          r.setEnd(n, i + phrase.length);
          const s = getSelection()!;
          s.removeAllRanges();
          s.addRange(r);
          return;
        }
      }
      throw new Error(`phrase not found: ${phrase}`);
    },
    { phrase, nth },
  );
  await page.mouse.up();
}

export async function openDoc(page: Page) {
  await page.goto("/");
  await page.getByRole("button", { name: "Quick open" }).click();
  await page.locator("article h1").waitFor();
}
