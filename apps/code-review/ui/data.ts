// What the code review App reads: the agent's reports and PR files, and its
// own decisions and notes.
import { useMemo } from "react";
import { useMutation, useQueries, useQuery, useQueryClient } from "@tanstack/react-query";
import { ipc, type AppSummary, type InputValue, type Run, type WaitingPulls } from "@/lib/ipc";
import { isActive } from "@/features/runs/queries";
import {
  agentTool,
  appKeys,
  useAgentOutput,
  useAgentOutputs,
  useAppFile,
  useAppFiles,
  useAppRuns,
  useStartAppRun,
} from "@/apps/kit/queries";
import { parseDiff, place } from "./diff";
import {
  AGENT_ID,
  discussedPath,
  draftResultPath,
  parseTarget,
  readState,
  reportEntries,
  statePath,
  targetNames,
  type ReportEntry,
  type ReportName,
} from "./names";
import { parseReport } from "./report";
import { parseDraftResult } from "./review";
import type { PullRequest, ThreadComment } from "./types";

/** `pulls/<name>.json`, or `null` when it's missing or can't be read. */
export function parsePull(text: string | null | undefined): PullRequest | null {
  if (!text) return null;
  try {
    const raw = JSON.parse(text) as Partial<PullRequest> | null;
    if (!raw || typeof raw !== "object") return null;
    return {
      number: Number(raw.number) || 0,
      url: typeof raw.url === "string" ? raw.url : "",
      title: typeof raw.title === "string" ? raw.title : "",
      body: typeof raw.body === "string" ? raw.body : "",
      author: raw.author && typeof raw.author.login === "string" ? raw.author : null,
      baseRefName: typeof raw.baseRefName === "string" ? raw.baseRefName : "",
      headRefName: typeof raw.headRefName === "string" ? raw.headRefName : "",
      headRefOid: typeof raw.headRefOid === "string" ? raw.headRefOid : "",
      isDraft: raw.isDraft === true,
      state: typeof raw.state === "string" ? raw.state : undefined,
      comments: Array.isArray(raw.comments) ? raw.comments : [],
      reviews: Array.isArray(raw.reviews) ? raw.reviews : [],
      review_threads: Array.isArray(raw.review_threads) ? raw.review_threads : [],
      viewer: typeof raw.viewer === "string" ? raw.viewer : null,
    };
  } catch {
    return null;
  }
}

/** The agent's reports, newest first. */
export function useReports(app: AppSummary) {
  const list = useAgentOutputs(app, AGENT_ID, "reports");
  const reports = useMemo(() => reportEntries(list.data ?? []), [list.data]);
  return { ...list, reports };
}

/**
 * Who opened each report's PR, by report name: a login, or `null` when its `pulls/<name>.json`
 * doesn't say. A report whose PR hasn't been read yet isn't in the map. The rows read the same
 * files, so this asks for nothing more.
 */
export function useReportAuthors(app: AppSummary, reports: ReportEntry[]) {
  const logins = useQueries({
    queries: reports.map((r) => ({
      queryKey: appKeys.agentFile(app, AGENT_ID, `pulls/${r.name}.json`),
      queryFn: () => ipc.readAgentOutput(app.projectId, app.id, AGENT_ID, `pulls/${r.name}.json`),
      select: (file: { text: string } | null) => parsePull(file?.text)?.author?.login ?? null,
    })),
  });
  const authors = new Map<string, string | null>();
  reports.forEach((r, i) => {
    const login = logins[i]?.data;
    if (login !== undefined) authors.set(r.name, login);
  });
  return authors;
}

/** One report's list row: its verdict, PR title and how far its decisions got. */
export function useReportSummary(app: AppSummary, name: string) {
  const report = useAgentOutput(app, AGENT_ID, `reports/${name}.md`);
  const pull = useAgentOutput(app, AGENT_ID, `pulls/${name}.json`);
  const sha = useAgentOutput(app, AGENT_ID, `pulls/${name}.sha`);
  const shaText = sha.data?.text.trim() ?? "";
  const state = useAppFile(app, statePath(name, shaText), sha.isSuccess);
  return useMemo(() => {
    const parsed = report.data ? parseReport(report.data.text) : null;
    const decisions = state.data ? readState(state.data.text) : null;
    const statuses = (parsed?.comments ?? []).map((c) => decisions?.comments[c.id]?.status);
    return {
      loading: report.isPending || pull.isPending,
      verdict: parsed?.verdict ?? null,
      title: parsePull(pull.data?.text)?.title ?? null,
      comments: parsed?.comments.length ?? 0,
      approved: statuses.filter((s) => s === "approved").length,
      pending: statuses.filter((s) => s === undefined || s === "pending").length,
      hasState: !!decisions,
    };
  }, [report.data, report.isPending, pull.data, pull.isPending, state.data]);
}

/**
 * Everything a report's page shows for one round: the report, the PR and its
 * diff, the commit it reviewed, the decisions and the discussed notes.
 * Earlier rounds have their report, commit and decisions only.
 */
export function useReportData(app: AppSummary, name: string, round: number, latest: boolean) {
  const reportPath = latest ? `reports/${name}.md` : `reports/${name}.round${round}.md`;
  const shaPath = latest ? `pulls/${name}.sha` : `pulls/${name}.round${round}.sha`;
  const report = useAgentOutput(app, AGENT_ID, reportPath);
  const sha = useAgentOutput(app, AGENT_ID, shaPath);
  const pull = useAgentOutput(app, AGENT_ID, `pulls/${name}.json`);
  const diff = useAgentOutput(app, AGENT_ID, `pulls/${name}.diff`, latest);
  const since = useAgentOutput(app, AGENT_ID, `pulls/${name}.since.diff`, latest);
  const shaText = sha.data?.text.trim() ?? "";
  const state = useAppFile(app, statePath(name, shaText), sha.isSuccess);
  const discussed = useAppFile(app, discussedPath(name));

  const parsed = useMemo(() => (report.data ? parseReport(report.data.text) : null), [report.data]);
  const files = useMemo(() => parseDiff(diff.data?.text ?? ""), [diff.data]);
  const sinceFiles = useMemo(() => (since.data ? parseDiff(since.data.text) : null), [since.data]);
  const pr = useMemo(() => parsePull(pull.data?.text), [pull.data]);
  const placed = useMemo(
    () => (parsed ? parsed.comments.map((c) => place(c, files)) : []),
    [parsed, files],
  );
  const threads = useMemo(() => {
    const byId = new Map<number, ThreadComment>();
    for (const c of pr?.review_threads ?? []) byId.set(c.id, c);
    return byId;
  }, [pr]);

  const queries = [report, sha, pull, diff, since, state, discussed];
  return {
    pending: queries.some((q) => q.isPending && q.fetchStatus !== "idle"),
    error: queries.find((q) => q.error)?.error ?? null,
    /** The round's report under the agent's `out/`, e.g. `reports/<name>.md`. */
    reportPath,
    report: parsed,
    sha: shaText,
    statePath: statePath(name, shaText),
    stateFile: state.data ?? null,
    discussed: discussed.data ?? null,
    pr,
    files,
    sinceFiles,
    placed,
    threads,
  };
}

/** The agent's runs on this report's PR, newest first, and the one going now if any. */
export function useReportRuns(app: AppSummary, r: ReportName) {
  const tool = agentTool(app, AGENT_ID);
  const runs = useAppRuns(app, tool, { search: r.noTicket ? `pr${r.pr}` : r.key });
  const mine = useMemo(
    () => (runs.data ?? []).filter((run) => targetNames(String(run.inputs.params.target ?? ""), r)),
    [runs.data, r],
  );
  return {
    tool,
    isPending: runs.isPending && !!tool,
    runs: mine,
    active: mine.find(isActive) ?? null,
    /** The client its last run used, for Revise and Re-review. */
    client: mine.map(runClient).find(Boolean) ?? null,
  };
}

/** The client a run was started for. */
export function runClient(run: Run): string | null {
  const param = run.inputs.params.client;
  return run.client ?? (typeof param === "string" && param ? param : null);
}

/**
 * The draft review `post-review.ts` made for this report, from
 * `drafts/<name>.result.json`; `result` is `null` until there's one.
 */
export function useDraftResult(app: AppSummary, name: string) {
  const file = useAppFile(app, draftResultPath(name));
  const result = useMemo(() => parseDraftResult(file.data?.text), [file.data]);
  return { ...file, result };
}

export type StartReview = {
  client: string;
  target: string;
  env: Record<string, InputValue>;
};

/**
 * Starts the agent on a client's repo and a target, with the discussed notes
 * of the PR it names when there's one report it can be. Start a review and
 * the waiting list both start reviews this way.
 */
export function useStartReview(app: AppSummary) {
  const tool = agentTool(app, AGENT_ID);
  const start = useStartAppRun(app);
  const { reports } = useReports(app);
  const discussed = useAppFiles(app, "discussed");

  /** The discussed notes for the PR the target names, when there's one report it can be. */
  const notesFor = async (target: string): Promise<string | null> => {
    const t = parseTarget(target);
    if (t.pr === null) return null;
    const names = reports
      .filter((r) => r.pr === t.pr && (t.key === null || r.key === t.key))
      .map((r) => r.name)
      .filter((n) => (discussed.data ?? []).some((f) => f.name === `${n}.md`));
    if (names.length !== 1) return null;
    return ipc.appFilePath(app.projectId, app.id, discussedPath(names[0]));
  };

  const startReview = async ({ client, target, env }: StartReview): Promise<Run> => {
    if (!tool) throw new Error("The code-review agent wasn't found.");
    let notes: string | null = null;
    try {
      notes = await notesFor(target);
    } catch {
      // No notes then: the review runs without them.
    }
    return start.mutateAsync({
      tool,
      inputs: { params: { client, target, ...(notes ? { in_notes: notes } : {}) }, env },
    });
  };

  return { tool, startReview, isPending: start.isPending };
}

const waitingKey = ["code-review", "waiting"] as const;

/**
 * The PRs waiting on the user's review in the client repos. DevSpace keeps
 * them for 5 minutes; `refresh` reads them from GitHub again.
 */
export function useWaitingPulls() {
  const client = useQueryClient();
  const query = useQuery({
    queryKey: waitingKey,
    queryFn: () => ipc.waitingPullRequests(false),
  });
  const refresh = useMutation({
    mutationFn: () => ipc.waitingPullRequests(true),
    onSuccess: (data: WaitingPulls) => client.setQueryData(waitingKey, data),
  });
  return { ...query, refresh };
}
