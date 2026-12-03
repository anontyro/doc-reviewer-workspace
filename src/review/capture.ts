export interface Capture {
  selected: string;
  /** Rendered text before and after the selection inside the same block (at most CONTEXT chars). */
  prefix: string;
  suffix: string;
}

export const CONTEXT = 40;
// Soft line breaks read as a space (cases.json).
const flat = (s: string) => s.replace(/\r?\n/g, " ");
export const BLOCK = "li,p,h1,h2,h3,h4,h5,h6,td,th,pre";

/** The most blocks and characters one comment may cover (F4 spec D25). Rust refuses the same limits. */
export const MAX_BLOCKS = 20;
export const MAX_CHARS = 10_000;

const el = (n: Node) => (n.nodeType === 1 ? (n as Element) : n.parentElement);
/** Table cells and code blocks cannot be part of a quote that crosses blocks (F4 spec D25). */
const JOINABLE = "li,p,h1,h2,h3,h4,h5,h6";

/** A block's own text: it ends where a nested list starts, and a list item that only wraps a paragraph has none. */
function ownText(block: Element, from?: [Node, number], to?: [Node, number]): string {
  if (block.tagName === "LI" && block.querySelector(":scope > p")) return "";
  const r = block.ownerDocument.createRange();
  if (from) r.setStart(...from);
  else r.setStart(block, 0);
  const nested = block.querySelector(":scope > ul, :scope > ol");
  if (to) r.setEnd(...to);
  else if (nested) r.setEndBefore(nested);
  else r.setEnd(block, block.childNodes.length);
  const text = flat(r.toString());
  return nested && !to ? text.trimEnd() : text;
}

/** The text of the consecutive blocks a range covers, joined by `\n` (F4 spec D24). Null if it cannot be one quote. */
function captureBlocks(range: Range, first: Element, last: Element): Capture | null {
  const scope = first.closest("article") ?? first.ownerDocument.body;
  const all = [...scope.querySelectorAll(BLOCK)];
  const i = all.indexOf(first);
  const j = all.indexOf(last);
  if (i < 0 || j < i) return null;
  const covered = all.slice(i, j + 1);
  // Anything between the ends that is not a paragraph, heading or list item (a table cell, a code block) stops it.
  if (covered.some((b) => !b.matches(JOINABLE))) return null;
  const parts = covered.map((b, k) =>
    ownText(
      b,
      k === 0 ? [range.startContainer, range.startOffset] : undefined,
      k === covered.length - 1 ? [range.endContainer, range.endOffset] : undefined,
    ),
  );
  // A wrapper list item has no text of its own and is not a block of the quote.
  const kept = parts.filter((_, k) => !(covered[k].tagName === "LI" && parts[k] === ""));
  if (kept.length < 2 || kept.length > MAX_BLOCKS || kept.some((t) => t === "")) return null;
  const exact = kept.join("\n");
  if (exact.length > MAX_CHARS) return null;
  const before = first.ownerDocument.createRange();
  before.setStart(first, 0);
  before.setEnd(range.startContainer, range.startOffset);
  const after = last.ownerDocument.createRange();
  after.setStart(range.endContainer, range.endOffset);
  const nested = last.querySelector(":scope > ul, :scope > ol");
  if (nested) after.setEndBefore(nested);
  else after.setEnd(last, last.childNodes.length);
  return {
    selected: exact,
    prefix: flat(before.toString()).slice(-CONTEXT),
    suffix: flat(nested ? after.toString().trimEnd() : after.toString()).slice(0, CONTEXT),
  };
}

/**
 * Turns a DOM selection range into the engine input. Returns null for a collapsed range, or for one that crosses a
 * table cell or code block, covers more than 20 blocks or 10,000 characters, or is not a quote (F4 spec D24, D25).
 */
export function captureSelection(range: Range): Capture | null {
  const block = el(range.startContainer)?.closest(BLOCK);
  const end = el(range.endContainer)?.closest(BLOCK);
  if (!block || !end || range.collapsed) return null;
  if (block !== end) return captureBlocks(range, block, end);
  const before = block.ownerDocument.createRange();
  before.setStart(block, 0);
  before.setEnd(range.startContainer, range.startOffset);
  const after = block.ownerDocument.createRange();
  after.setStart(range.endContainer, range.endOffset);
  // A list item's own text ends where its nested list starts.
  const nested = block.querySelector(":scope > ul, :scope > ol");
  if (nested)
    after.setEndBefore(nested); // the newline before the nested list is markup, not text
  else after.setEnd(block, block.childNodes.length);
  return {
    selected: flat(range.toString()),
    prefix: flat(before.toString()).slice(-CONTEXT),
    suffix: flat(nested ? after.toString().trimEnd() : after.toString()).slice(0, CONTEXT),
  };
}
