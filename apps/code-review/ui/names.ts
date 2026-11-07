// Report names, paths in the App's data folder, targets and verdicts.

import type { AppFileEntry } from "@/lib/ipc";
import type { CommentState, Question, QuestionState, ReviewState } from "./types";

/** The runner agent the App runs, and its outputs. */
export const AGENT_ID = "code-review";
/** The review agent's voice guide (in its folder): the chat's suggested wording follows it too. */
export const VOICE_GUIDE = "skills/review-comments.md";
/** The publish tool, as the App's `tools` names it. */
export const POST_REVIEW = { projectId: "code-review", toolId: "post-review" };
/** The tool that submits a draft review, as the App's `tools` names it. */
export const SUBMIT_REVIEW = { projectId: "code-review", toolId: "submit-review" };

export interface ReportName {
  name: string;
  owner: string;
  repo: string;
  /** `owner/repo`. */
  slug: string;
  /** The ticket key, or `NOTICKET-<n>` for a PR with no ticket. */
  key: string;
  noTicket: boolean;
  pr: number;
}

const NAME = /^(.+?)__(.+)-([A-Za-z][A-Za-z0-9]*-\d+)-pr(\d+)$/;

/** `owner__repo-KEY-pr<n>`, as the runner names a pull request's report. */
export function parseReportName(name: string): ReportName | null {
  const m = NAME.exec(name);
  if (!m) return null;
  const key = m[3].toUpperCase();
  return {
    name,
    owner: m[1],
    repo: m[2],
    slug: `${m[1]}/${m[2]}`,
    key,
    noTicket: key.startsWith("NOTICKET-"),
    pr: Number(m[4]),
  };
}

/** `ABC-123` or `PR #7` when it has no ticket. */
export function reportLabel(r: ReportName): string {
  return r.noTicket ? `PR #${r.pr}` : r.key;
}

export interface ReportEntry extends ReportName {
  /** Seconds since 1970. */
  modified: number;
  /** Earlier rounds kept as `<name>.roundN.md`, oldest first. */
  rounds: number[];
}

/**
 * The reports in the agent's `reports/` listing, newest first: each
 * `<name>.md`, with its earlier rounds. Copies kept before a revise, and
 * files that aren't a pull request's report, are left out.
 */
export function reportEntries(entries: AppFileEntry[]): ReportEntry[] {
  const rounds = new Map<string, number[]>();
  const reports: { name: string; modified: number }[] = [];
  for (const e of entries) {
    if (e.isDir || !e.name.endsWith(".md") || e.name.endsWith(".before-revise.md")) continue;
    const base = e.name.slice(0, -".md".length);
    const round = /^(.+)\.round(\d+)$/.exec(base);
    if (round) rounds.set(round[1], [...(rounds.get(round[1]) ?? []), Number(round[2])]);
    else reports.push({ name: base, modified: e.modified });
  }
  return reports
    .flatMap((r) => {
      const parsed = parseReportName(r.name);
      return parsed
        ? [
            {
              ...parsed,
              modified: r.modified,
              rounds: (rounds.get(r.name) ?? []).sort((a, b) => a - b),
            },
          ]
        : [];
    })
    .sort((a, b) => b.modified - a.modified || a.name.localeCompare(b.name));
}

/** A run's target in parts: `ABC-123`, `pr456`, `ABC-123 pr456` or `NOTICKET-456`. */
export function parseTarget(target: string): { key: string | null; pr: number | null } {
  let key: string | null = null;
  let pr: number | null = null;
  for (const word of target.trim().split(/[\s,]+/)) {
    const up = word.toUpperCase();
    const pull = /^(?:PR#?|NOTICKET-)(\d+)$/.exec(up);
    if (pull) pr = Number(pull[1]);
    else if (/^[A-Z][A-Z0-9]*-\d+$/.test(up)) key = up;
  }
  return { key, pr };
}

/** The target that names this report's PR exactly, for Revise and Re-review. */
export function targetFor(r: Pick<ReportName, "key" | "noTicket" | "pr">): string {
  return r.noTicket ? `pr${r.pr}` : `${r.key} pr${r.pr}`;
}

/** Whether a run's target is about this report's PR: it names the PR, or (with no PR) its key. */
export function targetNames(
  target: string,
  r: Pick<ReportName, "key" | "noTicket" | "pr">,
): boolean {
  const t = parseTarget(target);
  if (t.pr !== null) return t.pr === r.pr && (t.key === null || t.key === r.key);
  return !r.noTicket && t.key === r.key;
}

export const statePath = (name: string, sha: string) =>
  `state/${name}.${(sha.trim() || "unknown").slice(0, 12)}.json`;
export const discussedPath = (name: string) => `discussed/${name}.md`;
export const draftPath = (name: string) => `drafts/${name}.json`;
/** What code-review's `post-review.ts` writes beside the draft once it's on GitHub. */
export const draftResultPath = (name: string) => `drafts/${name}.result.json`;

/**
 * A waiting PR as a report would name it: its ticket key, or `NOTICKET-<n>`
 * as the runner names a PR with no ticket.
 */
export function pullName(
  ticketKey: string | null,
  pr: number,
): Pick<ReportName, "key" | "noTicket" | "pr"> {
  return ticketKey
    ? { key: ticketKey.toUpperCase(), noTicket: false, pr }
    : { key: `NOTICKET-${pr}`, noTicket: true, pr };
}

/** The target that reviews a waiting PR: `<KEY> pr<n>`, or `pr<n>` with no ticket. */
export function pullTarget(ticketKey: string | null, pr: number): string {
  return targetFor(pullName(ticketKey, pr));
}

/**
 * The report of a PR in `owner/name`: the one under its ticket key (or
 * `NOTICKET-<n>`) if there is one, else the newest report of that PR.
 */
export function reportForPull<T extends ReportName>(
  reports: T[],
  slug: string,
  ticketKey: string | null,
  pr: number,
): T | null {
  const want = slug.toLowerCase();
  const mine = reports.filter((r) => r.slug.toLowerCase() === want && r.pr === pr);
  const key = pullName(ticketKey, pr).key;
  return mine.find((r) => r.key === key) ?? mine[0] ?? null;
}

/** The colour a verdict's badge takes: approve-ish, changes-ish or anything else. */
export function verdictVariant(verdict: string): "success" | "warning" | "default" {
  const v = verdict.toLowerCase();
  if (/change|reject|block/.test(v)) return "warning";
  if (/approve|lgtm/.test(v)) return "success";
  return "default";
}

export function emptyState(): ReviewState {
  return { comments: {}, questions: {}, summary: "", pushed: null };
}

const STATUSES: CommentState["status"][] = ["pending", "approved", "skipped"];

/** A state file's text, keeping only the fields the App sets. */
export function readState(text: string | null | undefined): ReviewState {
  const state = emptyState();
  if (!text) return state;
  let raw: unknown;
  try {
    raw = JSON.parse(text);
  } catch {
    return state;
  }
  if (!raw || typeof raw !== "object") return state;
  const r = raw as Partial<Record<keyof ReviewState, unknown>>;
  for (const [id, c] of Object.entries(
    (r.comments ?? {}) as Record<string, Partial<CommentState>>,
  )) {
    if (!c || !STATUSES.includes(c.status as CommentState["status"])) continue;
    const entry: CommentState = { status: c.status as CommentState["status"] };
    if (typeof c.body === "string") entry.body = c.body;
    if (Number.isInteger(c.line) && (c.line as number) > 0) entry.line = c.line;
    state.comments[id] = entry;
  }
  for (const [id, q] of Object.entries(
    (r.questions ?? {}) as Record<string, Partial<QuestionState>>,
  )) {
    state.questions[id] = {
      answer: String(q?.answer ?? ""),
      askOnPr: q?.askOnPr === true,
      prText: String(q?.prText ?? ""),
    };
  }
  state.summary = typeof r.summary === "string" ? r.summary : "";
  const pushed = r.pushed as ReviewState["pushed"] | undefined;
  if (pushed && typeof pushed.at === "string" && typeof pushed.runId === "string") {
    state.pushed = { at: pushed.at, runId: pushed.runId };
  }
  return state;
}

export function writeState(state: ReviewState): string {
  return JSON.stringify(state, null, 2) + "\n";
}

export const commentState = (state: ReviewState, id: string): CommentState =>
  state.comments[id] ?? { status: "pending" };

export const questionState = (state: ReviewState, q: Question): QuestionState =>
  state.questions[q.id] ?? { answer: "", askOnPr: false, prText: q.askOnPr ?? "" };
