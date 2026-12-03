# 0009 · A comment may cover several consecutive blocks, stored as one anchor whose exact text joins the blocks with a newline

**Status:** Agreed · **Work items:** T-015 · **Spec:** `Docs/ExportAndVersions/Specs/2026-12-03-F4-export-and-versions.md` D24, D25, D26, D27

- **Stored shape.** One `Anchor`. `exact` is the selected text of each covered block joined by a single `\n`: the first block
  from the selection start, middle blocks whole, the last block to the selection end. `prefix` is the context before the
  start in the first block and `suffix` the context after the end in the last block. A single-block `exact` has no
  newline, so every stored comment keeps its meaning and nothing is migrated.
- **Which blocks.** Consecutive paragraphs and headings (a list item's text is a paragraph). A table cell or a code block
  ends a run, so a quote cannot include one. More than 20 blocks or more than 10,000 characters is refused.
- **Resolving** (`resolve_anchor`). A quote with no newline is matched exactly as before, block by block. One with a newline
  is also matched against each run of joinable blocks read as one text with `\n` between blocks. A match must start and end
  on real characters (never on a boundary), must span at least two blocks (a single-block match is already counted by the
  first pass, which also covers a hard line break), and must satisfy the prefix and suffix on its first and last block.
  One match is `resolved` with a source range from its first to its last character. Several are `ambiguous`, none
  `orphaned`, as for a single block.
- **Refusal in Rust.** The limits and the table and code rules make a quote *not found*: `orphaned`, with no range, so
  `create_annotation` refuses it like any quote it cannot place. Rust has no separate error for them. The message the user
  sees for a selection over the limits comes from the web check (F4 P12).
- **The prompt.** `Quote` holds the multi-line text in a fence one backtick longer than any run inside it. `Source lines`
  runs from the first line to the last. No wording changed.
- **PRD.** A revision note was added to §6.3: anchors may span blocks.

## Why

People highlight a few bullets or two paragraphs to comment on them together. The anchor model only needed its quote to
be allowed to contain block boundaries, so the stored fields, schema and export did not change.

## Consequences

- A quote that spans blocks breaks if a block between its ends is inserted or removed, and is then flagged, never moved.
- Selecting through a table or a code block is still not possible and is refused.
- A hard line break inside one paragraph and a boundary between two paragraphs both read as `\n`. A quote is found in both
  readings, so the same words could in theory match a break in one place and a boundary in another. That is `ambiguous`.
