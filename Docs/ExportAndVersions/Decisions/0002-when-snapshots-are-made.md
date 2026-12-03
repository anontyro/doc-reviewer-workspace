# 0002 · Snapshots are made on add, on import and before an export or import when the file differs, never on a save

**Status:** Agreed · **Work items:** T-011 · **Spec:** `Docs/ExportAndVersions/Specs/2026-12-03-F4-export-and-versions.md` D4, D5, D6

- **When.** On add (`add_document`, origin `added`), on import (origin `imported`, F4 R3), and just before an export or an
  import when the file on disk no longer equals the active snapshot (`pin_working`, origin `pinned`). Editor saves and
  drafts never make a snapshot, so a history list is not one entry per keystroke or save. The History view says
  "working text differs" instead.
- **F3 projects.** `ensure` runs on every `open_project_document` and `add_document`. With no index it makes version 1
  from the bytes on disk and round `rnd_0001`, the round existing comments already name, so old projects need no
  migration script. With an index it changes nothing. If the first snapshot cannot be made when a document is added,
  the add still succeeds and the first open makes it.
- **Unsaved edits.** Pinning and import read the file on disk, never an editor buffer. The web asks the user to save or
  discard a dirty tab first (F3 decision 0006 pattern). If the file's hash changed after the web asked, Rust refuses
  with `conflict`, as `save_document` does.

## Why

The PRD says working edits do not each create a version, and a pinned export must name bytes that exist. Making the
first version at add time means every comment has a version to belong to from the start.

## Consequences

- Several edit-then-export cycles make several `pinned` versions in one round. They are cheap but make the list longer.
- A file edited outside the app before its first open in F4 becomes version 1 as it is then, not as it was when added.
