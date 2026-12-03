# Manual testing: Export and versions (F4)

**Spec:** `Docs/ExportAndVersions/Specs/2026-12-03-F4-export-and-versions.md`
**Branch / PR:** none, work is on `main`
**Work items:** F4 · tasks T-011 (R1), T-012 (R2), T-013 and T-014 (R3), T-015 (R4)
**Environment:** a macOS development machine running `pnpm tauri dev`, then a debug build. No test server.
**Covers:** all releases, end to end. Automated checks are not repeated here. This covers what only a real WKWebView,
native dialogs, a real clipboard and a real LLM show.

## What changed

### R1 · Versions and review rounds (T-011)

- **History.** Each project document keeps immutable version snapshots. An old version opens read-only with its comments.

### R2 · Export scope, preview and prompt (T-012)

- **Export.** Choose one, several or all documents, untick comments, preview the exact prompt and copy it.

### R3 · Package and import (T-013, T-014)

- **Package.** Save the export as a zip with manifest, instructions, sources and annotations.
- **Import.** Bring an LLM's revised file in as a new version of a document, then review again.

### R4 · Anchor hardening and multi-block comments (T-015)

- **Anchors.** Repeated, edited and moved text is flagged, never guessed. A comment can cover several list items or paragraphs.

## Setup

- `pnpm install --frozen-lockfile` once. Run `pnpm tauri dev`.
- A **scratch project** with two Markdown files you can edit (copies, never your only copies): one with repeated
  phrases and a list of at least three bullets. Note `shasum -a 256` of both before starting.
- Access to a real LLM chat (any) to paste a prompt into, and a second editor for external edits.
- Quit with Cmd+Q for the restart case.

## Change checklist

| ✓ | Release | Work item | Spec | Case |
|---|---|---|---|---|
| ☐ | R1 | T-011 | D1 to D5 | 1, 2 |
| ☐ | R1 | T-011 | D7 to D9 | 3, 4 |
| ☐ | R2 | T-012 | D10 to D13 | 5, 6, 7 |
| ☐ | R2 | T-012 | D14 | 8 |
| ☐ | R3 | T-013 | D15 to D18 | 9, 10 |
| ☐ | R3 | T-014 | D19 to D21 | 11, 12, 13 |
| ☐ | R4 | T-015 | D22, D23 | 14 |
| ☐ | R4 | T-015 | D24 to D27 | 15, 16 |
| ☐ | all | all | no network use (AT-09) | 17 |

## Test cases

### R1 · Versions

1. **First open of an older project.** Open an F3 project that already has comments.
   - History shows version 1 and its comments, and the comments are not marked stale.
   - `.review-workspace/versions/<doc>/` holds `index.json` and one snapshot. The working file's checksum is unchanged.
2. **Add a document.** Add a new file to a project.
   - History shows version 1 straight away. Editing and saving the file adds no version, and History says "working text differs".
3. **Open an old version.** After case 11 (import), open version 1.
   - It shows the old text with its own comments highlighted, a "read-only" banner and no comment, edit or save control.
   - "Copy text" pastes exactly the old text. The open document's tab is unchanged.
4. **Quick Open.** Open a file with Quick open. History says there is no history.

### R2 · Export

5. **Scope.** Comment on both documents. Preview with "this document", "chosen documents" and "whole project".
   - Each preview lists the right documents and counts. A document with no comments shows a warning.
6. **Exclude.** Untick one comment.
   - It disappears from the prompt and the count. Closing and reopening the panel shows it ticked again. The comment is still saved.
7. **Warnings.** Comment on a repeated phrase, then edit that file elsewhere so the quote is gone.
   - The preview lists an ambiguous or orphaned warning, and the prompt carries the same `WARNING` line.
8. **Copy.** Click Copy, paste into a text editor.
   - The pasted text equals the preview. `.review-workspace/exports/<id>/export.json` exists. Copying again changes nothing.

### R3 · Package and import

9. **Save package.** Save a two-document package, unzip it with Finder or `unzip`.
   - It holds `manifest.json`, `instructions.md`, `sources/` and `metadata/annotations.json`, only for the chosen scope.
   - `shasum -a 256` of each source matches the manifest. Saving again gives an identical file.
10. **Cancel.** Cancel the save dialog. Nothing is written and no export record appears.
11. **Real LLM cycle.** Paste the prompt and a source into an LLM, save its reply as a `.md` file. Choose
    "Import as new version".
    - A confirmation names the file and document, and defaults to Cancel. Importing needs a second press.
    - The document shows the new text, History shows version 2 and a new empty round, and version 1 is still there.
12. **Refusals.** Try to import the same file again, then a file edited outside the app after the dialog opened.
    - Each shows its message and changes nothing.
13. **Unsaved edits.** Type in the source editor without saving, then import.
    - The app asks to save or discard first.

### R4 · Anchors

14. **Repeated and moved text.** Comment on a repeated phrase, import a revision that moves or deletes it.
    - The comment is flagged ambiguous or orphaned, and is never moved to another place by itself.
15. **Several blocks.** Select three bullets and comment.
    - The menu appears, all three are highlighted, and the panel shows one comment. After a restart all three are still highlighted.
16. **Refused selections.** Select across a table cell and a paragraph, and across a code block.
    - Each shows that it is not supported, and no comment is created.
17. **Offline.** Turn Wi-Fi off and repeat cases 8, 9 and 11 (using a saved reply file).
    - Everything works without a network.

## Watch for

- The pasted prompt reading well to a real model, and the model keeping unmentioned sections intact.
- The clipboard text exactly matching the preview, including fences and Unicode.
- Highlights on multi-block comments in WKWebView (Chromium and WebKit tests do not cover native rendering).
- Anything that changes the working file other than a save or a confirmed import.

## Known and accepted

- There is no revert or diff, and no way to read a package back into the app.
- Quick Open has no versions or export records.
- A crash between import steps can leave an unused snapshot or an extra pinned version. No bytes are lost.

## Pass / fail summary

| Release | Cases | Pass | Fail | Notes |
|---|---|---|---|---|
| R1 | 1 to 4 | | | |
| R2 | 5 to 8 | | | |
| R3 | 9 to 13 | | | |
| R4 | 14 to 17 | | | |
