# 0004 · One prompt holds a shared instruction block and a section per document, and its export id is derived from its content

**Status:** Agreed · **Work items:** T-012 · **Spec:** `Docs/ExportAndVersions/Specs/2026-12-03-F4-export-and-versions.md` D11, D12, D13

- **Layout.** `export::build_export` writes `# Review Instructions`, `Project:`, `Export:`, a `Documents:` list (one line per
  document: `DOC-001 · name · version N, sha256 …`), one `## Instructions` block, then a `## DOC-00N · name · version N`
  section per document. A document with no open comments says `There are no comments.` A single-document project export
  is not special-cased.
- **Reuse.** The comment sections come from `feedback::comment_sections`, the same writer `build_feedback` uses, and the
  warning sentences from `feedback::warning_lines`. The Quick Open prompt is unchanged, and every
  `fixtures/export/*.expected.md` from F2 still matches byte for byte.
- **Order.** Documents in project order, whatever order the request names them. Comments by where the quote is now, ones
  with no unique place last, then by id (F2 decision 0004).
- **The id.** `exp_` plus the first 12 hex digits of the sha256 of the prompt without its `Export:` line. The preview shows
  the prompt with that line, and Copy writes the same string. The same comments, text, exclusions and versions give the
  same id. Anything that changes the prompt changes the id.
- **Warnings.** The preview lists each `WARNING:` sentence of the prompt (ambiguous, orphaned, stale), prefixed with the
  document and comment id, and adds `no comments to export` for a document with none. It cannot list a warning the
  prompt lacks, because both come from `warning_lines`.
- **Size.** `bytes` is the prompt's UTF-8 length. `token_estimate` is `ceil(characters / 4)`, shown as an estimate.

## Why

One prompt for a whole project lets the LLM see which documents belong together and report conflicts between them. A
derived id means the user can copy the same state twice and get one record, and means the id cannot disagree with the text.

## Consequences

- The multi-document prompt is a new format. A tool that parses the old single-document prompt does not read it.
- Comment ids repeat between documents (`rev_0001` in each), so the `DOC-00N` section is what tells them apart.
- The id covers the document hashes and version numbers, so a pinned version after an edit gives a new id.
