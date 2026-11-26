// Build the draft review from what the user approved. Ported from
// code-review's `ui/github.ts` (`buildReview`, `CREDIT` and `MENTIONS`): keep both in
// step with it, since its `post-review.ts` checks the same thing again before
// anything reaches GitHub.

import { commentableLines, findFile } from "./diff";
import type {
  DiffFile,
  DraftResult,
  DraftReview,
  ReviewEvent,
  PlacedComment,
  Question,
  ReviewPayload,
  ReviewReply,
  ReviewState,
} from "./types";

// Nothing that leaves the laptop may credit Claude, Anthropic or AI with the
// writing. A review may name them only where the PR's own diff does (code that
// calls Claude is reviewed in its own words); the phrases that credit a tool
// are refused everywhere. Keep this in step with code-review's ui/github.ts,
// whose post-review.ts and submit-review.ts check the same against the PR's
// diff before anything reaches GitHub. The words match jira-pickup's
// agent-pickup.sh, which allows none of them.
export const CREDIT = /co-authored-by|generated with/i;
export const MENTIONS = {
  claude: /claude/i,
  anthropic: /anthropic/i,
  ai: /\bai\b/i,
  llm: /\bllm\b/i,
} as const;
export type Mention = keyof typeof MENTIONS;

/** The words of MENTIONS that `text` uses: what a review of it may use too. */
export function mentionsIn(text: string): Set<Mention> {
  return new Set((Object.keys(MENTIONS) as Mention[]).filter((word) => MENTIONS[word].test(text)));
}

/** The words of MENTIONS the PR's diff uses, in its paths or lines. */
export function diffMentions(files: DiffFile[]): Set<Mention> {
  const text = files
    .flatMap((f) => [f.path, f.oldPath, ...f.hunks.flatMap((h) => h.rows.map((r) => r.text))])
    .join("\n");
  return mentionsIn(text);
}

/**
 * The lines of `text` that would credit Claude, Anthropic or AI, or name them
 * where the PR doesn't (`allowed` is what its diff names), trimmed.
 */
export function attributionLines(text: string, allowed: ReadonlySet<Mention>): string[] {
  const flagged = (line: string) =>
    CREDIT.test(line) ||
    (Object.keys(MENTIONS) as Mention[]).some((w) => !allowed.has(w) && MENTIONS[w].test(line));
  return text
    .split("\n")
    .filter(flagged)
    .map((line) => line.trim());
}

export interface Built {
  payload: ReviewPayload;
  /** Replies under existing comments, added to the draft after it's created. */
  replies: ReviewReply[];
  /** Approved comments that can't be sent yet, e.g. a moved line not confirmed. */
  problems: string[];
  /** Lines that would credit Claude, Anthropic or AI, or name them where the PR doesn't. */
  hits: string[];
}

export function buildReview(
  comments: PlacedComment[],
  questions: Question[],
  files: DiffFile[],
  state: ReviewState,
  headSha: string,
): Built {
  const problems: string[] = [];
  const inline: ReviewPayload["comments"] = [];
  const offDiff: string[] = [];
  const replies: ReviewReply[] = [];

  for (const c of comments) {
    const s = state.comments[c.id];
    if (s?.status !== "approved") continue;
    const body = (s.body ?? c.body).trim();
    if (!body) {
      problems.push(`${c.path}:${c.line}: the comment is empty`);
      continue;
    }
    if (c.replyTo !== null) {
      replies.push({ replyTo: c.replyTo, path: c.path, line: c.line, body });
      continue;
    }
    if (c.placement.kind === "summary") {
      offDiff.push(`\`${c.path}:${c.line}\` - ${body}`);
      continue;
    }

    const file = findFile(files, c.path);
    const lines = file ? commentableLines(file) : new Map<number, number>();
    let line = c.placement.line;
    let start = c.placement.kind === "inline" ? c.placement.start : null;
    if (s.line !== undefined && s.line !== line) {
      line = s.line;
      start = null;
    } else if (c.placement.kind === "moved" && s.line === undefined) {
      problems.push(`${c.path}:${c.line}: confirm which changed line it goes on`);
      continue;
    }
    if (!lines.has(line) || !c.diffPath) {
      problems.push(`${c.path}:${line}: that line isn't in the diff`);
      continue;
    }

    const entry: ReviewPayload["comments"][number] = {
      path: c.diffPath,
      line,
      side: "RIGHT",
      body,
    };
    if (start !== null) {
      entry.start_line = start;
      entry.start_side = "RIGHT";
    }
    inline.push(entry);
  }

  const asked = questions
    .map((q) => state.questions[q.id])
    .filter((q) => q?.askOnPr && q.prText.trim())
    .map((q) => q.prText.trim());
  const body = [state.summary.trim(), ...asked, ...offDiff].filter(Boolean).join("\n\n");

  const allowed = diffMentions(files);
  const hits: string[] = [];
  const check = (where: string, text: string) => {
    for (const line of attributionLines(text, allowed)) hits.push(`${where}: ${line}`);
  };
  check("review text", body);
  for (const c of inline) check(`${c.path}:${c.line}`, c.body);
  for (const r of replies) check(`reply at ${r.path}:${r.line}`, r.body);

  return { payload: { commit_id: headSha, body, comments: inline }, replies, problems, hits };
}

/** `owner/name` from a PR's URL (`https://github.com/owner/name/pull/7`). */
export function repoFromUrl(url: string): string | null {
  const m = /^https:\/\/github\.com\/([^/\s]+)\/([^/\s]+)\/pull\/\d+/.exec(url);
  return m ? `${m[1]}/${m[2]}` : null;
}

/** Whether there's anything to post. */
export function isEmpty(built: Built): boolean {
  return !built.payload.body && built.payload.comments.length === 0 && built.replies.length === 0;
}

/** What `drafts/<name>.json` holds, for code-review's `post-review.ts`. */
export function draftReview(built: Built, repo: string, pr: number): DraftReview {
  return { repo, pr, ...built.payload, replies: built.replies };
}

export const REVIEW_EVENTS: { value: ReviewEvent; label: string }[] = [
  { value: "COMMENT", label: "Comment" },
  { value: "APPROVE", label: "Approve" },
  { value: "REQUEST_CHANGES", label: "Request changes" },
];

export const eventLabel = (event: ReviewEvent): string =>
  REVIEW_EVENTS.find((e) => e.value === event)?.label ?? event;

const isEvent = (v: unknown): v is ReviewEvent => REVIEW_EVENTS.some((e) => e.value === v);

/**
 * `drafts/<name>.result.json`, written by code-review's `post-review.ts` once
 * the draft is on GitHub (and by its `submit-review.ts` once submitted), or
 * `null` when it's missing or can't be read.
 */
export function parseDraftResult(text: string | null | undefined): DraftResult | null {
  if (!text) return null;
  let raw: unknown;
  try {
    raw = JSON.parse(text);
  } catch {
    return null;
  }
  if (!raw || typeof raw !== "object") return null;
  const r = raw as Record<string, unknown>;
  if (typeof r.url !== "string" || !r.url) return null;
  const str = (v: unknown) => (typeof v === "string" ? v : "");
  const s = r.submitted as Record<string, unknown> | null | undefined;
  return {
    repo: str(r.repo),
    pr: Number(r.pr) || 0,
    reviewId: Number(r.reviewId) || 0,
    nodeId: str(r.nodeId),
    url: r.url,
    createdAt: str(r.createdAt),
    commit_id: str(r.commit_id),
    body: str(r.body),
    submitted:
      s && typeof s === "object" && isEvent(s.event)
        ? { event: s.event, at: str(s.at), url: str(s.url) || r.url }
        : null,
  };
}

/**
 * The result file's text with its review text replaced, every other field
 * kept as `post-review.ts` wrote it: `submit-review.ts` submits the draft with
 * the result's `body`, so this is how the text is changed before submitting.
 */
export function withDraftBody(text: string, body: string): string {
  const raw: unknown = JSON.parse(text);
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) {
    throw new Error("The draft's result file isn't a JSON object.");
  }
  return `${JSON.stringify({ ...raw, body }, null, 2)}\n`;
}
