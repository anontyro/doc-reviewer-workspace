# 0001 · A document's versions are immutable snapshots plus an index in the project, and new comments attach to the open round

**Status:** Agreed · **Work items:** T-011 · **Spec:** `Docs/ExportAndVersions/Specs/2026-12-03-F4-export-and-versions.md` D1 to D3, D7, D8

- **Layout.** `<root>/.review-workspace/versions/<document_id>/` holds `index.json` (a `VersionsFile`) and one snapshot per
  version, named `v<NNNN>-<hash8>.md`. A snapshot is the exact bytes, written once with `write_new`, never changed or
  deleted by the app. `index.json` is written last with `write_atomic`, so a crash leaves at worst an unused snapshot.
  Quick Open documents have no versions.
- **Reading is strict.** `read_versioned_json` refuses an unreadable, newer or wrong-shape index, and a document id that
  does not match the folder. None of these is ever overwritten. A snapshot whose bytes no longer match its recorded
  hash is refused, not shown.
- **The newest snapshot is active** and version numbers count from 1. Bytes that already have a snapshot reuse that
  version and make it active, so two versions never share a hash. A version belongs to the latest round that started at
  or before it, because a round records only the version it started on.
- **Rounds.** `rnd_0001` is open from the first version. Only an import (F4 R3) completes a round and opens the next.
  New comments take the open round's id and a list shows only the open round's comments. Old rounds are read through
  `read_version`, which resolves each comment against the snapshot it was made on. Comment ids keep counting across
  rounds, so an id is never reused. Quick Open files keep `rnd_0001` (`Store::create` and `list` delegate to
  `create_in` and `list_in` with it).
- **Commands.** `list_versions(document_id)` and `read_version(document_id, version_id)` need the active document to be
  that project document (`with_document`). `read_version` never changes the active document and writes nothing, except
  an index that did not exist yet.
- **Building blocks for later packages.** `add_version`, `start_round`, `store_snapshot`, `save_index` and `pin_working`
  in `project/versions.rs` are public so the export and import code compose them (snapshot first, index last).
- **One lock.** A process-wide lock guards making version 1, so two commands cannot both create it. It is a
  `shortcut:` for one window.

## Why

PRD §8.3 says a version is an immutable snapshot and a round collects feedback for one. Keeping them in one small index
per document keeps history portable with the project folder and makes every write atomic.

## Consequences

- A corrupt index blocks opening that document, because comments cannot be filed without a round. The error names the file.
- Pinned versions in one round share one comment count in the history list.
- Snapshots grow the project folder, one file per distinct version.
