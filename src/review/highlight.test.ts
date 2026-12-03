// @vitest-environment jsdom
import { describe, expect, it } from "vitest";
import { findRange, findRanges } from "./highlight";

function dom(html: string): HTMLElement {
  document.body.innerHTML = `<article>${html}</article>`;
  return document.querySelector("article")!;
}

describe("findRange", () => {
  it("returns the range when the quote occurs exactly once", () => {
    const root = dom("<p>Alpha beta gamma.</p><p>Other text.</p>");
    const r = findRange(root, { exact: "beta", prefix: "Alpha ", suffix: " gamma." })!;
    expect(r.toString()).toBe("beta");
  });

  it("returns null when the quote is not there", () => {
    const root = dom("<p>Alpha beta gamma.</p>");
    expect(findRange(root, { exact: "delta", prefix: "", suffix: "" })).toBeNull();
  });

  it("returns null when it occurs twice with the same context, rather than picking one", () => {
    const root = dom("<p>Repeat me.</p><p>Repeat me.</p>");
    expect(findRange(root, { exact: "Repeat me.", prefix: "", suffix: "" })).toBeNull();
  });

  it("uses the context to pick one of two occurrences", () => {
    const root = dom("<p>foo bar. foo baz.</p>");
    const r = findRange(root, { exact: "foo", prefix: "foo bar. ", suffix: " baz." })!;
    expect(r.startOffset).toBe(9);
  });

  it("treats a context shorter than the capture limit as an edge of the block", () => {
    const root = dom("<p>word and word</p>");
    // Empty prefix means the quote started its block, so only the first "word" matches.
    expect(findRange(root, { exact: "word", prefix: "", suffix: " and word" })!.startOffset).toBe(
      0,
    );
    expect(findRange(root, { exact: "word", prefix: "word and ", suffix: "" })!.startOffset).toBe(
      9,
    );
  });

  it("never matches across two blocks", () => {
    const root = dom("<p>end of one</p><p>start of two</p>");
    expect(findRange(root, { exact: "one start", prefix: "", suffix: "" })).toBeNull();
  });

  it("spans inline elements inside one block", () => {
    const root = dom("<p>an <strong>in</strong> bold</p>");
    const r = findRange(root, { exact: "an in bold", prefix: "", suffix: "" })!;
    expect(r.toString()).toBe("an in bold");
  });

  it("reads a soft line break as a space", () => {
    const root = dom("<p>one\ntwo three</p>");
    expect(findRange(root, { exact: "one two", prefix: "", suffix: " three" })!.toString()).toBe(
      "one\ntwo",
    );
  });

  it("keeps a list item's own text apart from its nested list", () => {
    const root = dom("<ul><li>Outer\n<ul><li>Inner</li></ul></li></ul>");
    expect(findRange(root, { exact: "Inner", prefix: "", suffix: "" })!.toString()).toBe("Inner");
    expect(findRange(root, { exact: "Outer", prefix: "", suffix: "" })!.toString()).toBe("Outer");
  });
});

describe("findRanges", () => {
  it("gives one range for a quote inside one block, as findRange does", () => {
    const root = dom("<p>Alpha beta gamma.</p>");
    const q = { exact: "beta", prefix: "Alpha ", suffix: " gamma." };
    expect(findRanges(root, q).map((r) => r.toString())).toEqual(["beta"]);
  });

  it("gives one range per block for a quote across three list items", () => {
    const root = dom("<ul><li>Alpha one</li><li>Bravo two</li><li>Charlie three</li></ul>");
    const q = { exact: "one\nBravo two\nCharlie", prefix: "Alpha ", suffix: " three" };
    expect(findRanges(root, q).map((r) => r.toString())).toEqual(["one", "Bravo two", "Charlie"]);
    // findRange covers them as one, for jumping and selecting.
    expect(findRange(root, q)!.toString()).toBe("oneBravo twoCharlie");
  });

  it("reaches a heading and a paragraph, but never a table cell or code block between", () => {
    const root = dom("<h2>Steps</h2><p>First do this.</p>");
    expect(
      findRanges(root, { exact: "Steps\nFirst", prefix: "", suffix: " do this." }).map((r) =>
        r.toString(),
      ),
    ).toEqual(["Steps", "First"]);
    const table = dom("<p>end</p><table><tbody><tr><td>cell</td></tr></tbody></table><p>start</p>");
    expect(findRanges(table, { exact: "end\ncell", prefix: "", suffix: "" })).toEqual([]);
    expect(findRanges(table, { exact: "cell\nstart", prefix: "", suffix: "" })).toEqual([]);
  });

  it("finds nothing when the quote is there twice, or its middle block is different", () => {
    const twice = dom("<p>a one</p><p>two b</p><p>a one</p><p>two b</p>");
    expect(findRanges(twice, { exact: "one\ntwo", prefix: "a ", suffix: " b" })).toEqual([]);
    const other = dom("<p>a one</p><p>MIDDLE</p><p>two b</p>");
    expect(findRanges(other, { exact: "one\ntwo", prefix: "a ", suffix: " b" })).toEqual([]);
    expect(
      findRanges(other, { exact: "one\nMIDDLE\ntwo", prefix: "a ", suffix: " b" }),
    ).toHaveLength(3);
  });

  it("holds the first block's context to its end and the last block's to its start", () => {
    const root = dom("<p>x one</p><p>two y</p>");
    const q = (prefix: string, suffix: string) => ({ exact: "one\ntwo", prefix, suffix });
    expect(findRanges(root, q("x ", " y"))).toHaveLength(2);
    expect(findRanges(root, q("z ", " y"))).toEqual([]);
    expect(findRanges(root, q("x ", " z"))).toEqual([]);
    // A last line that is not the start of the last block is no match, however short the context.
    const other = dom("<p>x one</p><p>aaaaa</p>");
    expect(findRanges(other, { exact: "one\nbbbbb", prefix: "x ", suffix: "" })).toEqual([]);
    // A quote that stops short of the end of its last block, with no context, is not a match.
    expect(findRanges(root, q("x ", ""))).toEqual([]);
  });
});
