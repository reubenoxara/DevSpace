import { describe, expect, it } from "vitest";
import { commentableLines, fileStat, parseDiff, place } from "./diff";
import { DIFF } from "./testing";
import type { SuggestedComment } from "./types";

const at = (path: string, line: number, start: number | null = null): SuggestedComment => ({
  id: "x",
  path,
  line,
  start,
  body: "b",
  replyTo: null,
});

describe("parseDiff", () => {
  it("reads files, statuses and line numbers", () => {
    const files = parseDiff(DIFF);
    expect(files.map((f) => [f.path, f.status])).toEqual([
      ["web/middleware.ts", "modified"],
      ["web/new.ts", "added"],
      ["web/gone.ts", "deleted"],
    ]);
    expect(files[0].hunks[0].rows.map((r) => [r.kind, r.old, r.new])).toEqual([
      ["ctx", 10, 10],
      ["del", 11, null],
      ["add", null, 11],
      ["add", null, 12],
      ["ctx", 12, 13],
    ]);
    expect([...commentableLines(files[0]).keys()]).toEqual([10, 11, 12, 13, 101, 102, 103]);
    expect(files[1].hunks[0].rows).toHaveLength(2);
    expect(fileStat(files[0])).toEqual({ added: 3, removed: 1 });
  });

  it("strips Windows line endings", () => {
    const files = parseDiff(DIFF.replace(/\n/g, "\r\n"));
    expect(files[0].hunks[0].rows[0].text).toBe("const B = 2;");
    expect(files).toHaveLength(3);
  });
});

describe("place", () => {
  it("places comments inline, moved or in the summary", () => {
    const files = parseDiff(DIFF);
    expect(place(at("web/middleware.ts", 12), files).placement).toEqual({
      kind: "inline",
      line: 12,
      start: null,
    });
    expect(place(at("web/middleware.ts", 40), files).placement).toEqual({
      kind: "moved",
      line: 13,
      from: 40,
    });
    expect(place(at("web/middleware.ts", 90), files).placement).toEqual({
      kind: "moved",
      line: 101,
      from: 90,
    });
    expect(place(at("web/other.ts", 1), files).placement.kind).toBe("summary");
    expect(place(at("web/gone.ts", 1), files).placement.kind).toBe("summary");
  });

  it("keeps a range's start only inside one hunk", () => {
    const files = parseDiff(DIFF);
    expect(place(at("web/middleware.ts", 13, 11), files).placement).toEqual({
      kind: "inline",
      line: 13,
      start: 11,
    });
    expect(place(at("web/middleware.ts", 102, 12), files).placement).toEqual({
      kind: "inline",
      line: 102,
      start: null,
    });
    expect(place(at("web/middleware.ts", 50, 12), files).placement).toEqual({
      kind: "inline",
      line: 12,
      start: null,
    });
  });

  it("matches a bare file name to one diff file", () => {
    const p = place(at("new.ts", 2), parseDiff(DIFF));
    expect(p.diffPath).toBe("web/new.ts");
    expect(p.placement.kind).toBe("inline");
  });
});
