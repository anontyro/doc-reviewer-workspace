# 0003 · History is read-only: an older version is shown, copied, and never made current

**Status:** Agreed · **Work items:** T-011 · **Spec:** `Docs/ExportAndVersions/Specs/2026-12-03-F4-export-and-versions.md` D7, D9

- **Where.** The right sidebar has a `Review` / `History` switch. `Review` is the comments and export, as before. `History`
  lists the versions of the open project document, newest first, each as one button: number, origin, date, round and
  comment count, with `Current` on the active one. A Quick Open file has no versions, so History says so and has no
  controls.
- **Opening a version.** `read_version` returns its text and its round's comments. The centre then shows
  `VersionReader` (the rendered snapshot, its round's comments highlighted) under a banner that says it is read only.
  The live reader and editor stay mounted and hidden, so their state and unsaved text are kept. The view toggle, Save,
  the comment menu, Edit, Delete and Export are not shown. Rust's active document, the tabs and every file are
  unchanged.
- **Copy and no revert.** `Copy text` puts the snapshot's exact source on the clipboard. There is no revert. A user who
  wants old text back pastes it into the editor and saves, which is an ordinary edit.
- **Leaving.** `Back to the current text`, or choosing any document or tab, hides the old version. It is tied to the
  activation it was opened from, so an answer that arrives after the user moved on is dropped.
- **Working text differs.** When the file on disk is not the current version's bytes, History says it will become a
  version on export or import. Saving in the editor never makes a version (decision 0002).

## Why

Reviewers need to see what a comment was made on. Reverting would overwrite a working file, which the PRD treats as a data
safety risk, and a visual diff is deferred (T-019).

## Consequences

- The History list loads when the panel is opened and when the document is activated again, not on every save.
- Comments of an older round are listed beside the text, not edited or exported.
