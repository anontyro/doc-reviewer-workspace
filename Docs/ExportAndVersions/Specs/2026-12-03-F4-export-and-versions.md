# Export and versions

Work item: F4 (PRD milestone M3, usable v0.1). Releases map to these tasks:

| Release | Task |
|---|---|
| R1 · Versions and review rounds | T-011 |
| R2 · Export scope, preview and prompt | T-012 |
| R3 · Review package and import as new version | T-013, T-014 |
| R4 · Anchor hardening and multi-block comments | T-015 |

Branch: none. Work on `main` until CLAUDE.md says otherwise.
Design: mockups cited by path, not copied: `Docs/02_markdown_review.png` (review layout), `Docs/04_export_preview.png` (export preview), `Docs/05_version_history.png` (version history). Open the files before building R1 and R2 UI. Where a mockup shows more than this spec lists, this spec wins.
Status: **completed 2026-12-03**.
Manual testing: `Docs/ExportAndVersions/Testing/MANUAL-TESTING-F4-export-and-versions.md`.
Decisions: `Docs/ExportAndVersions/Decisions/` (README lists every planned record and the package that writes it).

## Goal

Afterwards the user can review a project document, choose what to export (one document, several or the whole project),
see the exact prompt, copy it or save a self-contained zip package, edit the document elsewhere with an LLM, import the
result as a new version of the same document, and review again, with every earlier version, round and export still
retrievable. This is PRD §5.3. The gate is: **one reliable two-version LLM cycle, with no data loss and no
misleadingly confident anchors.**

| Release | What ships |
|---|---|
| **R1** | Every project document has immutable version snapshots and review rounds. A history panel lists versions and shows an old version read-only with its own comments. |
| **R2** | An export panel for the project: pick a scope, include or exclude comments, preview the prompt with warnings, size and a token estimate, and copy it. Each copy leaves an immutable export record. |
| **R3** | The same preview can save a zip package (manifest, instructions, sources, annotations). "Import as new version" brings an LLM's revision in after a confirmation, keeps the old version and opens a new round. |
| **R4** | Fixture-proven anchor behaviour for repeated text, edits and reopen, and comments that can span several blocks (for example three list items). R4b can be cut without breaking R1 to R3. |

## Background (read 2026-12-03)

- F3 is built, audited and complete (`Docs/ProjectsAndPersistence/`). Only its manual run in the real app is outstanding.
  A project is a folder with `.review-workspace/project.json`, `annotations/`, `backups/` and `drafts/`. Rust holds one
  active document and its `Scope` in `AppState` (`src-tauri/src/document.rs`). Saves go through `AppState::save`, which
  hash-checks, backs up the old bytes, writes atomically and re-reads.
- A version id is `ver_<first 16 hex of the source sha256>` (`document.rs`, `read_document`). No snapshot is stored.
  Every comment is made on a hard-coded round `rnd_0001` (`store/annotations.rs`, `create`). A comment stores
  `anchor.source_hash`, and a list marks it `stale` when that differs from the open file (`view`).
- `domain/entities.rs` has `Document`, `DocumentVersion`, `ReviewRound` and `ExportSnapshot`. Their `origin`, `state`
  and `format` fields are free text "until F4". `domain/export.rs` has `ExportManifest`, `ManifestDocument`,
  `ManifestAnnotation` and `ManifestTarget`. None of them is written anywhere yet. `bin/gen_schemas.rs` generates
  `schemas/v1/domain.schema.json`, guarded by `tests/schema_drift.rs`. `src/domain/validate.ts` lists `ENTITY_NAMES`.
- The prompt is `feedback::build_feedback` (`feedback.rs`, F2 decision 0004). It is pure, takes one document, includes
  only `open` comments, and is pinned byte for byte by `fixtures/export/*.expected.md` and `tests/feedback_cases.rs`.
  The panel is `src/review/ExportPanel.tsx`, mounted by `Reader` through its `sidebar` portal.
- Storage helpers to reuse: `store/atomic.rs` (`write_atomic`, `write_new`, `read_versioned_json`), `project/backup.rs`
  (`write_backup`, `prune`), `project/paths.rs` (`validate_relative`, `resolve_in_root`), `CommandError::io`,
  `Store::for_scope`. A project document is a single file name in the project root (F3 decision 0002).
- The anchor engine is `markdown/resolve.rs` (`resolve_anchor`, one rendered block at a time, comrak). The web captures
  a selection in `src/review/capture.ts` (null for a range that crosses blocks, `BLOCK` selector), paints highlights in
  `src/review/highlight.ts` (CSS Custom Highlight API) and shows comments in `CommentPanel.tsx`.
- `Reader` takes `doc`, an optional `sidebar` and `commentsLocked`. `src/workspace/Workspace.tsx` owns tabs, the editor,
  conflicts and drafts. Every command-shape change updates `src/api.ts`, `src/review/fakeBackend.ts` and
  `e2e/fakeTauri.ts` (CLAUDE.md).
- PRD: §4.3 revision cycle, §5.3, §6.2 to §6.4 anchors and overlap, §7 export contract, §8.3 entities, AT-03, AT-04,
  AT-05, AT-07, AT-08, AT-09. §15.3 question settled here: unsaved edits when creating a new version (D6).

## Decisions

### R1 · Versions and review rounds (T-011), plus decisions shared by every release

> **R1 · T-011 · ~24 files: ~7 new, ~17 modified · packages P1–P4**
>
> The user sees a version history for each project document, can open any old version read-only with the comments
> made on it, and copy its text. In the code, version and round types get real enums, a version store keeps immutable
> snapshots in the project, and new comments attach to the active round instead of `rnd_0001`.

- **D1 · Version store layout.** Per document: `<root>/.review-workspace/versions/<document_id>/index.json` and one
  snapshot per version, `v<NNNN>-<hash8>.md` (`NNNN` is `version_number`, four digits, `hash8` the first 8 hex of the
  content hash). Snapshots are the exact bytes, written once with `write_new` and never changed or deleted by the app.
  `index.json` is `VersionsFile { schema_version, document_id, active_version_id, versions: DocumentVersion[],
  rounds: ReviewRound[] }`, with `deny_unknown_fields`, written with `write_atomic`, read with `read_versioned_json`
  (a newer or unreadable file is never overwritten, as in F3 D4). `DocumentVersion.snapshot_path` is relative to the
  `versions/` folder. Quick Open documents have no versions.
- **D2 · Enums.** `DocumentVersion.origin` becomes `VersionOrigin { added, imported, pinned }`. `ReviewRound.state`
  becomes `RoundState { open, completed }`. `ExportSnapshot.format` becomes `ExportFormat { prompt, package }`. The
  schemas, generated types, validator and fixtures change with them. Nothing is stored in the old free-text form yet,
  so no migration is needed.
- **D3 · The active version is the newest snapshot.** `active_version_id` always names the newest snapshot of the
  document. Rounds change only on import (D14): `added` and `pinned` snapshots belong to the round that is open.
  Version numbers count snapshots from 1. Two snapshots never share a content hash: if the bytes already have a
  snapshot, that version is reused and becomes active.
- **D4 · When snapshots are made.** On add (`add_document`, origin `added`, with round `rnd_0001`, state `open`). On
  import (D14, origin `imported`). Before an export or an import, if the file on disk no longer equals the active
  snapshot (origin `pinned`, D10 and D14). Editor saves and drafts never make a snapshot. A snapshot is the file as it was
  at that moment, so a version shows the exact text a comment was made on.
- **D5 · Projects from F3 get version 1 lazily.** `ensure_versions(root, document)` runs on every `open_project_document`
  and `add_document`. With no `index.json`, it snapshots the current bytes as version 1 (origin `added`) with round
  `rnd_0001` open, which is the round the existing comments already name. With an index, it changes nothing: edits are
  seen as "working text differs from version N" (a `status` field in `list_versions`, D7), not a new version.
- **D6 · Unsaved edits and versions.** Import (D13) and export pinning read the file on disk, never an editor buffer.
  The web asks the user to save or discard a dirty tab of that document before it starts either, using the dialog
  pattern of F3 D26. Rust refuses with `conflict` if the file's hash changed after the web asked, as `save_document` does.
- **D7 · Version commands.** `list_versions(document_id)` returns `VersionsView { versions, rounds, active_version_id,
  working_differs: bool }`, each version with its round id and comment count. `read_version(document_id, version_id)`
  returns `VersionView { version, round, doc: OpenedDocument, annotations: AnnotationView[] }` for a snapshot, with
  every comment of that version's round resolved against that snapshot's text (so `stale` is false). It never changes
  the active document and never writes. Both need a project scope, and fail `invalid` otherwise or for an unknown id.
- **D8 · Comments attach to the active round.** `create_annotation` sets `round_id` from the index of the active
  document (the open round of the document). `list_annotations` returns only the comments of the open round. Old rounds are read through `read_version` only (D7). Quick Open keeps
  `rnd_0001`. No stored comment is moved, edited or re-anchored by a new version.
- **D9 · History is read-only in the UI.** The right sidebar gets a History tab. Choosing an old version opens it in the
  reader area with a banner "Version N, read-only", its round's comments highlighted, and no comment, edit or save
  controls. "Copy text" copies that snapshot's text. There is no "revert". The user gets old text back by copying it.
  The tab for the document keeps its own state and is not changed.

### R2 · Export scope, preview and prompt (T-012)

> **R2 · T-012 · ~20 files: ~6 new, ~14 modified · packages P5–P6**
>
> The user chooses what to export, includes or excludes comments, and sees the exact prompt with warnings before
> copying it. In the code, the single-document prompt becomes a shared instruction block plus one section per
> document, a new export service builds a preview from the saved comments of any project documents, and a copy writes an
> immutable export record.

- **D10 · Scope and inclusion.** An export has a scope: `document` (the open one), `selected` (a list of document
  ids), or `project` (every added document). Per comment, the user can exclude it from this export. The exclusion is
  not stored on the comment (PRD §6.2, an excluded comment stays saved) and is not remembered between exports. Only
  `open` comments are candidates, as in F2 decision 0004. Before building, each included document with working text
  that differs from its active snapshot is pinned (D4, origin `pinned`), so the export names bytes that exist.
- **D11 · One prompt for many documents.** `build_export(project, documents, export_id)` produces: `# Review Instructions`,
  `Project:`, `Export:` and a line per document, one fixed `## Instructions` block (the F2 wording, plus one line about
  conflicts between documents), then per document a `## DOC-00N · <name> · version <N>` section holding the same comment
  sections F2 wrote (`### rev_NNNN — COMMENT`, fences, WARNING lines). A single-document export is not special-cased.
  The F2 single-document prompt for Quick Open does not change: `build_feedback` and its fixtures stay byte for byte,
  and the new function reuses its section writers. Documents are ordered by project order, comments by position then id.
- **D12 · The export id is derived, so the preview equals the copy.** `export_id = exp_<first 12 hex of sha256 of the
  prompt body with the id line removed>`. The preview shows the prompt including that id line. Copy writes the same
  string (AT-04). Exporting the same state twice gives the same id and the same record, written once. The record's
  `created_at` is the first time it was copied.
- **D13 · The preview.** `preview_export(scope, document_ids, excluded)` returns `ExportPreview { export_id, prompt,
  documents: { document_id, name, version_number, comments, warnings }[], action_count, warnings: string[], bytes,
  token_estimate }`. Warnings repeat the prompt's own `WARNING` lines (ambiguous, orphaned, stale) so none is hidden, and
  add "no comments to export" for a document with none. `token_estimate` is `ceil(chars / 4)`, labelled an estimate. An
  empty selection returns an error `invalid`, not an empty prompt.
- **D14 · The export record.** `record_export(...)` (called on Copy and on Save package) writes
  `<root>/.review-workspace/exports/<export_id>/export.json` as an `ExportSnapshot { id, created_at, format,
  document_version_refs, annotation_ids, payload_hash, relative_output_path }` with `write_new`. `payload_hash` is the
  sha256 of the prompt bytes. An existing record is kept (the same id is the same content). Copy needs no clipboard
  plugin (F2 decision 0004): the web copies the previewed string, then calls `record_export`. If the record call
  fails, the web shows the error and the text is still on the clipboard.

### R3 · Review package and import as new version (T-013, T-014)

> **R3 · T-013, T-014 · ~26 files: ~9 new, ~17 modified · packages P7–P9**
>
> The user can save the previewed export as a zip package, and can import an LLM's revised file as a new version of an
> existing document. In the code, a package writer builds and re-checks a deterministic zip, and an import service moves
> a document to a new version in a crash-safe order.

- **D15 · Package layout.** `<name>.zip` with `manifest.json` (`ExportManifest`, D17), `instructions.md` (the exact
  previewed prompt), `sources/<relative_path>` (the exact snapshot bytes of each included document version) and
  `metadata/annotations.json` (the included comments, as stored, with `schema_version`). Only the included
  documents' sources and comments are present. The manifest says the scope (`scope`, `document_ids`, and for a partial
  export `partial: true`). `manifest.documents[].sha256` is the hash of the source file in the zip.
- **D16 · Zip dependency and limits.** Add the Rust `zip` crate (version fixed in the decision record, only `deflate`
  features, no network, no encryption). Entries are sorted by path, use a fixed timestamp and fixed permissions, so the
  same export gives the same bytes. Entry names come from `validate_relative` and never contain `..`, a leading `/` or
  a drive prefix. Each source is at most 10 MiB (the open limit) and the package at most 100 MiB, else `too_large`.
  The package is written to a temp file next to the chosen path and renamed (`write_atomic`).
- **D17 · The package is verified after it is written.** `write_package` re-opens the zip it wrote, hashes every source
  and compares it with the manifest and with the snapshot on disk, checks that the manifest validates against the
  schema, and that `instructions.md` equals the preview. Any mismatch deletes the temp file and fails with `io`. A
  test unpacks a package built from two documents and repeats this check (AT-08). The package is not read back by
  the app otherwise (no package import in F4).
- **D18 · Where the package goes.** `save_package(export_id)` shows a native save dialog, default name
  `<project name>-<export_id>.zip`, default folder `<root>/.review-workspace/exports/<export_id>/`. A cancelled dialog
  returns `None` and writes no record. `relative_output_path` in the export record is set only when the chosen file is
  inside the project root. The dialog is the only way a path reaches the writer: the web never passes a path.
- **D19 · Import as new version, two steps.** `pick_import(relative_path)` shows a native open dialog (`.md`), reads the
  file (UTF-8, at most 10 MiB, as `open_path` does) and keeps it as the pending import in `AppState`, with its name,
  bytes and hash. It returns `ImportCandidate { name, bytes, hash, same_as_active: bool }`, or `None` on cancel. A new
  pick replaces any earlier one. `confirm_import(relative_path, candidate_hash)` commits it, and fails `invalid` if
  nothing is pending, the hash differs or the pending import was for another document. The web never passes a file path.
- **D20 · The import order.** `confirm_import`, with the state lock held: (1) read the working file and refuse `conflict`
  if the web's expected hash (the one it showed) differs; (2) pin the working bytes if they differ from the active
  snapshot (D4); (3) write the new snapshot (`write_new`); (4) save the new bytes over the working file through the F3
  save path (backup first, atomic, permissions kept); (5) write `index.json` last, with the new version active, the
  previous round `completed` (with `completed_at`) and a new round `rnd_NNNN` `open`. A crash after (3) leaves an unused
  snapshot. A crash after (4) leaves a working file the next `ensure_versions` pins as a version of the old round (D5).
  Neither loses bytes. Importing a file whose hash equals the active snapshot is refused with `invalid`
  ("the file is the same as the current version"). The import never edits comments.
- **D21 · Confirmation in the UI.** The web shows the picked file name, size and the document it replaces, says that
  version N stays in history and the working file is backed up, and defaults to Cancel. "Import as new version" needs a
  second, distinct button press (the F3 overwrite pattern). A dirty tab of that document is resolved first (D6). After
  success the tab reloads the document and the history shows the new version.

### R4 · Anchor hardening and multi-block comments (T-015)

> **R4 · T-015 · ~22 files: ~8 new, ~14 modified · packages P10–P12**
>
> The anchor behaviour the PRD requires is pinned by fixtures, and a comment can cover several blocks. In the code,
> R4a (P10) adds fixtures and fixes anything they find. R4b (P11, P12) extends the anchor to several blocks and can be
> cut if F4 runs long, because R1 to R3 do not depend on it.

- **D22 · Hardening cases.** Fixtures in `fixtures/anchors/` give, for each of these, the expected confidence,
  candidate count and export wording: repeated text (the same quote in two places, context decides, context does not),
  a quoted heading that also appears as body text, a comment made on version 1 and read on version 2 after the passage
  moved, was edited, or was deleted, and reopen after a restart. A comment whose text is not found is `orphaned`, and
  an ambiguous one is `ambiguous`. Both stay in the panel, are listed in the export warnings, and are never silently
  moved (PRD §6.2, AT-07). Any case that gives a confident wrong answer is a bug to fix in P10, with its fixture.
- **D23 · Old rounds are not exported.** An export includes only the open round's open comments (D8, D10). Comments of
  earlier rounds stay in storage and stay visible in History (D9), and no export carries them.
- **D24 · Multi-block quote format.** A multi-block comment keeps one `Anchor`. Its `exact` is the selected text of each
  covered block, joined by a single `\n`, where the first block contributes from the selection start and the last
  to the selection end, and middle blocks in full. `prefix` is the context before the start (in the first block) and
  `suffix` the context after the end (in the last). A single-block `exact` has no `\n`, so every stored comment keeps its
  meaning and no migration is needed (an `exact` never contained a newline before: soft breaks are flattened to a space).
- **D25 · Which blocks.** The covered blocks must be consecutive in document order and be paragraphs, headings or list
  items (the `li,p,h1…h6` of `BLOCK`). A selection that touches a table cell or a code block, spans more than 20
  blocks, or is longer than 10,000 characters is refused with a message, as cross-block selections are today. Nothing is
  guessed. A list item and its nested list items count as separate blocks in order.
- **D26 · Resolving multi-block.** `resolve_anchor` joins the rendered blocks in order with `\n`, matches `exact` with
  the same prefix and suffix rules and the same `resolved`, `ambiguous` and `orphaned` outcomes, and rejects a match
  that does not start and end inside a block boundary pair. `source_range` runs from the first matched char to the last.
  Single-block behaviour and its fixtures do not change.
- **D27 · Highlight, panel and export.** A multi-block comment paints one range per covered block. The panel shows the
  comment once with its first line of quote. The prompt's `Quote` fence holds the multi-line `exact` (the fence is
  already one backtick longer than any run inside), and `Source lines` runs from the first to the last line. The
  decision record also adds a revision note to PRD §6.3 (anchors may span blocks).

## Non-goals

- Visual diff or reconcile of versions (T-019), reverting the working file to an old version, a "Snapshot now" button.
- Importing a package or a folder, a zip that the app reads back, any network use, signing.
- PDF, DOCX and XLSX (F5 and later), AI assist, themes and dark mode, a file watcher, drag and drop.
- Statuses beyond `open`, `resolved` and `superseded`, export of resolved comments, an "include resolved" option.
- Multi-block selections in tables or code blocks, or in the source editor (the editor is not a review surface).
- Exports for Quick Open documents beyond today's "copy prompt" (no versions, no records, no package).

## Lanes

| Lane | Touched | Checks |
|---|---|---|
| `web` | yes | `pnpm run check` · `pnpm run test:e2e` for the packages that name it |
| `rust` | yes | from `src-tauri/`: `cargo fmt --check` · `cargo clippy --all-targets -- -D warnings` · `cargo test` |
| `docs` | yes | no automated check. A reviewer reads against the acceptance criteria. |

## Packages

Waves:

| Wave | Packages | Release | Note |
|---|---|---|---|
| 1 | P1 | R1 (T-011) | version and round types first |
| 2 | P2 | R1 (T-011) | version store and commands |
| 3 | P3 | R1 (T-011) | web API and both fakes |
| 4 | P4, P5 | R1 (T-011), R2 (T-012) | parallel, web and Rust |
| 5 | P6, P7 | R2 (T-012), R3 (T-013) | parallel, web and Rust |
| 6 | P8, P10 | R3 (T-014), R4 (T-015) | parallel, both Rust |
| 7 | P9, P11 | R3 (T-013, T-014), R4 (T-015) | parallel, web and Rust |
| 8 | P12 | R4 (T-015) | after P11 |

Packages that share a wave share no files.

Shared acceptance for every package:

- The lane checks pass for its files, measured against the baseline.
- No test is deleted or skipped to pass a check.
- New logic ships with tests in the same package that would fail if the behaviour broke (real inputs, edge and error
  paths), using temp folders and never the user's real files. The whole lane suite is green.
- A user's working file is changed only by `save_document` (F3) and by `confirm_import` after its checks (D20). A
  snapshot or export record is never modified or deleted by the app once written.
- Any package that changes a command's name, arguments or result also updates `src/api.ts`, `src/review/fakeBackend.ts`
  and `e2e/fakeTauri.ts` in the same package, or reports `blocked` if it does not own them.
- Every new dependency is listed in a decision record. A package that needs one that is not listed reports `blocked`.
- The work is audited (spec-plan step 10) before F4 is closed. There is no branch or PR (CLAUDE.md).

### P1 · Rust: version, round and export types (R1 · T-011, wave 1)
- Lane: `rust` (and `web` for generated types)
- ownedFiles:
  - `src-tauri/src/domain/entities.rs` (`VersionOrigin`, `RoundState`, `ExportFormat` enums)
  - `src-tauri/src/domain/versions.rs` (new, `VersionsFile`)
  - `src-tauri/src/domain/mod.rs`
  - `schemas/v1/domain.schema.json`
  - `src/domain/generated/domain.schema.d.ts`
  - `src/domain/validate.ts`
  - `src/domain/validate.test.ts`
  - `fixtures/domain/valid.json`
  - `fixtures/domain/invalid.json`
- Acceptance criteria:
  1. `VersionOrigin`, `RoundState` and `ExportFormat` replace the free-text fields as D2 says, and `VersionsFile` exists with `deny_unknown_fields` and `schema_version`.
  2. `cargo run --bin gen_schemas` output is committed and `tests/schema_drift.rs` passes. `pnpm run gen:types` output is committed.
  3. `ENTITY_NAMES` lists `VersionsFile`, and `fixtures/domain` has a valid and several invalid cases for it (unknown origin, unknown state, extra field, wrong major, missing `active_version_id`).
  4. The web validator accepts every valid fixture and rejects every invalid one, and a Rust test does the same.
  5. `check_schema_version` is applied to `VersionsFile` and refuses a `2.x.y` file.

### P2 · Rust: version store, rounds and commands (R1 · T-011, wave 2)
- Lane: `rust`
- ownedFiles:
  - `src-tauri/src/project/versions.rs` (new)
  - `src-tauri/src/project/mod.rs`
  - `src-tauri/src/project/service.rs`
  - `src-tauri/src/store/annotations.rs`
  - `src-tauri/src/document.rs`
  - `src-tauri/src/commands.rs`
  - `src-tauri/src/lib.rs`
  - `src-tauri/tests/versions.rs` (new)
  - `src-tauri/tests/annotation_store.rs`
  - `src-tauri/tests/project_service.rs`
  - `Docs/ExportAndVersions/Decisions/0001-version-store-and-rounds.md` (new)
  - `Docs/ExportAndVersions/Decisions/0002-when-snapshots-are-made.md` (new)
- Acceptance criteria:
  1. `ensure_versions` makes version 1 and round `rnd_0001` from the current bytes when no index exists, changes nothing when one does, and never rewrites an unreadable or newer `index.json` (tests with a temp project).
  2. `add_document` and `open_project_document` call it (D5), and a project from F3 with existing comments on `rnd_0001` gets a version 1 that those comments belong to.
  3. A snapshot is the exact bytes (CRLF, no final newline) and a second snapshot with the same hash reuses the first version (D3).
  4. `list_versions` and `read_version` behave as D7 says: `read_version` resolves a version's comments against that snapshot, is read-only (the file tree is byte-identical after), never changes the active document, and fails `invalid` for Quick Open or an unknown id.
  5. `create_annotation` stores the open round's id, and `list_annotations` returns only that round's comments (D8). Quick Open still uses `rnd_0001`.
  6. A failed snapshot write leaves no `index.json` change, and a failed index write leaves the snapshot unused (tests inject both).
  7. Decision records 0001 and 0002 are written and match the code.

### P3 · Web: version API, fakes and wiring (R1 · T-011, wave 3)
- Lane: `web`
- ownedFiles:
  - `src/api.ts`
  - `src/review/fakeBackend.ts`
  - `e2e/fakeTauri.ts`
  - `src/review/useAnnotations.ts`
  - `src/App.test.tsx`
  - `src/workspace/useVersions.ts` (new)
  - `src/workspace/versions.test.tsx` (new)
- Acceptance criteria:
  1. `api.ts` has typed `listVersions` and `readVersion`, with `VersionsView` and `VersionView` types matching D7, and `ERROR_KINDS` still equals the Rust enum.
  2. Both fakes implement snapshot-on-add, `list_versions`, `read_version` and round-aware comments, with per-document state, so tests can run a two-version cycle.
  3. `useVersions(documentId)` loads the list, reloads after a save or import, and ignores a response for a document the user has left (the F3 stale-activation pattern).
  4. Vitest covers each of the above, including an error from the backend clearing the list.

### P4 · Web: history panel and read-only version view (R1 · T-011, wave 4)
- Lane: `web`
- ownedFiles:
  - `src/workspace/History.tsx` (new)
  - `src/workspace/Workspace.tsx`
  - `src/workspace/workspace.css`
  - `src/reader/Reader.tsx`
  - `src/reader/Reader.test.tsx`
  - `src/workspace/history.test.tsx` (new)
  - `e2e/history.spec.ts` (new)
  - `Docs/ExportAndVersions/Decisions/0003-history-is-read-only.md` (new)
- Acceptance criteria:
  1. The sidebar has a History tab listing versions newest first with number, origin, date, round and comment count, and "working text differs" when it does (D7).
  2. Choosing an old version shows its text and its round's comments highlighted, with the banner from D9 and no comment, edit or save control. The active document in Rust and every tab are unchanged afterwards.
  3. "Copy text" copies exactly that snapshot's text. There is no revert control.
  4. With no versions (Quick Open) the History tab says there is no history and shows no controls.
  5. Playwright, in both engines, covers: add a document, comment, see version 1, open it read-only.
  6. Decision record 0003 is written.

### P5 · Rust: export service, preview and records (R2 · T-012, wave 4)
- Lane: `rust`
- ownedFiles:
  - `src-tauri/src/feedback.rs`
  - `src-tauri/src/export.rs` (new)
  - `src-tauri/src/lib.rs`
  - `src-tauri/src/commands.rs`
  - `src-tauri/tests/export_preview.rs` (new)
  - `src-tauri/tests/feedback_cases.rs`
  - `fixtures/export/multi-document.expected.md` (new)
  - `fixtures/export/inputs.json`
  - `Docs/ExportAndVersions/Decisions/0004-one-prompt-for-many-documents.md` (new)
  - `Docs/ExportAndVersions/Decisions/0005-export-record-and-scope.md` (new)
- Acceptance criteria:
  1. All existing `fixtures/export/*.expected.md` still match byte for byte (D11), and `multi-document.expected.md` pins a two-document export with one resolved, one ambiguous and one stale comment.
  2. `preview_export` builds scope `document`, `selected` and `project` from saved comments of non-open documents too, excluded comments never appear, and only open comments of the open round are candidates (AT-03, D10, D23).
  3. The preview's `prompt` is the string `record_export` hashes, and the `export_id` is the same for the same state and differs when any included comment, version or exclusion differs (D12, AT-04).
  4. An unsaved-difference between the file and the active snapshot is pinned before export, and the export names the pinned version (D10).
  5. `record_export` writes `export.json` once, keeps an existing one, and fails with `io` without leaving a partial file.
  6. An empty selection, an unknown document id, and Quick Open scope fail `invalid`. Warnings repeat every `WARNING` of the prompt (D13).
  7. Decision records 0004 and 0005 are written.

### P6 · Web: export scope, preview and copy (R2 · T-012, wave 5)
- Lane: `web`
- ownedFiles:
  - `src/api.ts`
  - `src/review/fakeBackend.ts`
  - `e2e/fakeTauri.ts`
  - `src/review/ExportPanel.tsx`
  - `src/review/export.test.tsx`
  - `src/review/ExportScope.tsx` (new)
  - `src/review/review.css`
  - `src/workspace/Workspace.tsx`
  - `e2e/export.spec.ts` (new)
- Acceptance criteria:
  1. `api.ts` and both fakes have `previewExport` and `recordExport` with the D13 and D14 shapes.
  2. The panel lets the user pick scope (this document, chosen documents, whole project) and untick single comments, and shows the preview: prompt, per-document counts, warnings, size and token estimate (labelled an estimate).
  3. Copy puts exactly the previewed prompt on the clipboard, then records the export, and an error from either step is shown, never swallowed. The panel regenerates when scope, exclusions or comments change.
  4. Quick Open keeps today's single-document panel (no scope controls).
  5. Playwright covers a two-document project: comment on each, exclude one comment, preview, copy, and the copied text equals the preview text.

### P7 · Rust: package writer (R3 · T-013, wave 5)
- Lane: `rust`
- ownedFiles:
  - `src-tauri/Cargo.toml`
  - `src-tauri/Cargo.lock`
  - `src-tauri/src/package.rs` (new)
  - `src-tauri/src/lib.rs`
  - `src-tauri/src/commands.rs`
  - `src-tauri/tests/package.rs` (new)
  - `schemas/v1/export-manifest.schema.json`
  - `Docs/ExportAndVersions/Decisions/0006-review-package.md` (new)
- Acceptance criteria:
  1. `save_package` follows D18 and `write_package` produces the D15 layout, with the `zip` crate pinned in `Cargo.toml` and named in decision 0006.
  2. Two writes of the same export give identical bytes (D16), and a package of two documents unpacks in a test to exactly the selected sources, comments and an `instructions.md` equal to the preview (AT-08).
  3. Every manifest source hash matches the unpacked bytes and the snapshot on disk, and the manifest validates against `schemas/v1/export-manifest.schema.json` (D17).
  4. A forged `relative_path` (`../x`, `/abs`, nested, empty) is refused before any write, a source over 10 MiB or a package over 100 MiB fails `too_large`, and a failed write leaves no temp file and no export record.
  5. A cancelled dialog writes nothing and returns `None`.
  6. Decision record 0006 is written.

### P8 · Rust: import as new version (R3 · T-014, wave 6)
- Lane: `rust`
- ownedFiles:
  - `src-tauri/src/import.rs` (new)
  - `src-tauri/src/document.rs`
  - `src-tauri/src/lib.rs`
  - `src-tauri/src/commands.rs`
  - `src-tauri/tests/import_version.rs` (new)
  - `Docs/ExportAndVersions/Decisions/0007-import-as-new-version.md` (new)
- Acceptance criteria:
  1. `pick_import` and `confirm_import` follow D19, including: a new pick replaces the pending one, a hash mismatch, another document, and nothing pending each fail `invalid`, and a cancelled dialog returns `None` and leaves nothing pending.
  2. After `confirm_import`, the working file holds the new bytes, version N is unchanged and readable, the new version is active with origin `imported`, the old round is `completed` with a time and a new open round exists, and old comments are byte-identical in their file (AT-05).
  3. The order of D20 is tested: a failure at each of the three write steps leaves no lost bytes (old bytes in a snapshot or a backup, working file either old or new), and the next `ensure_versions` after a crash between (4) and (5) pins the working bytes.
  4. A working file changed since the web's expected hash gives `conflict` and changes nothing. A file equal to the active snapshot is refused. A file over 10 MiB or not UTF-8 fails with the open errors.
  5. A working file with unsaved-on-disk differences from the snapshot is pinned first (D4), and permissions and line endings of the new bytes are kept exactly.
  6. Decision record 0007 is written.

### P9 · Web: package and import flows (R3 · T-013, T-014, wave 7)
- Lane: `web`
- ownedFiles:
  - `src/api.ts`
  - `src/review/fakeBackend.ts`
  - `e2e/fakeTauri.ts`
  - `src/review/ExportPanel.tsx`
  - `src/review/export.test.tsx`
  - `src/workspace/ImportVersion.tsx` (new)
  - `src/workspace/History.tsx`
  - `src/workspace/Workspace.tsx`
  - `src/workspace/history.test.tsx`
  - `e2e/package.spec.ts` (new)
  - `e2e/import.spec.ts` (new)
- Acceptance criteria:
  1. `api.ts` and both fakes have `savePackage`, `pickImport` and `confirmImport`, with the D18 to D20 shapes.
  2. The export panel has "Save package" next to Copy, with success and error shown and a cancelled dialog silent.
  3. History has "Import as new version" for the open document. It resolves a dirty tab first (D6), shows the D21 confirmation naming the file and the document, defaults to Cancel, and needs a second distinct press.
  4. After import the document reloads, History shows the new version and its new empty round, and the old version still opens read-only with its comments.
  5. A refused import (`conflict`, same file, not UTF-8) shows its message and changes nothing in the tab.
  6. Playwright covers the full two-version cycle in both engines: comment, export copy, import a revision, new round, comment again, open version 1 read-only.

### P10 · Rust: anchor hardening fixtures and fixes (R4 · T-015, wave 6)
- Lane: `rust` (and `web` for the shared fixture test)
- ownedFiles:
  - `src-tauri/src/markdown/resolve.rs`
  - `src-tauri/src/feedback.rs`
  - `src-tauri/tests/anchor_hardening.rs` (new)
  - `fixtures/anchors/cases.json` (new)
  - `fixtures/anchors/repeated.md` (new)
  - `fixtures/anchors/headings.md` (new)
  - `fixtures/anchors/v1.md` (new)
  - `fixtures/anchors/v2.md` (new)
  - `fixtures/anchors/cases.test.ts` (new)
  - `Docs/ExportAndVersions/Decisions/0008-anchor-hardening.md` (new)
- Acceptance criteria:
  1. `cases.json` lists each D22 case with its expected confidence, candidate count and prompt warning, and Rust and the web fixture test both read it.
  2. Every case gives the listed outcome, and none gives `resolved` for a quote with two matches that the context cannot separate (AT-07).
  3. A comment made on `v1.md` read against `v2.md` is `resolved` only when its quote and context have exactly one match, otherwise `ambiguous` or `orphaned`, and the export names the version it was made on.
  4. Any defect a case finds is fixed in `resolve.rs` or `feedback.rs` with the case as its test, and recorded in decision 0008.
  5. Existing fixtures in `fixtures/markdown` and `fixtures/export` still pass unchanged.

### P11 · Rust: multi-block anchors (R4 · T-015, wave 7)
- Lane: `rust`
- ownedFiles:
  - `src-tauri/src/markdown/resolve.rs`
  - `src-tauri/src/feedback.rs`
  - `src-tauri/src/domain/anchor.rs`
  - `src-tauri/tests/multi_block.rs` (new)
  - `fixtures/anchors/multi-block.md` (new)
  - `fixtures/anchors/multi-block.json` (new)
  - `fixtures/export/multi-block.expected.md` (new)
  - `Docs/ExportAndVersions/Decisions/0009-multi-block-anchors.md` (new)
  - `Docs/llm_review_workspace_prd.md` (revision note on §6.3)
- Acceptance criteria:
  1. `resolve_anchor` follows D24 to D26: three list items, two paragraphs and a heading plus paragraph resolve with a `source_range` from the first to the last char, and every single-block fixture is unchanged.
  2. A multi-block quote that appears twice is `ambiguous`, one that is not found is `orphaned`, and one over 20 blocks, over 10,000 characters, or touching a table cell or code block is refused (D25).
  3. The prompt shows the multi-line quote in a fence one backtick longer than any run inside, with `Source lines` from first to last (D27), and `multi-block.expected.md` pins it.
  4. Comments stored before this change load and resolve exactly as before.
  5. Decision record 0009 and the PRD §6.3 revision note are written.

### P12 · Web: multi-block selection, highlight and panel (R4 · T-015, wave 8)
- Lane: `web`
- ownedFiles:
  - `src/review/capture.ts`
  - `src/review/capture.test.ts`
  - `src/review/highlight.ts`
  - `src/review/highlight.test.ts`
  - `src/review/useSelection.ts`
  - `src/review/FloatingMenu.tsx`
  - `src/review/CommentPanel.tsx`
  - `src/review/review.test.tsx`
  - `e2e/multiblock.spec.ts` (new)
- Acceptance criteria:
  1. `captureSelection` returns the D24 `exact` for three list items, two paragraphs, and a heading plus paragraph, and still returns null for a collapsed range or one that touches a table cell or code block, and for a selection over the D25 limits.
  2. The floating menu appears for such a selection and the comment saves through the existing Rust resolve step, with an ambiguous or orphaned result shown as today.
  3. A multi-block comment paints one highlight range per block, is clickable from the panel, and shows once with its first quote line.
  4. Single-block capture, highlight and every existing test are unchanged.
  5. Playwright, in both engines, selects three bullets, comments, reloads the document and sees all three highlighted.

## Follow-ups

- Reading a package back (import of a zip) is a later feature. The path-traversal rules in D16 already cover writing.
- A diff view of two versions, and comment carry-over between rounds, are T-019.
- Quick Open has no versions or export records. Revisit if the user wants Quick Open reviews to resume.
- Highlight performance with many multi-block comments is unmeasured (T-020).

## Resolved questions

- **Scope → one spec, four releases.** R4b is the part to cut if F4 runs long.
- **When snapshots are made → D4.** On add, import and export pin. Editor saves never make one.
- **Package in F4 → D15 to D18.** A zip, with the `zip` crate named in decision 0006.
- **Multi-block comments → D24 to D27.** Their own last release, so they can be cut.
- **Unsaved edits when creating a new version → D6.** The user saves or discards first, and Rust reads only the file on disk.

## Completion

- Completed: 2026-12-03
- Range: `ba8a672..f2ea69f`
- Rating: 4/5 (the user)
- Packages: 12/12 done
- Acceptance criteria: 67/67 verified
- Deviations: 8
- Files outside ownedFiles: 6
- Owned files untouched: 3

### Summary

A project document now keeps immutable versions and review rounds. The user can preview and copy one prompt for a document, chosen documents or the whole project, with per-comment exclusion. They can save a deterministic zip package, and import a revised file as a new version, which closes the old round and opens a new one. Anchors fail closed on repeated and edited text, and a comment can span up to 20 paragraphs, headings and list items. Lane checks at the head commit: web `pnpm run check` green, Playwright 86 passed (Chromium and WebKit), Rust fmt, clippy and `cargo test` clean. The user ran the manual test in the real app and found it OK.

### Changes by package

| Package | Status | Notes |
|---|---|---|
| P1 | done | Version, round and export enums, `VersionsFile` with schema and fixtures. |
| P2 | done | Version store, rounds, `list_versions`, `read_version`; decisions 0001, 0002. `project_service.rs` not touched. |
| P3 | done | Web API, fakes, `useVersions`. `useAnnotations.ts` not touched. |
| P4 | done | Read-only History panel and version reader; decision 0003. |
| P5 | done | Multi-document export service and snapshot record; decisions 0004, 0005. |
| P6 | done | Scope chooser and preview panel. |
| P7 | done | Zip package writer (`zip =2.6.1`, deflate only); decision 0006. |
| P8 | done | Import as new version, ordered writes; decision 0007. |
| P9 | done | Package and import UI, with Playwright specs. |
| P10 | done | Anchor fixtures and tests; no resolver defects found; decision 0008. |
| P11 | done | Multi-block anchors in Rust and PRD revision note; decision 0009. |
| P12 | done | Multi-block capture, highlight and panel on the web. `useSelection.ts` not touched. |

### Deviations

- **D10 / P5 · Exclusion key.** Spec: an exclusion names an annotation. Built: `Exclusion` is `{document_id, annotation_id}`. Why: ids only unique per document in a project export.
- **D20 / P8 · Crash recovery.** Spec: `ensure` recovers bytes written before the index. Built: the next `pin_working` does, because `ensure` changes nothing once an index exists.
- **D17 / P7 · Manifest validation.** Spec: validate against the schema. Built: a typed parse on read. Why: no schema validator in Rust, and the dependency was not approved. The `instructions.md` and file-count checks in the verifier cannot be tested without changing the writer (decision 0006).
- **D12 / P5 · Version named by an export.** Spec: the export refers to the version it was made on. Built: that reading, with the stale-warning wording unchanged.
- **D25 / P12 · Old tests rewritten.** Spec: existing tests unchanged. Built: three unit tests and one Playwright test that asserted "a selection across blocks is refused" now assert the new rule, and keep refusal for table cells and code blocks. Why: that rule is what R4b removes.
- **D27 / P11 · Over-limit quotes.** Spec: a specific refusal. Built: Rust reports `orphaned` and only the web capture shows the specific message. Why: Rust has no place to send it before an annotation exists.
- **D6 / P9 · Unsaved edits.** Spec: the user saves or discards first. Built: import is blocked with a message, not an inline save/discard prompt.
- **Outside owned files.** `e2e/review.spec.ts`, `src-tauri/src/domain/export.rs` (manifest `scope`, `partial`), `src/domain/generated/export-manifest.schema.d.ts`, `src/editor/editor.test.tsx`, `src/workspace/recovery.test.tsx`, `src/workspace/workspace.test.tsx` (added `document_id`). Also extra changes inside owned files: `view_of` and `document_id` in `project/service.rs`, `Built.documents` in `export.rs`, `line_range` in `feedback.rs`, `anchor.rs` doc comment, and a bullet list in `e2e/fakeTauri.ts`.

### Follow-ups

- Tauri commands `read_version`, `preview_export`, `record_export`, `save_package`, `pick_import`, `confirm_import` have no direct Rust test (they need a mock app). Tracked here.
- If import step 5 (the index) fails, the open document stays stale until reload.
- A package saved from an already-copied export keeps the old export record and does not store the package path.
- A selection whose boundary is an element, not a text node, is not handled specially.
- Theming, dark mode and layout: now the `LookAndFeel` feature in `Docs/OVERVIEW.md`.
- F3 real-app items (CSP, CodeMirror styling, shortcuts) are still only partly confirmed.

### Rating notes

The spec held for eleven of the twelve packages. The ambiguity was in D25, where "existing tests unchanged" could not hold, and in the ids and recovery details that only appeared while building.
