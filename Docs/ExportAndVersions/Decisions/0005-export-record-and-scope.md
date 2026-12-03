# 0005 · An export is document, selected or project scope, exclusion is not stored, and each copy writes one immutable record

**Status:** Agreed · **Work items:** T-012 · **Spec:** `Docs/ExportAndVersions/Specs/2026-12-03-F4-export-and-versions.md` D10, D12, D14

- **Scope.** `document` is the open project document, `selected` is a list of document ids, `project` is every added
  document. An empty selection, an id that is not a document of the project, and `document` with no open project document
  (including a Quick Open file) fail `invalid`. Nothing is written by a failure.
- **Candidates.** Only `open` comments of each document's open round. Comments of documents that are not open are read from
  the project's saved comments.
- **Exclusion.** `excluded` is a list of `{ document_id, annotation_id }`. The spec named only the comment; comment ids
  repeat between documents, so the document is part of the key. An excluded comment is left out of this export only. It is
  not stored and not remembered for the next one.
- **Pinning.** Each included document is passed through `pin_working` first (decision 0002). If its file differs from the
  active snapshot, that becomes a `pinned` version and the export names it. Repeating the call reuses it. This means a
  preview can write a snapshot, and nothing else.
- **The record.** `record_export` builds the export again and compares its id with the one the user previewed. If it differs
  it fails `conflict` and writes nothing, so a record can only describe what the prompt really was. Otherwise it writes
  `<root>/.review-workspace/exports/<export_id>/export.json` (an `ExportSnapshot`, format `prompt`) with `write_new`. An
  existing record is kept and returned, so `created_at` is the first copy. A failure is `io` and leaves no partial file.
- **Record contents.** `document_version_refs` in project order, `annotation_ids` in prompt order (ids repeat across
  documents, so read them with the version list), and `payload_hash`, the sha256 of the prompt bytes.

## Why

The record is the proof of what the LLM was given. Rebuilding it in Rust, not accepting text from the web, keeps the proof
honest. Making the comment ids part of the exclusion key avoids dropping the wrong comment in another document.

## Consequences

- Previewing an edited document adds a `pinned` version even if the user never copies. This keeps preview and copy equal.
- A record is never edited. Exporting different content makes a different record.
- Save-package (R3) will write the same record with format `package` and an output path.
