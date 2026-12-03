# ExportAndVersions decisions

The rules the export and versions feature is built on, one per file. Each file says what the code does and why. For
how it does it, read the code.

**Spec:** `Docs/ExportAndVersions/Specs/2026-12-03-F4-export-and-versions.md` · **Manual testing:** `../Testing/MANUAL-TESTING-F4-export-and-versions.md` · **Work item:** F4

## How to use this folder

- **Change a decision in the same change as the code.** The review then checks the diff against the rule written here.
- **Edit the file in place when a decision changes.** Git keeps the history, so don't add dated amendments or
  "previously" notes.
- **Add a new decision under the next number** and list it below. Numbers are never reused. A dropped decision's file
  is deleted.
- **Cite decisions by number**, for example "ExportAndVersions decision 0003", in commits, work items and reviews.

| Status | Means |
|---|---|
| Agreed | The contract is settled, but the code isn't in main yet |
| Accepted | Built and in main |

## R1 · Versions and review rounds (T-011)

| # | Decision | Written by |
|---|---|---|
| [0001](0001-version-store-and-rounds.md) | A document's versions are immutable snapshots plus an `index.json` in the project, the newest snapshot is active, and new comments attach to the open round. | P2 |
| [0002](0002-when-snapshots-are-made.md) | Snapshots are made on add, on import and before an export or import when the file differs, never on a save, and a project from F3 gets version 1 on first open. | P2 |
| [0003](0003-history-is-read-only.md) | History shows an old version read-only with its own comments, never changes the active document, and has no revert. | P4 |

## R2 · Export scope, preview and prompt (T-012)

| # | Decision | Written by |
|---|---|---|
| [0004](0004-one-prompt-for-many-documents.md) | One prompt holds a shared instruction block and a section per document, and its export id is derived from its content so the preview equals the copy. | P5 |
| [0005](0005-export-record-and-scope.md) | An export is document, selected or project scope, per-comment exclusion is not stored, and each copy writes one immutable record. | P5 |

## R3 · Package and import (T-013, T-014)

| # | Decision | Written by |
|---|---|---|
| [0006](0006-review-package.md) | The package is a deterministic zip of manifest, instructions, sources and annotations, verified after writing, using the `zip` crate. | P7 |
| [0007](0007-import-as-new-version.md) | Import is pick then confirm, with the file held in Rust, written in a crash-safe order, and it keeps the old version and opens a new round. | P8 |

## R4 · Anchor hardening and multi-block (T-015)

| # | Decision | Written by |
|---|---|---|
| [0008](0008-anchor-hardening.md) | Repeated, edited and reopened anchors are pinned by shared fixtures and fail closed as ambiguous or orphaned. | P10 |
| [0009](0009-multi-block-anchors.md) | A comment can cover up to 20 consecutive paragraphs, headings or list items, stored as one quote joined by newlines. | P11 |

## Open questions

Not decided yet. Each one becomes a numbered file once it is.

- None.
