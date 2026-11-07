import { describe, expect, it } from "vitest";
import {
  parseReportName,
  parseTarget,
  pullTarget,
  readState,
  reportEntries,
  reportForPull,
  statePath,
  targetFor,
  targetNames,
  verdictVariant,
} from "./names";

const entry = (name: string, modified = 100) => ({ name, isDir: false, size: 1, modified });

describe("report names", () => {
  it("reads owner, repo, key and PR", () => {
    expect(parseReportName("acme__my-site-ABC-12-pr7")).toMatchObject({
      slug: "acme/my-site",
      key: "ABC-12",
      noTicket: false,
      pr: 7,
    });
    expect(parseReportName("acme__site-NOTICKET-456-pr456")).toMatchObject({
      slug: "acme/site",
      key: "NOTICKET-456",
      noTicket: true,
      pr: 456,
    });
    expect(parseReportName("chill_fe_cms-DE-1")).toBeNull();
  });

  it("lists reports newest first with their rounds, without revise copies", () => {
    const list = reportEntries([
      entry("acme__site-ABC-1-pr7.md", 100),
      entry("acme__site-ABC-1-pr7.round1.md", 50),
      entry("acme__site-ABC-1-pr7.round2.md", 60),
      entry("acme__site-ABC-1-pr7.before-revise.md", 90),
      entry("acme__web-NOTICKET-9-pr9.md", 200),
      entry("notes.txt"),
      entry("chill-DE-1.md"),
    ]);
    expect(list.map((r) => [r.name, r.rounds])).toEqual([
      ["acme__web-NOTICKET-9-pr9", []],
      ["acme__site-ABC-1-pr7", [1, 2]],
    ]);
  });
});

describe("targets", () => {
  const report = parseReportName("acme__site-ABC-1-pr7")!;
  const noTicket = parseReportName("acme__site-NOTICKET-9-pr9")!;

  it("parses keys and PRs", () => {
    expect(parseTarget("abc-1 pr7")).toEqual({ key: "ABC-1", pr: 7 });
    expect(parseTarget("PR12")).toEqual({ key: null, pr: 12 });
    expect(parseTarget("NOTICKET-9")).toEqual({ key: null, pr: 9 });
  });

  it("knows which runs are about a report's PR", () => {
    expect(targetNames("ABC-1", report)).toBe(true);
    expect(targetNames("ABC-1 pr7", report)).toBe(true);
    expect(targetNames("ABC-1 pr8", report)).toBe(false);
    expect(targetNames("ABC-10", report)).toBe(false);
    expect(targetNames("pr9", noTicket)).toBe(true);
    expect(targetNames("NOTICKET-9", noTicket)).toBe(true);
    expect(targetNames("pr90", noTicket)).toBe(false);
  });

  it("names the PR exactly for Revise and Re-review", () => {
    expect(targetFor(report)).toBe("ABC-1 pr7");
    expect(targetFor(noTicket)).toBe("pr9");
  });
});

describe("state", () => {
  it("keeps each round's decisions apart by the commit reviewed", () => {
    expect(statePath("acme__site-ABC-1-pr7", "0123456789abcdef\n")).toBe(
      "state/acme__site-ABC-1-pr7.0123456789ab.json",
    );
  });

  it("keeps only the fields the App sets", () => {
    const state = readState(
      JSON.stringify({
        comments: { a: { status: "approved", body: "x", line: 3 }, b: { status: "bogus" } },
        questions: { q: { answer: "yes", askOnPr: "true", prText: 1 } },
        summary: "s",
        pushed: { at: "2026-11-07T10:00:00Z", runId: "r1" },
        extra: true,
      }),
    );
    expect(state).toEqual({
      comments: { a: { status: "approved", body: "x", line: 3 } },
      questions: { q: { answer: "yes", askOnPr: false, prText: "1" } },
      summary: "s",
      pushed: { at: "2026-11-07T10:00:00Z", runId: "r1" },
    });
    expect(readState("not json")).toEqual(readState(null));
  });

  it("colours verdicts", () => {
    expect(verdictVariant("approve")).toBe("success");
    expect(verdictVariant("request-changes")).toBe("warning");
    expect(verdictVariant("needs-discussion")).toBe("default");
  });
});

describe("waiting PRs", () => {
  const reports = reportEntries([
    entry("acme__site-ABC-1-pr7.md", 100),
    entry("acme__site-NOTICKET-7-pr7.md", 200),
    entry("acme__site-NOTICKET-9-pr9.md"),
    entry("acme__web-ABC-5-pr5.md"),
  ]);

  it("names the target by key and PR, or the PR alone", () => {
    expect(pullTarget("abc-2", 8)).toBe("ABC-2 pr8");
    expect(pullTarget(null, 8)).toBe("pr8");
  });

  it("finds the PR's report under its key first, in its repository only", () => {
    expect(reportForPull(reports, "Acme/Site", "ABC-1", 7)?.name).toBe("acme__site-ABC-1-pr7");
    expect(reportForPull(reports, "acme/site", null, 7)?.name).toBe("acme__site-NOTICKET-7-pr7");
    expect(reportForPull(reports, "acme/site", "XYZ-1", 9)?.name).toBe("acme__site-NOTICKET-9-pr9");
    expect(reportForPull(reports, "acme/site", "ABC-5", 5)).toBeNull();
  });
});
