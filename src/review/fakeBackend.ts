import type { DraftFile } from "../domain/generated/domain.schema";
import type {
  AnnotationView,
  DocStatus,
  LibraryItem,
  OpenedDocument,
  ExportPreview,
  Exclusion,
  ExportScope,
  ProjectView,
  ResolvedAnchor,
  VersionRow,
} from "../api";
import type { DocumentVersion, ReviewRound } from "../domain/generated/domain.schema";

/** One document's versions as the fake keeps them: what the Rust index holds, plus the snapshots and old comments. */
interface FakeVersions {
  versions: DocumentVersion[];
  rounds: ReviewRound[];
  active: string;
  /** The comments of rounds that are no longer open, by round id. */
  history: Record<string, AnnotationView[]>;
  snapshots: Record<string, OpenedDocument>;
}

const T = "2026-12-03T10:00:00Z";

/** What the fake Rust side answers, and every command it was asked. Test support only. */
export function fakeBackend(doc: OpenedDocument) {
  const state = {
    views: [] as AnnotationView[],
    resolve: {
      confidence: "resolved",
      heading_path: ["Title"],
      source_range: { start: 9, end: 19 },
      candidates: 1,
    } as ResolvedAnchor,
    calls: [] as { cmd: string; args: Record<string, unknown> }[],
    /** What `generate_feedback` answers. A function lets a test make it depend on the comments. */
    feedback: (() => "") as () => string,
    /** Commands that reject with this error instead of answering. */
    failWith: null as { kind: string; message: string } | null,
    next: 1,
    /** The recent projects `list_library` answers. */
    library: [] as LibraryItem[],
    /** What a folder or file dialog picks. null means the user cancelled. */
    pick: null as ProjectView | null,
    /** The documents `open_project_document` answers, by relative path. Others answer `doc`. */
    docs: {} as Record<string, OpenedDocument>,
    /** Comments of the documents that are not active. Rust keeps one active document and its comments. */
    parked: {} as Record<string, AnnotationView[]>,
    active: "",
    /** When set, `save_document` rejects with it, as for a file that changed on disk. */
    /** What `check_document` answers. */
    status: { status: "unchanged" } as DocStatus,
    /** The draft `read_draft` answers, and what `save_draft` last stored. */
    draft: null as DraftFile | null,
    saveFails: null as { kind: string; message: string } | null,
    /** The versions of each project document, by document id. Made on first use, like Rust's `ensure`. */
    versions: {} as Record<string, FakeVersions>,
    /** The file on disk differs from the active version. Set by a test. */
    workingDiffers: false,
    /** The ids of the exports `record_export` was asked to record. */
    recorded: [] as string[],
    /** What the save dialog does: true saves a package, false is cancelled. */
    savePackage: true,
    /** The ids of the packages saved. */
    packages: [] as string[],
    /** What the import dialog picks. null means the user cancelled. */
    importPick: null as { name: string; text: string } | null,
    /** The file `pick_import` last returned, until it is confirmed. */
    pending: null as { relativePath: string; hash: string; text: string } | null,
  };

  const every = () => [doc, ...Object.values(state.docs)];
  const docById = (id: string) => every().find((d) => d.document_id === id);
  const activeDoc = () => state.docs[state.active] ?? doc;

  /** Version 1 is made when a document is first added or opened (F4 spec D5). */
  const fileOf = (d: OpenedDocument): FakeVersions => {
    let f = state.versions[d.document_id];
    if (!f) {
      const v: DocumentVersion = {
        schema_version: "1.0.0",
        id: d.version_id,
        document_id: d.document_id,
        version_number: 1,
        content_hash: d.source_hash,
        snapshot_path: `v0001-${d.source_hash.slice(0, 8)}.md`,
        created_at: T,
        origin: "added",
      };
      const r: ReviewRound = {
        schema_version: "1.0.0",
        id: "rnd_0001",
        document_version_id: d.version_id,
        state: "open",
        created_at: T,
      };
      f = state.versions[d.document_id] = {
        versions: [v],
        rounds: [r],
        active: v.id,
        history: {},
        snapshots: { [v.id]: d },
      };
    }
    return f;
  };
  const openRound = (f: FakeVersions) => f.rounds.filter((r) => r.state === "open").at(-1)!;
  const start = (f: FakeVersions, id: string) =>
    f.versions.find((v) => v.id === id)!.version_number;
  const roundOf = (f: FakeVersions, v: DocumentVersion) =>
    f.rounds
      .filter((r) => start(f, r.document_version_id) <= v.version_number)
      .sort((a, b) => start(f, a.document_version_id) - start(f, b.document_version_id))
      .at(-1)!;
  const countIn = (f: FakeVersions, round: string) =>
    round === openRound(f).id ? state.views.length : (f.history[round]?.length ?? 0);

  /**
   * What an import does in Rust: a new version becomes active, the open round is completed with its comments kept,
   * and a new empty round opens. The old comments stay readable through `read_version`.
   */
  const importVersion = (documentId: string, source: string) => {
    const d = docById(documentId)!;
    const f = fileOf(d);
    const n = f.versions.length + 1;
    const hash = String(n).repeat(64).slice(0, 64);
    const id = `ver_${hash.slice(0, 16)}`;
    const open = openRound(f);
    f.history[open.id] = state.views;
    state.views = [];
    open.state = "completed";
    open.completed_at = T;
    f.versions.push({
      schema_version: "1.0.0",
      id,
      document_id: documentId,
      version_number: n,
      content_hash: hash,
      snapshot_path: `v${String(n).padStart(4, "0")}-${hash.slice(0, 8)}.md`,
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
    f.snapshots[id] = { ...d, source, html: `<p>${source}</p>`, version_id: id, source_hash: hash };
  };

  /**
   * What Rust's `preview_export` answers for the project documents in `state.docs`, with the comments each holds.
   * The prompt is simple but depends on every comment, exclusion and document, as the real one does.
   */
  const buildExport = (a: {
    scope: ExportScope;
    documentIds?: string[];
    excluded?: Exclusion[];
  }): ExportPreview => {
    const paths = Object.keys(state.docs);
    const chosen =
      a.scope === "document"
        ? [state.active]
        : a.scope === "project"
          ? paths
          : paths.filter((p) => a.documentIds?.includes(state.docs[p].document_id));
    if (chosen.length === 0) throw { kind: "invalid", message: "choose at least one document" };
    const documents = chosen.map((p) => {
      const d = state.docs[p];
      const own = p === state.active ? state.views : (state.parked[p] ?? []);
      const candidates = own.map((v) => ({
        annotation_id: v.annotation.id,
        quote: v.annotation.anchor.exact,
        text: v.annotation.text,
        included: !a.excluded?.some(
          (x) => x.document_id === d.document_id && x.annotation_id === v.annotation.id,
        ),
      }));
      return {
        document_id: d.document_id,
        name: d.name,
        version_number: 1,
        comments: candidates.filter((c) => c.included).length,
        candidates,
        warnings: [] as string[],
      };
    });
    const body = documents
      .map(
        (d) =>
          `## ${d.name}\n${d.candidates
            .filter((c) => c.included)
            .map((c) => `- ${c.text}`)
            .join("\n")}`,
      )
      .join("\n\n");
    const sum = [...body].reduce((h, c) => (h * 31 + c.charCodeAt(0)) % 0xffffffffff, 7);
    const export_id = `exp_${sum.toString(16).padStart(12, "0")}`;
    const prompt = `# Review Instructions\nExport: ${export_id}\n\n${body}\n`;
    return {
      export_id,
      prompt,
      documents,
      action_count: documents.reduce((n, d) => n + d.comments, 0),
      warnings: [],
      bytes: prompt.length,
      token_estimate: Math.ceil(prompt.length / 4),
    };
  };

  state.feedback = () => `# Review Instructions\n\n${state.views.length} comment(s)\n`;

  const handler = (cmd: string, args?: unknown) => {
    const a = (args ?? {}) as Record<string, string>;
    state.calls.push({ cmd, args: a });
    if (state.failWith && cmd !== "open_markdown") throw state.failWith;
    switch (cmd) {
      case "open_markdown":
        return doc;
      case "list_library":
        return state.library;
      case "create_project":
      case "open_project":
      case "add_document":
        return state.pick;
      case "open_project_at":
      case "rename_project": {
        const item = state.library.find((i) => i.project_id === a.projectId);
        if (!item) throw { kind: "missing", message: "that project is not in the library" };
        if (cmd === "rename_project") item.name = a.name;
        return { id: item.project_id, name: item.name, root_path: item.root_path, documents: [] };
      }
      case "remove_from_library":
        state.library = state.library.filter((i) => i.project_id !== a.projectId);
        return null;
      case "open_project_document": {
        state.parked[state.active] = state.views;
        state.active = a.relativePath;
        state.views = state.parked[a.relativePath] ?? [];
        fileOf(state.docs[a.relativePath] ?? doc);
        return state.docs[a.relativePath] ?? doc;
      }
      case "check_document":
        return state.status;
      case "backup_text":
        return null;
      case "save_draft":
        state.draft = {
          schema_version: "1.0.0",
          document_id: a.documentId,
          base_hash: a.baseHash,
          text: a.text,
          saved_at: "2026-11-20T10:00:00Z",
        };
        return null;
      case "read_draft":
        return state.draft;
      case "clear_draft":
        state.draft = null;
        return null;
      case "save_document": {
        if (state.saveFails) throw state.saveFails;
        const saved = state.docs[state.active] ?? doc;
        return { ...saved, source: a.text, source_hash: "5".repeat(64), html: `<p>${a.text}</p>` };
      }
      case "list_versions": {
        const d = docById(a.documentId);
        if (!d || d.document_id !== activeDoc().document_id)
          throw { kind: "invalid", message: "that document is no longer the active one" };
        const f = fileOf(d);
        return {
          versions: f.versions.map((v): VersionRow => ({
            ...v,
            round_id: roundOf(f, v).id,
            comments: countIn(f, roundOf(f, v).id),
          })),
          rounds: f.rounds,
          active_version_id: f.active,
          working_differs: state.workingDiffers,
        };
      }
      case "read_version": {
        const d = docById(a.documentId);
        const f = d && fileOf(d);
        const v = f?.versions.find((x) => x.id === a.versionId);
        if (!f || !v) throw { kind: "invalid", message: `no version ${a.versionId}` };
        const round = roundOf(f, v);
        return {
          version: v,
          round,
          doc: f.snapshots[v.id] ?? d,
          annotations: round.id === openRound(f).id ? state.views : (f.history[round.id] ?? []),
        };
      }
      case "preview_export":
        return buildExport(a as never);
      case "record_export": {
        const built = buildExport(a as never);
        if (built.export_id !== a.exportId)
          throw { kind: "conflict", message: "the comments changed since the preview" };
        if (!state.recorded.includes(built.export_id)) state.recorded.push(built.export_id);
        return { id: built.export_id, format: "prompt" };
      }
      case "save_package": {
        const built = buildExport(a as never);
        if (built.export_id !== a.exportId)
          throw { kind: "conflict", message: "the comments changed since the preview" };
        if (!state.savePackage) return null;
        state.packages.push(built.export_id);
        return { id: built.export_id, format: "package" };
      }
      case "pick_import": {
        if (!state.importPick) {
          state.pending = null;
          return null;
        }
        const { name, text } = state.importPick;
        const hash = `${text.length}`.padStart(64, "9");
        state.pending = { relativePath: a.relativePath, hash, text };
        return {
          name,
          bytes: text.length,
          hash,
          same_as_active: text === activeDoc().source,
        };
      }
      case "confirm_import": {
        const p = state.pending;
        if (!p || p.relativePath !== a.relativePath || p.hash !== a.candidateHash)
          throw { kind: "invalid", message: "no file is waiting to be imported" };
        const cur = activeDoc();
        if (cur.source_hash !== a.expectedHash)
          throw { kind: "conflict", message: "the file changed on disk since it was opened" };
        importVersion(cur.document_id, p.text);
        state.pending = null;
        const next = fileOf(cur).snapshots[fileOf(cur).active];
        state.docs[state.active] = next;
        return next;
      }
      case "resolve_selection":
        return state.resolve;
      case "list_annotations":
        return state.views;
      case "generate_feedback":
        return state.feedback();
      case "create_annotation": {
        const annotation = {
          schema_version: "1.0.0",
          id: `rev_${String(state.next++).padStart(4, "0")}`,
          round_id: openRound(fileOf(activeDoc())).id,
          action_type: "comment" as const,
          text: a.text,
          anchor: {
            exact: a.selected,
            prefix: a.prefix,
            suffix: a.suffix,
            heading_path: ["Title"],
            source_range: { start: 9, end: 19 },
            source_hash: doc.source_hash,
            confidence: "resolved" as const,
          },
          status: "open" as const,
          created_at: "2026-11-20T10:00:00Z",
          updated_at: "2026-11-20T10:00:00Z",
        };
        state.views = [...state.views, { annotation, current: state.resolve, stale: false }];
        return annotation;
      }
      case "update_annotation":
        state.views = state.views.map((v) =>
          v.annotation.id === a.id ? { ...v, annotation: { ...v.annotation, text: a.text } } : v,
        );
        return state.views.find((v) => v.annotation.id === a.id)?.annotation;
      case "delete_annotation":
        state.views = state.views.filter((v) => v.annotation.id !== a.id);
        return null;
      default:
        throw new Error(`unexpected command ${cmd}`);
    }
  };
  return { state, handler, importVersion };
}
