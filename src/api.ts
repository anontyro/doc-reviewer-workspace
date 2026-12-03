import { invoke } from "@tauri-apps/api/core";
import type {
  Annotation,
  DocumentVersion,
  DraftFile,
  ExportSnapshot,
  ReviewRound,
} from "./domain/generated/domain.schema";

// shortcut: these shapes mirror the Rust structs by hand. Generate them from Rust if they drift.
export interface OpenedDocument {
  path: string;
  name: string;
  document_id: string;
  version_id: string;
  source_hash: string;
  source: string;
  html: string;
}

export interface ResolvedAnchor {
  confidence: "resolved" | "ambiguous" | "orphaned";
  heading_path: string[] | null;
  /** UTF-8 byte offsets, half-open (FoundationSpike decision 0005). */
  source_range: { start: number; end: number } | null;
  candidates: number;
}

/** Every `ErrorKind` Rust can return. A test compares this list with the Rust enum (F3 spec D10). */
export const ERROR_KINDS = [
  "no_document",
  "not_utf8",
  "too_large",
  "io",
  "invalid",
  "exists",
  "not_project",
  "missing",
  "conflict",
] as const;
export type ErrorKind = (typeof ERROR_KINDS)[number];

/** What every Rust command rejects with (F2 spec D5). */
export class CommandError extends Error {
  constructor(
    readonly kind: ErrorKind | "unknown",
    message: string,
  ) {
    super(message);
  }
}

/** The text of anything that was thrown. */
export const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

function toError(e: unknown): CommandError {
  if (typeof e === "object" && e !== null && "kind" in e && "message" in e) {
    const { kind, message } = e as { kind: ErrorKind; message: string };
    return new CommandError(kind, message);
  }
  return new CommandError("unknown", String(e));
}

async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (e) {
    throw toError(e);
  }
}

/** A project and its documents (F3 spec D5). */
export interface ProjectView {
  id: string;
  name: string;
  root_path: string;
  documents: { document_id: string; relative_path: string; name: string }[];
}

/** One project in the library. `missing` means its folder is not where it was (F3 spec D4). */
export interface LibraryItem {
  project_id: string;
  name: string;
  root_path: string;
  last_opened_at: string;
  missing: boolean;
}

// Tauri turns a Rust argument `project_id` into `projectId` on the JS side, so arguments below are camelCase.

/** Shows a folder dialog and makes a project there. Resolves to null when the user cancels. */
export const createProject = (name: string) => call<ProjectView | null>("create_project", { name });
/** Shows a folder dialog and opens the project in it. Resolves to null when the user cancels. */
export const openProject = () => call<ProjectView | null>("open_project");
export const openProjectAt = (projectId: string) =>
  call<ProjectView>("open_project_at", { projectId });
export const listLibrary = () => call<LibraryItem[]>("list_library");
export const renameProject = (projectId: string, name: string) =>
  call<ProjectView>("rename_project", { projectId, name });
/** Forgets the project in the library. Nothing on disk is deleted (F3 spec D8). */
export const removeFromLibrary = (projectId: string) =>
  call<null>("remove_from_library", { projectId });
/** Shows a file dialog and copies a Markdown file into the open project. Resolves to null when cancelled. */
export const addDocument = () => call<ProjectView | null>("add_document");
/** Reads the file fresh from disk and makes it the active document (F3 spec D14). */
export const openProjectDocument = (relativePath: string) =>
  call<OpenedDocument>("open_project_document", { relativePath });
/** Saves text over the active file, or rejects with `conflict` if the file changed since `expectedHash` (F3 spec D21). */
export const saveDocument = (text: string, expectedHash: string) =>
  call<OpenedDocument>("save_document", { text, expectedHash });

/** What is on disk compared with what the app read (F3 spec D24). */
export type DocStatus =
  { status: "unchanged" } | { status: "changed"; disk_hash: string } | { status: "missing" };

export const checkDocument = () => call<DocStatus>("check_document");
/** Keeps the user's unsaved text as a backup, before they load the disk version (F3 spec D25). */
export const backupText = (text: string) => call<null>("backup_text", { text });
// Draft calls name the document they are for. Rust has one active document, so a call that arrives after the user
// switched tabs is refused instead of touching the other document's draft.
export const saveDraft = (documentId: string, text: string, baseHash: string) =>
  call<null>("save_draft", { documentId, text, baseHash });
export const readDraft = (documentId: string) =>
  call<DraftFile | null>("read_draft", { documentId });
export const clearDraft = (documentId: string) => call<null>("clear_draft", { documentId });

/** Shows the native dialog. Resolves to null when the user cancels. */
export const openMarkdown = () => call<OpenedDocument | null>("open_markdown");

export const resolveSelection = (selected: string, prefix: string, suffix: string) =>
  call<ResolvedAnchor>("resolve_selection", { selected, prefix, suffix });

/** A saved comment and how it stands against the open text now (F2 spec D20). */
export interface AnnotationView {
  annotation: Annotation;
  /** A fresh resolution of the stored quote. Nothing is saved from it. */
  current: ResolvedAnchor;
  /** The comment was made on a different version of the file. */
  stale: boolean;
}

export const createAnnotation = (
  c: { selected: string; prefix: string; suffix: string },
  text: string,
) => call<Annotation>("create_annotation", { ...c, text });
export const listAnnotations = () => call<AnnotationView[]>("list_annotations");
export const updateAnnotation = (id: string, text: string) =>
  call<Annotation>("update_annotation", { id, text });
export const deleteAnnotation = (id: string) => call<null>("delete_annotation", { id });

/** One version in the history list: the stored version, the round it belongs to and that round's comment count. */
export type VersionRow = DocumentVersion & { round_id: string; comments: number };

/** The history of the active project document (F4 spec D7). */
export interface VersionsView {
  versions: VersionRow[];
  rounds: ReviewRound[];
  active_version_id: string;
  /** The file on disk is not the active version's bytes. */
  working_differs: boolean;
}

/** An older version for reading only: its text, and its round's comments resolved against that text. */
export interface VersionView {
  version: DocumentVersion;
  round: ReviewRound;
  doc: OpenedDocument;
  annotations: AnnotationView[];
}

/** Project documents only. Fails `invalid` for a Quick Open file or a document that is not the active one. */
export const listVersions = (documentId: string) =>
  call<VersionsView>("list_versions", { documentId });
export const readVersion = (documentId: string, versionId: string) =>
  call<VersionView>("read_version", { documentId, versionId });

export type ExportScope = "document" | "selected" | "project";

/** A comment the user left out of this export only. Ids repeat between documents, so the document is named. */
export interface Exclusion {
  document_id: string;
  annotation_id: string;
}

/** An open comment an export could include. Left-out ones are listed too, so they can be put back. */
export interface ExportCandidate {
  annotation_id: string;
  quote: string;
  text: string;
  included: boolean;
}

export interface PreviewDocument {
  document_id: string;
  name: string;
  version_number: number;
  comments: number;
  candidates: ExportCandidate[];
  warnings: string[];
}

/** What the export panel shows (F4 spec D13). `prompt` is exactly what Copy puts on the clipboard. */
export interface ExportPreview {
  export_id: string;
  prompt: string;
  documents: PreviewDocument[];
  action_count: number;
  warnings: string[];
  bytes: number;
  /** characters / 4, rounded up. A rough guide, not a count from any model. */
  token_estimate: number;
}

/** Project documents only. `documentIds` matter for scope `selected`. */
export const previewExport = (scope: ExportScope, documentIds: string[], excluded: Exclusion[]) =>
  call<ExportPreview>("preview_export", { scope, documentIds, excluded });

/** Records the export just copied (F4 spec D14). `exportId` is the one the preview showed. */
export const recordExport = (
  scope: ExportScope,
  documentIds: string[],
  excluded: Exclusion[],
  exportId: string,
) => call<ExportSnapshot>("record_export", { scope, documentIds, excluded, exportId });

/**
 * Saves the previewed export as a zip package, where the user chooses in a native dialog (F4 spec D18). Null means the
 * dialog was cancelled and nothing was written.
 */
export const savePackage = (
  scope: ExportScope,
  documentIds: string[],
  excluded: Exclusion[],
  exportId: string,
) => call<ExportSnapshot | null>("save_package", { scope, documentIds, excluded, exportId });

/** A file the user picked to import as a new version. Rust keeps the file. The web never sees its path. */
export interface ImportCandidate {
  name: string;
  bytes: number;
  hash: string;
  /** The file is the bytes of the current version, so importing it would change nothing. */
  same_as_active: boolean;
}

/** Null means the dialog was cancelled. A new pick replaces the one before (F4 spec D19). */
export const pickImport = (relativePath: string) =>
  call<ImportCandidate | null>("pick_import", { relativePath });

/** `expectedHash` is the hash of the text the user is looking at, so a file that changed since is refused. */
export const confirmImport = (relativePath: string, candidateHash: string, expectedHash: string) =>
  call<OpenedDocument>("confirm_import", { relativePath, candidateHash, expectedHash });

/** The exact feedback prompt for the open document: what the export panel shows and copies (F2 spec D25). */
export const generateFeedback = () => call<string>("generate_feedback");
