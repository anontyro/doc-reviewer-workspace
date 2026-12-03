import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";

const dir = __dirname;

interface Case {
  id: string;
  file: string;
  selected: string;
  prefix: string;
  suffix: string;
  rendered_only?: boolean;
  expected: { confidence: string; candidates: number; warning: string | null };
}
interface VersionCase {
  id: string;
  selected: string;
  prefix: string;
  suffix: string;
  v1: { confidence: string; candidates: number };
  v2: { confidence: string; candidates: number; warning: string | null };
}
const data = JSON.parse(readFileSync(join(dir, "cases.json"), "utf8")) as {
  cases: Case[];
  versions: VersionCase[];
};
const text = (f: string) => readFileSync(join(dir, f), "utf8");
const count = (haystack: string, needle: string) => haystack.split(needle).length - 1;

describe("anchor hardening cases", () => {
  it("has unique ids and only names files that exist", () => {
    const ids = [...data.cases, ...data.versions].map((c) => c.id);
    expect(new Set(ids).size).toBe(ids.length);
    for (const c of data.cases) expect(existsSync(join(dir, c.file)), c.id).toBe(true);
    for (const f of ["v1.md", "v2.md"]) expect(existsSync(join(dir, f)), f).toBe(true);
  });

  it("states a warning for every case that is not resolved, and none for one that is", () => {
    for (const c of data.cases) {
      const { confidence, warning, candidates } = c.expected;
      expect(warning, c.id).toBe(confidence === "resolved" ? null : confidence);
      expect(confidence === "resolved" ? candidates === 1 : candidates !== 1, c.id).toBe(true);
    }
  });

  it("agrees with a plain count of the quote and its context in the file, where that applies", () => {
    for (const c of data.cases.filter((c) => !c.rendered_only)) {
      const n = count(text(c.file), c.prefix + c.selected + c.suffix);
      expect(n, c.id).toBe(c.expected.candidates);
    }
    for (const v of data.versions) {
      const quote = v.prefix + v.selected + v.suffix;
      expect(count(text("v1.md"), quote), `${v.id} on v1`).toBe(v.v1.candidates);
      expect(count(text("v2.md"), quote), `${v.id} on v2`).toBe(v.v2.candidates);
    }
  });

  it("never lists a quote with two or more matches as resolved (AT-07)", () => {
    for (const c of data.cases)
      if (c.expected.candidates > 1) expect(c.expected.confidence, c.id).toBe("ambiguous");
    for (const v of data.versions)
      if (v.v2.candidates > 1) expect(v.v2.confidence, v.id).toBe("ambiguous");
  });
});
