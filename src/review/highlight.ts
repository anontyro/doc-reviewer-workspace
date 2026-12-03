import { BLOCK, CONTEXT } from "./capture";

export interface Quote {
  exact: string;
  prefix: string;
  suffix: string;
}

const flat = (s: string) => s.replace(/\r?\n/g, " ");

/** The text nodes of each block, so a quote can never match across two blocks. */
function blocksOf(container: Element): { text: string; nodes: Text[]; joinable: boolean }[] {
  const groups = new Map<Element, Text[]>();
  const walker = container.ownerDocument.createTreeWalker(container, NodeFilter.SHOW_TEXT);
  for (let n = walker.nextNode(); n; n = walker.nextNode()) {
    const block = n.parentElement?.closest(BLOCK);
    if (!block || !container.contains(block)) continue;
    groups.set(block, [...(groups.get(block) ?? []), n as Text]);
  }
  return [...groups].map(([block, nodes]) => {
    const text = flat(nodes.map((n) => n.data).join(""));
    // Same rule as captureSelection: the newline before a nested list is markup, not text.
    return {
      nodes,
      joinable: block.matches("li,p,h1,h2,h3,h4,h5,h6"),
      text: block.querySelector(":scope > ul, :scope > ol") ? text.trimEnd() : text,
    };
  });
}

/** Where `offset` falls in a block's text nodes. A start prefers the next node, an end the earlier one. */
function locate(nodes: Text[], offset: number, isEnd: boolean): [Text, number] {
  let seen = 0;
  for (const n of nodes) {
    const end = seen + n.data.length;
    if (isEnd ? offset <= end : offset < end) return [n, offset - seen];
    seen = end;
  }
  const last = nodes[nodes.length - 1];
  return [last, last.data.length];
}

/** A range over `nodes` from character `start` to `end` of the block's text. */
function over(container: Element, nodes: Text[], start: number, end: number): Range {
  const range = container.ownerDocument.createRange();
  range.setStart(...locate(nodes, start, false));
  range.setEnd(...locate(nodes, end, true));
  return range;
}

/**
 * The DOM ranges of a stored quote, one per block it covers, only if prefix + exact + suffix occurs exactly once
 * (F2 spec D13, F4 spec D24). A quote with no newline is inside one block. One with newlines covers consecutive
 * paragraphs, headings and list items: its first line ends the first block, its last line starts the last, and the
 * lines between are whole blocks. A context shorter than the capture limit means the quote sat at that edge of its
 * block, so it must match there.
 */
export function findRanges(container: Element, q: Quote): Range[] {
  if (q.exact === "") return [];
  const lines = q.exact.split("\n");
  const blocks = blocksOf(container);
  const found: Range[][] = [];
  const prefixOk = (before: string) =>
    q.prefix.length < CONTEXT ? before === q.prefix : before.endsWith(q.prefix);
  const suffixOk = (after: string) =>
    q.suffix.length < CONTEXT ? after === q.suffix : after.startsWith(q.suffix);

  if (lines.length === 1) {
    for (const { text, nodes } of blocks) {
      for (let i = text.indexOf(q.exact); i >= 0; i = text.indexOf(q.exact, i + 1)) {
        if (prefixOk(text.slice(0, i)) && suffixOk(text.slice(i + q.exact.length)))
          found.push([over(container, nodes, i, i + q.exact.length)]);
      }
    }
  } else {
    for (let k = 0; k + lines.length <= blocks.length; k++) {
      const run = blocks.slice(k, k + lines.length);
      if (!run.every((b) => b.joinable)) continue;
      const head = run[0];
      const tail = run[run.length - 1];
      const first = lines[0];
      const lastLine = lines[lines.length - 1];
      if (
        !head.text.endsWith(first) ||
        !tail.text.startsWith(lastLine) ||
        !run.slice(1, -1).every((b, m) => b.text === lines[m + 1]) ||
        !prefixOk(head.text.slice(0, head.text.length - first.length)) ||
        !suffixOk(tail.text.slice(lastLine.length))
      )
        continue;
      found.push(
        run.map((b, m) => {
          const from = m === 0 ? b.text.length - first.length : 0;
          const to = m === run.length - 1 ? lastLine.length : b.text.length;
          return over(container, b.nodes, from, to);
        }),
      );
    }
  }
  return found.length === 1 ? found[0] : [];
}

/** One range for a quote: its first character to its last, across blocks if it has several. Null if it has no single place. */
export function findRange(container: Element, q: Quote): Range | null {
  const ranges = findRanges(container, q);
  if (ranges.length === 0) return null;
  const whole = ranges[0].cloneRange();
  whole.setEnd(ranges[ranges.length - 1].endContainer, ranges[ranges.length - 1].endOffset);
  return whole;
}

/** Paints the ranges with the CSS Custom Highlight API. Without it nothing is painted and nothing breaks (Q1). */
export function paintHighlights(ranges: Range[]): void {
  const api = (globalThis as { CSS?: { highlights?: Map<string, unknown> } }).CSS?.highlights;
  const HighlightCtor = (globalThis as { Highlight?: new (...r: Range[]) => unknown }).Highlight;
  if (!api || !HighlightCtor) return;
  if (ranges.length === 0) api.delete("review-comment");
  else api.set("review-comment", new HighlightCtor(...ranges));
}
