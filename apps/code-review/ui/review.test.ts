import { describe, expect, it } from "vitest";
import { DIFF } from "./testing";
import { parseDiff, place } from "./diff";
import { emptyState } from "./names";
import {
  attributionLines,
  buildReview,
  CREDIT,
  diffMentions,
  MENTIONS,
  draftReview,
  isEmpty,
  parseDraftResult,
  repoFromUrl,
} from "./review";
import type { Question, ReviewState, SuggestedComment } from "./types";

const files = parseDiff(DIFF);
const comment = (
  id: string,
  path: string,
  line: number,
  body: string,
  extra: Partial<SuggestedComment> = {},
): SuggestedComment => ({ id, path, line, start: null, body, replyTo: null, ...extra });

const COMMENTS = [
  comment("inline", "web/middleware.ts", 12, "keep the old exclusions?"),
  comment("range", "web/middleware.ts", 13, "rename these", { start: 11 }),
  comment("moved", "web/middleware.ts", 40, "this moved"),
  comment("off", "web/other.ts", 3, "not in this PR"),
  comment("reply", "web/new.ts", 1, "still sending city?", { replyTo: 2468 }),
  comment("pending", "web/new.ts", 2, "not approved"),
].map((c) => place(c, files));

const QUESTIONS: Question[] = [
  { id: "q1", text: "Was the CDN plan dropped?", askOnPr: "is the CDN plan dropped?" },
  { id: "q2", text: "Which one?", askOnPr: null },
];

function state(change: Partial<ReviewState>): ReviewState {
  return { ...emptyState(), ...change };
}

describe("buildReview", () => {
  it("sends approved comments only", () => {
    const built = buildReview(
      COMMENTS,
      QUESTIONS,
      files,
      state({ comments: { inline: { status: "approved" }, range: { status: "skipped" } } }),
      "abc123",
    );
    expect(built.payload).toEqual({
      commit_id: "abc123",
      body: "",
      comments: [
        { path: "web/middleware.ts", line: 12, side: "RIGHT", body: "keep the old exclusions?" },
      ],
    });
    expect(built.replies).toEqual([]);
    expect(built.problems).toEqual([]);
    expect(built.hits).toEqual([]);
  });

  it("sends the edit, and keeps a range inside one hunk", () => {
    const built = buildReview(
      COMMENTS,
      QUESTIONS,
      files,
      state({
        comments: {
          inline: { status: "approved", body: "  can we keep them?  " },
          range: { status: "approved" },
        },
      }),
      "abc123",
    );
    expect(built.payload.comments).toEqual([
      { path: "web/middleware.ts", line: 12, side: "RIGHT", body: "can we keep them?" },
      {
        path: "web/middleware.ts",
        line: 13,
        side: "RIGHT",
        body: "rename these",
        start_line: 11,
        start_side: "RIGHT",
      },
    ]);
  });

  it("asks to confirm a moved line, then sends it on the line confirmed", () => {
    const unconfirmed = buildReview(
      COMMENTS,
      [],
      files,
      state({ comments: { moved: { status: "approved" } } }),
      "abc123",
    );
    expect(unconfirmed.problems).toEqual([
      "web/middleware.ts:40: confirm which changed line it goes on",
    ]);
    expect(unconfirmed.payload.comments).toEqual([]);

    const confirmed = buildReview(
      COMMENTS,
      [],
      files,
      state({ comments: { moved: { status: "approved", line: 101 } } }),
      "abc123",
    );
    expect(confirmed.problems).toEqual([]);
    expect(confirmed.payload.comments).toEqual([
      { path: "web/middleware.ts", line: 101, side: "RIGHT", body: "this moved" },
    ]);

    const outside = buildReview(
      COMMENTS,
      [],
      files,
      state({ comments: { moved: { status: "approved", line: 60 } } }),
      "abc123",
    );
    expect(outside.problems).toEqual(["web/middleware.ts:60: that line isn't in the diff"]);
  });

  it("puts off-diff comments and questions asked on the PR in the review text", () => {
    const built = buildReview(
      COMMENTS,
      QUESTIONS,
      files,
      state({
        summary: "A couple of things.",
        comments: { off: { status: "approved" } },
        questions: {
          q1: { answer: "private", askOnPr: true, prText: "is the CDN plan dropped?" },
          q2: { answer: "", askOnPr: true, prText: "   " },
        },
      }),
      "abc123",
    );
    expect(built.payload.body).toBe(
      "A couple of things.\n\nis the CDN plan dropped?\n\n`web/other.ts:3` - not in this PR",
    );
    expect(built.payload.body).not.toMatch(/private/);
  });

  it("sends replies apart from the inline comments", () => {
    const built = buildReview(
      COMMENTS,
      [],
      files,
      state({ comments: { reply: { status: "approved" } } }),
      "abc123",
    );
    expect(built.replies).toEqual([
      { replyTo: 2468, path: "web/new.ts", line: 1, body: "still sending city?" },
    ]);
    expect(built.payload.comments).toEqual([]);
    expect(isEmpty(built)).toBe(false);
  });

  it("lists every line that mentions Claude, Anthropic or AI", () => {
    const built = buildReview(
      COMMENTS,
      [],
      files,
      state({
        summary: "Reviewed with Claude",
        comments: {
          inline: { status: "approved", body: "an AI suggested this" },
          reply: { status: "approved", body: "fine\nCo-Authored-By: someone" },
          range: { status: "approved", body: "rename these: maintain the API" },
        },
      }),
      "abc123",
    );
    expect(built.hits).toEqual([
      "review text: Reviewed with Claude",
      "web/middleware.ts:12: an AI suggested this",
      "reply at web/new.ts:1: Co-Authored-By: someone",
    ]);
  });

  it("lets a comment name Claude where the PR's own diff does, but never credit it", () => {
    const claudeFiles = parseDiff(
      DIFF.replace("const D = 5;", "const D = await runClaude(prompt);"),
    );
    expect(diffMentions(claudeFiles)).toEqual(new Set(["claude"]));
    const built = buildReview(
      COMMENTS.map((c) => place(c, claudeFiles)),
      [],
      claudeFiles,
      state({
        summary: "Looks fine apart from the token check",
        comments: {
          inline: { status: "approved", body: "could runClaude throw a typed error?" },
          reply: { status: "approved", body: "an AI suggested this\nGenerated with Claude" },
        },
      }),
      "abc123",
    );
    expect(built.hits).toEqual([
      "reply at web/new.ts:1: an AI suggested this",
      "reply at web/new.ts:1: Generated with Claude",
    ]);
  });

  it("flags an approved comment left empty", () => {
    const built = buildReview(
      COMMENTS,
      [],
      files,
      state({ comments: { inline: { status: "approved", body: "  " } } }),
      "abc123",
    );
    expect(built.problems).toEqual(["web/middleware.ts:12: the comment is empty"]);
  });
});

describe("the draft", () => {
  it("is the payload with the repo, the PR and the replies", () => {
    const built = buildReview(
      COMMENTS,
      [],
      files,
      state({ comments: { inline: { status: "approved" }, reply: { status: "approved" } } }),
      "abc123",
    );
    expect(draftReview(built, "acme/site", 7)).toEqual({
      repo: "acme/site",
      pr: 7,
      commit_id: "abc123",
      body: "",
      comments: [
        { path: "web/middleware.ts", line: 12, side: "RIGHT", body: "keep the old exclusions?" },
      ],
      replies: [{ replyTo: 2468, path: "web/new.ts", line: 1, body: "still sending city?" }],
    });
  });

  it("takes the repo from the PR's URL", () => {
    expect(repoFromUrl("https://github.com/acme/site/pull/7")).toBe("acme/site");
    expect(repoFromUrl("https://example.com/acme/site/pull/7")).toBeNull();
  });

  it("checks the same words as code-review's own check", () => {
    const any = (text: string) =>
      CREDIT.test(text) || Object.values(MENTIONS).some((m) => m.test(text));
    for (const ok of ["maintain", "said", "claimed"]) expect(any(ok)).toBe(false);
    for (const bad of ["Claude", "anthropic", "an AI", "LLM", "Generated with", "Co-Authored-By"]) {
      expect(any(bad)).toBe(true);
    }
  });
});

describe("the draft review's result file", () => {
  const base = {
    repo: "acme/site",
    pr: 7,
    reviewId: 99,
    nodeId: "PRR_1",
    url: "https://github.com/acme/site/pull/7#pullrequestreview-99",
    createdAt: "2026-11-06T10:00:00Z",
    commit_id: "abc",
    body: "Hi",
  };

  it("reads a draft, and a submitted one", () => {
    expect(parseDraftResult(JSON.stringify(base))).toMatchObject({ ...base, submitted: null });
    expect(
      parseDraftResult(
        JSON.stringify({ ...base, submitted: { event: "REQUEST_CHANGES", at: "t", url: "u" } }),
      )?.submitted,
    ).toEqual({ event: "REQUEST_CHANGES", at: "t", url: "u" });
  });

  it("ignores what isn't one", () => {
    expect(parseDraftResult(null)).toBeNull();
    expect(parseDraftResult("not json")).toBeNull();
    expect(parseDraftResult(JSON.stringify({ ...base, url: undefined }))).toBeNull();
    expect(
      parseDraftResult(JSON.stringify({ ...base, submitted: { event: "MERGE" } }))?.submitted,
    ).toBeNull();
  });

  it("lists the lines that mention Claude", () => {
    expect(attributionLines("Fine.\n  Generated with Claude  \nok", new Set())).toEqual([
      "Generated with Claude",
    ]);
    expect(
      attributionLines("Fine.\nask Claude\nGenerated with Claude", new Set(["claude"])),
    ).toEqual(["Generated with Claude"]);
  });
});
