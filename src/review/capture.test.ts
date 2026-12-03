// @vitest-environment jsdom
import { describe, expect, it } from "vitest";
import { captureSelection } from "./capture";

function select(html: string, startPath: string, start: number, endPath: string, end: number) {
  document.body.innerHTML = html;
  const text = (sel: string) => document.querySelector(sel)!.firstChild!;
  const range = document.createRange();
  range.setStart(text(startPath), start);
  range.setEnd(text(endPath), end);
  return range;
}

describe("captureSelection", () => {
  it("returns the selected text with context from the same block", () => {
    const r = select("<p>The quick brown fox</p>", "p", 4, "p", 9);
    expect(captureSelection(r)).toEqual({
      selected: "quick",
      prefix: "The ",
      suffix: " brown fox",
    });
  });

  it("limits context to 40 characters", () => {
    const long = "a".repeat(100) + "X" + "b".repeat(100);
    const r = select(`<p>${long}</p>`, "p", 100, "p", 101);
    const cap = captureSelection(r)!;
    expect(cap.prefix).toBe("a".repeat(40));
    expect(cap.suffix).toBe("b".repeat(40));
  });

  it("returns null for a collapsed range", () => {
    expect(captureSelection(select("<p>hello</p>", "p", 2, "p", 2))).toBeNull();
  });

  it("joins the selected text of two paragraphs with a newline, with context from the first and last", () => {
    const r = select("<p>one two</p><p>three four</p>", "p:nth-child(1)", 4, "p:nth-child(2)", 5);
    expect(captureSelection(r)).toEqual({
      selected: "two\nthree",
      prefix: "one ",
      suffix: " four",
    });
  });

  it("covers three tight list items, with middle items whole", () => {
    const r = select(
      "<ul><li>Alpha one</li><li>Bravo two</li><li>Charlie three</li></ul>",
      "li:nth-child(1)",
      6,
      "li:nth-child(3)",
      7,
    );
    expect(captureSelection(r)).toEqual({
      selected: "one\nBravo two\nCharlie",
      prefix: "Alpha ",
      suffix: " three",
    });
  });

  it("covers a heading and the paragraph after it", () => {
    const r = select("<h2>Steps</h2><p>First do this.</p>", "h2", 0, "p", 5);
    expect(captureSelection(r)?.selected).toBe("Steps\nFirst");
  });

  it("covers loose list items, whose text sits in paragraphs", () => {
    const r = select(
      "<ul><li><p>Alpha</p></li><li><p>Bravo</p></li></ul>",
      "li:nth-child(1) p",
      0,
      "li:nth-child(2) p",
      5,
    );
    expect(captureSelection(r)?.selected).toBe("Alpha\nBravo");
  });

  it("covers a nested list item in document order", () => {
    const r = select(
      "<ul><li>Outer text\n<ul><li>Inner</li></ul></li><li>Next</li></ul>",
      "ul > li",
      0,
      "ul > li:nth-child(2)",
      4,
    );
    expect(captureSelection(r)?.selected).toBe("Outer text\nInner\nNext");
  });

  it("returns null when the selection touches a table cell or a code block", () => {
    const table = "<p>before</p><table><tbody><tr><td>cell</td></tr></tbody></table><p>after</p>";
    expect(captureSelection(select(table, "p:nth-child(1)", 0, "td", 2))).toBeNull();
    expect(captureSelection(select(table, "td", 0, "p:nth-of-type(2)", 3))).toBeNull();
    // A table cell between the ends stops it too.
    expect(captureSelection(select(table, "p:nth-child(1)", 0, "p:nth-of-type(2)", 3))).toBeNull();
    const code = "<p>before</p><pre>some code</pre><p>after</p>";
    expect(captureSelection(select(code, "p:nth-child(1)", 0, "pre", 4))).toBeNull();
    expect(captureSelection(select(code, "p:nth-child(1)", 0, "p:nth-child(3)", 3))).toBeNull();
  });

  it("allows 20 blocks and refuses 21", () => {
    const html = (n: number) => Array.from({ length: n }, (_, i) => `<p>P${i}</p>`).join("");
    const pick = (n: number) =>
      captureSelection(select(html(25), "p:nth-child(1)", 0, `p:nth-child(${n})`, 2));
    expect(pick(20)?.selected.split("\n")).toHaveLength(20);
    expect(pick(21)).toBeNull();
  });

  it("allows 10,000 characters and refuses one more", () => {
    // Three paragraphs of 3,333 characters are 9,999 plus two newlines = 10,001.
    const para = (n: number) => `<p>${"x".repeat(n)}</p>`;
    const pick = (n: number) =>
      captureSelection(
        select(para(n) + para(n) + para(n), "p:nth-child(1)", 0, "p:nth-child(3)", n),
      );
    expect(pick(3332)?.selected).toHaveLength(9_998);
    expect(pick(3333)).toBeNull();
  });

  it("reads a soft line break as a space", () => {
    const r = select("<p>one\ntwo three</p>", "p", 0, "p", 7);
    expect(captureSelection(r)?.selected).toBe("one two");
  });

  it("stops a list item's text where its nested list starts", () => {
    const r = select(
      "<ul><li>Outer text\n<ul><li>Inner</li></ul></li></ul>",
      "ul > li",
      0,
      "ul > li",
      5,
    );
    expect(captureSelection(r)).toEqual({ selected: "Outer", prefix: "", suffix: " text" });
  });

  it("does not count the newline before a nested list as text after the selection", () => {
    const r = select(
      "<ul><li>Outer text\n<ul><li>Inner</li></ul></li></ul>",
      "ul > li",
      6,
      "ul > li",
      10,
    );
    expect(captureSelection(r)?.suffix).toBe("");
  });
});
