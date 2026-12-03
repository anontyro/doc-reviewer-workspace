# 0007 · Import is two steps, and a crash-safe order of five writes makes the file a new version

**Status:** Agreed · **Work items:** T-014 · **Spec:** `Docs/ExportAndVersions/Specs/2026-12-03-F4-export-and-versions.md` D19, D20

- **Two steps.** `pick_import(relative_path)` shows the native open dialog (`.md`), reads the file (UTF-8, at most 10 MiB, the
  open errors otherwise) and keeps it in `AppState` as the pending import. It returns `ImportCandidate { name, bytes,
  hash, same_as_active }`, or `None` for a cancelled dialog, which also clears any earlier pick. A new pick replaces the old
  one. `confirm_import(relative_path, candidate_hash, expected_hash)` commits it. It fails `invalid` if nothing is pending,
  the pick is for another document or has another hash. The web never passes a path, and leaving the project clears the
  pending file.
- **The order** (`import::run`, with the state locked):
  1. the working file must still hash to `expected_hash` (the text the user was shown), else `conflict`;
  2. `pin_working`: bytes that exist only in the working file become a `pinned` version;
  3. the new snapshot is written (`write_new`, origin `imported`), unless these bytes are already a version;
  4. the working file is written through the save path (backup first, atomic, permissions kept);
  5. `index.json` is written last: the new version active, the open round `completed` with a time, a new round open.
- **Refused.** Bytes equal to the current version are `invalid` ("the file is the same as the current version"). Bytes equal
  to an older version are accepted and make that version active again, with a new round.
- **Crashes.** After 3, an unused snapshot is left. After 4, the working file holds the new bytes and the index does not
  name them yet. Neither loses bytes: the old bytes stay in a snapshot (or a backup) at every step. The tests make steps 3,
  4 and 5 fail.
- **Recovery differs from the spec.** D20 said the next `ensure_versions` would pin the working bytes. `ensure` changes
  nothing once an index exists (decision 0002), so the next `pin_working` (an export or an import) does it, as a `pinned`
  version of the old round. The unused snapshot has the same bytes, so it is reused.
- **If step 5 fails** the file on disk is new but the active document in memory is still the old one, so the next change
  check reports "changed on disk" and the user reloads.
- **Comments.** The import never reads or writes the comments file. Old comments stay in their round, byte for byte.

## Why

The user's old text and comments must survive every failure. Writing the index last makes it the commit point: until it
is written, every earlier step is invisible or harmless.

## Consequences

- An import that fails after step 4 leaves a working file the index does not describe, until the next pin.
- A version's round is decided by the index, so a half-finished import never moves comments.
