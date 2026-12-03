# 0008 · Anchors fail closed: a quote resolves only with exactly one match, and the cases are pinned by shared fixtures

**Status:** Agreed · **Work items:** T-015 · **Spec:** `Docs/ExportAndVersions/Specs/2026-12-03-F4-export-and-versions.md` D22, D23

- **The rule.** A comment resolves only when its quote and its context (the text just before and after, within the same
  block) match in exactly one place. Two or more matches are `ambiguous`, none is `orphaned`. Neither gets a source range,
  and neither is ever moved to a guessed place. This is the behaviour F1 and F2 built. F4 pins it with cases rather than
  changing it.
- **The cases.** `fixtures/anchors/cases.json` lists, for each case, the confidence, the number of candidates and the export
  warning: the same quote in two places (no context, context that separates, a prefix alone, a suffix alone, context that
  cannot separate two identical paragraphs, overlapping repeats in one block), a quoted heading that is also body text and a
  heading marker found only in a code fence, and five comments made on `v1.md` and read on `v2.md` (passage moved, edited,
  deleted, now repeated, context changed). Rust (`tests/anchor_hardening.rs`) and the web (`cases.test.ts`) both read the
  file. The web test checks the file is consistent and agrees with a plain count of the text.
- **After a version change.** A comment made on one version and read on another is marked stale. It still resolves if the
  quote and context have one match, and is `ambiguous` or `orphaned` otherwise. A quote whose context changed is
  `orphaned` even if the quote itself remains once. That is deliberate: fail closed.
- **The export.** The prompt names the version it was written against (`Source: version …, sha256 …`, and the
  `DOC-00N · name · version N` section) and warns on every stale, ambiguous and orphaned comment. Comments of earlier rounds
  are not exported (decision 0005).
- **Reopen.** A stored comment resolves the same way after a restart. A test closes the store, reopens it on the same file,
  then on an edited file and on version 2.
- **Defects found: none.** Every case already gave the listed outcome, and no fixture needed a change to `resolve.rs` or
  `feedback.rs`. A mutation that dropped the prefix test was not caught by the first set of cases, so two cases were
  added where the prefix alone and the suffix alone separate the matches.

## Why

Anchors are the part of the product that must not guess. Pinning each situation in a shared file makes a later change to the
resolver, or a second engine, show up as a failing case instead of a wrong comment.

## Consequences

- A small edit near a quote can orphan its comment. The panel shows it and the export warns, and the user re-comments.
- Cases use plain text so a raw count can check them. A case with markup uses `rendered_only`.
