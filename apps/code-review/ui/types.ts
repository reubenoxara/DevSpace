// Types for the code review App, ported from code-review's `ui/types.ts`.

/** A suggested review comment as the report has it. */
export interface SuggestedComment {
  id: string;
  path: string;
  /** First line of a `path:start-end` range, or null for a single line. */
  start: number | null;
  line: number;
  body: string;
  /** A reply in an existing thread: the id of the comment it answers. */
  replyTo: number | null;
}

/** Where a comment can go on GitHub, which only allows lines in the diff. */
export type Placement =
  | { kind: "inline"; line: number; start: number | null }
  | { kind: "moved"; line: number; from: number }
  | { kind: "summary"; reason: string };

export interface PlacedComment extends SuggestedComment {
  /** The path as it appears in the diff (the report may use a bare file name). */
  diffPath: string | null;
  placement: Placement;
}

export interface Question {
  id: string;
  text: string;
  /** The same question in the user's voice, for the PR, if the report has one. */
  askOnPr: string | null;
}

export interface Section {
  heading: string;
  level: number;
  body: string;
}

export interface ParsedReport {
  /** The `field: value` lines the runner's report starts with (`status`, `verdict`). */
  fields: Record<string, string>;
  verdict: string;
  sections: Section[];
  comments: SuggestedComment[];
  questions: Question[];
  /** The report's top half without the two sections the page shows as cards. */
  summaryMarkdown: string;
  /** The report without its field lines. */
  markdown: string;
}

export type RowKind = "add" | "del" | "ctx";

export interface DiffRow {
  kind: RowKind;
  old: number | null;
  new: number | null;
  text: string;
}

export interface DiffHunk {
  header: string;
  rows: DiffRow[];
}

export interface DiffFile {
  path: string;
  oldPath: string;
  status: "added" | "deleted" | "modified" | "renamed";
  binary: boolean;
  hunks: DiffHunk[];
}

export type CommentStatus = "pending" | "approved" | "skipped";

export interface CommentState {
  status: CommentStatus;
  /** The edited comment, if the user changed it. */
  body?: string;
  /** The line the user confirmed, for a moved comment. */
  line?: number;
}

export interface QuestionState {
  /** Private answer, saved to the discussed notes. */
  answer: string;
  askOnPr: boolean;
  prText: string;
}

/**
 * The decisions for one round of a report, kept in the App's data folder as
 * `state/<name>.<sha12>.json`.
 */
export interface ReviewState {
  comments: Record<string, CommentState>;
  questions: Record<string, QuestionState>;
  /** The review's own text, above any questions asked on the PR. */
  summary: string;
  /** When a draft review was created from it, by the post-review run. */
  pushed: { at: string; runId: string } | null;
}

/** A reply added to the draft under an existing comment. */
export interface ReviewReply {
  replyTo: number;
  path: string;
  line: number;
  body: string;
}

/** The review as GitHub's create-review call takes it. */
export interface ReviewPayload {
  commit_id: string;
  body: string;
  comments: {
    path: string;
    line: number;
    side: "RIGHT";
    start_line?: number;
    start_side?: "RIGHT";
    body: string;
  }[];
}

/** What `drafts/<name>.json` holds: the input of code-review's `post-review.ts`. */
export interface DraftReview extends ReviewPayload {
  /** `owner/name`. */
  repo: string;
  pr: number;
  replies: ReviewReply[];
}

export type ReviewEvent = "COMMENT" | "APPROVE" | "REQUEST_CHANGES";

/**
 * `drafts/<name>.result.json`: what code-review's `post-review.ts` wrote once
 * the draft review was on GitHub, with `submitted` once `submit-review.ts`
 * has submitted it.
 */
export interface DraftResult {
  /** `owner/name`. */
  repo: string;
  pr: number;
  reviewId: number;
  nodeId: string;
  /** The draft review on GitHub. */
  url: string;
  createdAt: string;
  commit_id: string;
  /** The review text that will be submitted with it. */
  body: string;
  submitted: { event: ReviewEvent; at: string; url: string } | null;
}

/** One comment in the PR's review threads, as the runner saves them. */
export interface ThreadComment {
  id: number;
  in_reply_to_id: number | null;
  user: string;
  path: string;
  line: number | null;
  original_line: number | null;
  side: string | null;
  diff_hunk: string | null;
  body: string;
  created_at: string;
  /** Whether its thread is resolved, or no longer on the current code, when GitHub said. */
  thread_resolved?: boolean;
  thread_outdated?: boolean;
  /** Its images, downloaded by the runner: files in the agent's `pulls/`. */
  images?: string[];
}

/** `pulls/<name>.json`: `gh pr view`'s fields the App reads, and the review threads. */
export interface PullRequest {
  number: number;
  url: string;
  title: string;
  body: string;
  author: { login: string } | null;
  baseRefName: string;
  headRefName: string;
  headRefOid: string;
  isDraft?: boolean;
  state?: string;
  comments?: { author: { login: string } | null; body: string; createdAt: string }[];
  reviews?: {
    author: { login: string } | null;
    body: string;
    state: string;
    submittedAt: string | null;
  }[];
  review_threads?: ThreadComment[];
  /** The user's own GitHub login, as `gh` reads: their comments are "you". */
  viewer?: string | null;
}
