import { describe, expect, it } from "vitest";
import { sha1Hex } from "./hash";
import { parseReport, splitFields } from "./report";

const REPORT = `**Verdict:** request-changes
**Ticket:** ABC-1 Make it better
**PR:** #7 Make it better by bob (https://github.com/acme/site/pull/7)

Adds the thing. Sort the matcher before merge.

## Must fix
- **Required:** matcher runs on everything. \`web/middleware.ts:288\`

## Suggested review comments

\`web/middleware.ts:288\`
this now runs middleware on every image - can we keep the old exclusions?

\`packages/a/b.tsx:10-23\`
could we use the third-parties one instead?
\`<GoogleTagManager gtmScriptUrl="/k8z3p/" />\`

\`b.tsx:3\` - small one - rename this

## Questions for you
- Was the CDN plan dropped? If it was, the middleware
  branch is the long-term setup.
  - ask on PR: is the vercel routing rule still the plan or is this it now?
- Which one does the client want?

---

# Details

## Acceptance criteria
1. done
`;

describe("parseReport", () => {
  it("reads the verdict and the summary", () => {
    const r = parseReport(REPORT);
    expect(r.verdict).toBe("request-changes");
    expect(r.summaryMarkdown).toMatch(/## Must fix/);
    expect(r.summaryMarkdown).not.toMatch(/Suggested review comments|Questions for you|Acceptance/);
  });

  it("reads comments, ranges, code lines and same-line text", () => {
    const { comments } = parseReport(REPORT);
    expect(comments.map((c) => [c.path, c.start, c.line])).toEqual([
      ["web/middleware.ts", null, 288],
      ["packages/a/b.tsx", 10, 23],
      ["b.tsx", null, 3],
    ]);
    expect(comments[1].body).toBe(
      'could we use the third-parties one instead?\n`<GoogleTagManager gtmScriptUrl="/k8z3p/" />`',
    );
    expect(comments[2].body).toBe("small one - rename this");
  });

  it("reads questions with wrapped text and ask on PR", () => {
    const { questions } = parseReport(REPORT);
    expect(questions).toHaveLength(2);
    expect(questions[0].text).toBe(
      "Was the CDN plan dropped? If it was, the middleware branch is the long-term setup.",
    );
    expect(questions[0].askOnPr).toBe(
      "is the vercel routing rule still the plan or is this it now?",
    );
    expect(questions[1].askOnPr).toBeNull();
  });

  it("keeps ids stable, and changes them when the text changes", () => {
    const a = parseReport(REPORT).comments[0].id;
    expect(parseReport(REPORT).comments[0].id).toBe(a);
    expect(parseReport(REPORT.replace("every image", "every file")).comments[0].id).not.toBe(a);
    expect(a).toMatch(/^[0-9a-f]{12}$/);
  });

  it("reads replies in an existing thread", () => {
    const md =
      "## Suggested review comments\n\n`web/a.ts:12` reply to 2468\nstill sending city - can we drop it?\n\n`web/b.ts:3`\nnew one\n";
    expect(parseReport(md).comments.map((c) => [c.path, c.line, c.replyTo, c.body])).toEqual([
      ["web/a.ts", 12, 2468, "still sending city - can we drop it?"],
      ["web/b.ts", 3, null, "new one"],
    ]);
  });

  it("reads a revised report without questions or a Details split", () => {
    const r = parseReport(
      "**Verdict:** approve\n\n## Discussed\n- fine\n\n## Suggested review comments\n\nnone\n",
    );
    expect(r.verdict).toBe("approve");
    expect(r.comments).toHaveLength(0);
    expect(r.questions).toHaveLength(0);
    expect(r.summaryMarkdown).toMatch(/## Discussed/);
  });

  it("skips the runner's leading field lines", () => {
    const r = parseReport(`status: done\nverdict: needs-discussion\n\n${REPORT}`);
    expect(r.fields).toEqual({ status: "done", verdict: "needs-discussion" });
    // The field wins over the Markdown's own line.
    expect(r.verdict).toBe("needs-discussion");
    expect(r.comments).toHaveLength(3);
    expect(r.markdown.startsWith("**Verdict:** request-changes")).toBe(true);
    expect(r.summaryMarkdown).not.toMatch(/^status:/m);
  });

  it("keeps an incomplete status with its reason", () => {
    const { fields } = splitFields("status: incomplete: no diff\nverdict: \n\n**Verdict:** x\n");
    expect(fields.status).toBe("incomplete: no diff");
    expect(fields.verdict).toBe("");
    expect(
      parseReport("status: incomplete: no diff\nverdict:\n\n**Verdict:** approve\n").verdict,
    ).toBe("approve");
  });

  it("leaves a report with no field lines alone", () => {
    expect(splitFields(REPORT)).toEqual({ fields: {}, body: REPORT });
  });
});

describe("sha1Hex", () => {
  it("matches known digests", () => {
    expect(sha1Hex("abc")).toBe("a9993e364706816aba3e25717850c26c9cd0d89d");
    expect(sha1Hex("")).toBe("da39a3ee5e6b4b0d3255bfef95601890afd80709");
    expect(sha1Hex("a".repeat(1000))).toBe("291e9a6c66994949b57ba5e650361e98fc36b1ba");
    expect(sha1Hex("é")).toBe("bf15be717ac1b080b4f1c456692825891ff5073d");
  });
});
