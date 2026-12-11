import { useId, useState, type FormEvent, type ReactNode } from "react";
import { Link, useNavigate } from "react-router";
import { FileSearch, GitPullRequest, Play, RefreshCw, SearchX, Settings2 } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import { Checkbox } from "@/components/ui/checkbox";
import { EmptyState } from "@/components/ui/empty-state";
import { Input } from "@/components/ui/input";
import { Page } from "@/components/ui/page";
import { Skeleton } from "@/components/ui/skeleton";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import { toast } from "@/components/ui/toast-store";
import {
  ipc,
  type AppSummary,
  type InputValue,
  type Project,
  type Run,
  type Tool,
  type WaitingPull,
  type WaitingRepo,
} from "@/lib/ipc";
import { useTool } from "@/lib/queries";
import { ClaudeFields } from "@/features/runs/InputFields";
import { CLAUDE_INPUTS, formatDateTime, formatRelative } from "@/features/runs/format";
import { useLastInputs } from "@/features/runs/queries";
import { useNow } from "@/features/runs/useNow";
import { ClientPicker } from "@/apps/kit/ClientPicker";
import { scopedProject } from "@/features/client-scope/scope";
import { useCurrentApp } from "@/apps/kit/context";
import {
  agentTool,
  inputErrors,
  useAgentOutput,
  useAppRuns,
  type ToolRef,
} from "@/apps/kit/queries";
import { RunLine } from "@/apps/kit/RunLine";
import {
  runClient,
  useReportAuthors,
  useReports,
  useReportSummary,
  useStartReview,
  useWaitingPulls,
  type StartReview,
} from "./data";
import { ReviewFilters } from "./ReviewFilters";
import {
  filterReports,
  filterWaiting,
  isFiltering,
  useReviewFilter,
  type ReviewFilter,
} from "./filter";
import {
  AGENT_ID,
  pullName,
  pullTarget,
  reportForPull,
  reportLabel,
  targetFor,
  targetNames,
  verdictVariant,
  type ReportEntry,
} from "./names";

/** The code review App's first page: start a review, what's going, and the reports. */
export function ReviewsPage() {
  const app = useCurrentApp();
  const tool = agentTool(app, AGENT_ID);
  const [filter, setFilter] = useReviewFilter();
  if (!tool) {
    return (
      <Page title={app.name}>
        <EmptyState
          icon={SearchX}
          title="The code-review agent wasn't found"
          description="This App runs the runner agent in agents/code-review. Check the Apps page for what's wrong."
          action={
            <Button asChild variant="primary">
              <Link to="/apps">Back to Apps</Link>
            </Button>
          }
        />
      </Page>
    );
  }
  return (
    <Page title={app.name} description={app.description ?? undefined}>
      <div className="flex flex-col gap-10">
        <StartReview app={app} tool={tool} />
        <Going app={app} tool={tool} />
        <Filtered app={app} tool={tool} filter={filter} onFilter={setFilter} />
      </div>
    </Page>
  );
}

function Section({
  title,
  id,
  aside,
  children,
}: {
  title: string;
  id: string;
  aside?: ReactNode;
  children: ReactNode;
}) {
  return (
    <section aria-labelledby={id} className="flex flex-col gap-3">
      <div className="flex items-center gap-2">
        <h2 id={id} className="text-base font-semibold tracking-tight">
          {title}
        </h2>
        {aside}
      </div>
      {children}
    </section>
  );
}

function StartReview({ app, tool }: { app: AppSummary; tool: ToolRef }) {
  const found = useTool(tool.projectId, tool.toolId);
  const last = useLastInputs(tool.projectId, tool.toolId);
  if (found.isPending || last.isPending) {
    return <Skeleton className="h-48 w-full" aria-busy="true" />;
  }
  if (!found.project || !found.tool) return null;
  const client = last.data?.params.client;
  return (
    <StartForm
      app={app}
      project={found.project}
      tool={found.tool}
      initialClient={typeof client === "string" ? client : ""}
    />
  );
}

function StartForm({
  app,
  project,
  tool,
  initialClient,
}: {
  app: AppSummary;
  project: Project;
  tool: Tool;
  initialClient: string;
}) {
  const id = useId();
  const { startReview, isPending } = useStartReview(app);
  const [client, setClient] = useState(initialClient);
  const [target, setTarget] = useState("");
  const [full, setFull] = useState(false);
  const [claude, setClaude] = useState<Record<string, InputValue>>({});
  const [errors, setErrors] = useState<Record<string, string>>({});
  const claudeParams = tool.env.filter((p) =>
    (Object.values(CLAUDE_INPUTS) as string[]).includes(p.name),
  );

  const onSubmit = async (e: FormEvent) => {
    e.preventDefault();
    const missing: Record<string, string> = {};
    if (!client) missing.client = "Choose a client.";
    if (!target.trim()) missing.target = "Name a ticket, a PR or both.";
    setErrors(missing);
    if (Object.keys(missing).length > 0) return;
    const env: Record<string, InputValue> = { FULL: full };
    for (const [k, v] of Object.entries(claude)) if (v) env[k] = v;
    try {
      await startReview({ client, target: target.trim(), env });
    } catch (err) {
      const fields = inputErrors(err);
      if (fields) setErrors(fields);
      else
        toast("Couldn't start the review", {
          description: err instanceof Error ? err.message : String(err),
          variant: "error",
        });
      return;
    }
    toast("Review started", {
      description: `${target.trim()} for ${client}. It shows under Running and queued.`,
      variant: "success",
    });
    setTarget("");
  };

  return (
    <Section id={`${id}-start`} title="Start a review">
      <Card>
        <form onSubmit={onSubmit} noValidate className="flex flex-col gap-5 p-5">
          <div className="flex flex-wrap items-start gap-4">
            <div className="flex min-w-56 flex-col gap-1.5">
              <label htmlFor={`${id}-client`} className="text-sm font-medium text-fg">
                Client
              </label>
              <ClientPicker
                id={`${id}-client`}
                project={scopedProject(project, tool)}
                value={client}
                onChange={(v) => {
                  setClient(v);
                  setErrors((prev) => without(prev, "client"));
                }}
                invalid={!!errors.client}
                className="w-64"
              />
              {errors.client && <span className="text-xs text-error">{errors.client}</span>}
            </div>
            <div className="flex min-w-64 flex-1 flex-col gap-1.5">
              <label htmlFor={`${id}-target`} className="text-sm font-medium text-fg">
                Ticket or PR
              </label>
              <Input
                id={`${id}-target`}
                value={target}
                onChange={(e) => {
                  setTarget(e.target.value);
                  setErrors((prev) => without(prev, "target"));
                }}
                placeholder="ABC-123, pr456 or ABC-123 pr456"
                spellCheck={false}
                autoComplete="off"
                aria-invalid={!!errors.target || undefined}
                className="max-w-md font-mono"
              />
              {errors.target ? (
                <span className="text-xs text-error">{errors.target}</span>
              ) : (
                <span className="text-xs text-fg-muted">
                  A ticket key finds its open PR by the key in its title or branch.
                </span>
              )}
            </div>
          </div>

          <label className="flex items-center gap-2 text-sm text-fg">
            <Checkbox checked={full} onCheckedChange={(on) => setFull(on === true)} />
            Full review
            <span className="text-fg-muted">
              Review the whole PR, not just the commits since the last review.
            </span>
          </label>

          {claudeParams.length > 0 && (
            <ClaudeFields
              params={claudeParams}
              values={claude}
              errors={errors}
              onChange={(name, v) => setClaude((prev) => ({ ...prev, [name]: v }))}
            />
          )}

          {Object.entries(errors)
            .filter(([k]) => !["client", "target", ...claudeParams.map((p) => p.name)].includes(k))
            .map(([k, v]) => (
              <p key={k} className="text-sm text-error">
                {v}
              </p>
            ))}

          <div className="flex items-center gap-3">
            <Button type="submit" variant="primary" disabled={isPending}>
              <Play strokeWidth={1.5} />
              {isPending ? "Starting…" : "Review"}
            </Button>
            <Button asChild variant="ghost">
              <Link
                to={`/agents/${encodeURIComponent(project.id)}/${encodeURIComponent(tool.id)}?tab=run`}
              >
                <Settings2 strokeWidth={1.5} />
                More options
              </Link>
            </Button>
          </div>
        </form>
      </Card>
    </Section>
  );
}

function Going({ app, tool }: { app: AppSummary; tool: ToolRef }) {
  const id = useId();
  const runs = useAppRuns(app, tool, { statuses: ["queued", "running"] });
  const going = runs.data ?? [];
  const now = useNow(going.length > 0);
  return (
    <Section
      id={`${id}-going`}
      title="Running and queued"
      aside={
        going.length > 0 && <span className="font-mono text-xs text-fg-muted">{going.length}</span>
      }
    >
      <Card>
        {going.length === 0 ? (
          <p className="px-4 py-4 text-sm text-fg-muted">
            {runs.isPending ? "Loading…" : "No reviews are running."}
          </p>
        ) : (
          <ul className="divide-y divide-border">
            {going.map((run) => (
              <li key={run.id} className="flex items-center gap-3 px-4 py-2.5">
                <RunLine
                  run={run}
                  now={now}
                  label={`${String(run.inputs.params.target ?? "")}${run.client ? ` · ${run.client}` : ""}`}
                />
                {run.inputs.env.REVISE === true && <Badge>Revise</Badge>}
                {run.inputs.env.FULL === true && <Badge>Full review</Badge>}
              </li>
            ))}
          </ul>
        )}
      </Card>
    </Section>
  );
}

/** The waiting PRs and the reports, under the filter that narrows both. */
function Filtered({
  app,
  tool,
  filter,
  onFilter,
}: {
  app: AppSummary;
  tool: ToolRef;
  filter: ReviewFilter;
  onFilter: (patch: Partial<ReviewFilter>) => void;
}) {
  const repos = useWaitingPulls().data?.repos ?? [];
  const { reports } = useReports(app);
  const authors = useReportAuthors(app, reports);
  return (
    <>
      <ReviewFilters filter={filter} onChange={onFilter} repos={repos} authors={authors} />
      <Waiting app={app} tool={tool} filter={filter} />
      <Reports app={app} filter={filter} shown={filterReports(reports, filter, repos, authors)} />
    </>
  );
}

function Waiting({ app, tool, filter }: { app: AppSummary; tool: ToolRef; filter: ReviewFilter }) {
  const id = useId();
  const waiting = useWaitingPulls();
  const { reports } = useReports(app);
  const runs = useAppRuns(app, tool, { statuses: ["queued", "running"] });
  const going = runs.data ?? [];
  const now = useNow(going.length > 0);
  const { startReview } = useStartReview(app);
  const data = waiting.data;
  const kept = filterWaiting(data?.repos ?? [], filter);
  const count = kept.reduce((n, r) => n + r.pulls.length, 0);
  const shown = kept.filter((r) => r.pulls.length > 0 || r.error);

  const refresh = () =>
    waiting.refresh.mutate(undefined, {
      onError: (err) =>
        toast("Couldn't check GitHub", { description: err.message, variant: "error" }),
    });

  return (
    <Section
      id={`${id}-waiting`}
      title="Waiting on your review"
      aside={
        <>
          {count > 0 && <span className="font-mono text-xs text-fg-muted">{count}</span>}
          <span className="ml-auto flex items-center gap-3">
            {data && (
              <span className="text-xs text-fg-muted" title={formatDateTime(data.fetchedAt)}>
                Checked {formatRelative(data.fetchedAt)}
              </span>
            )}
            <Button size="sm" onClick={refresh} disabled={waiting.refresh.isPending}>
              <RefreshCw strokeWidth={1.5} />
              {waiting.refresh.isPending ? "Refreshing…" : "Refresh"}
            </Button>
          </span>
        </>
      }
    >
      <p className="-mt-1 text-[13px] text-fg-muted">
        Open PRs in your client repos with your review requested, or assigned to you.
      </p>
      {waiting.isPending ? (
        <Skeleton className="h-24 w-full" aria-busy="true" />
      ) : waiting.error ? (
        <p className="text-sm text-error">{waiting.error.message}</p>
      ) : !data || data.repos.length === 0 ? (
        <Card>
          <p className="px-4 py-4 text-sm text-fg-muted">
            No client repos with a GitHub remote: set REPO_DIR in{" "}
            <Link to="/settings/clients" className="text-accent hover:underline">
              Settings › Clients
            </Link>
            .
          </p>
        </Card>
      ) : (
        <div className="flex flex-col gap-6">
          {count === 0 && (
            <Card>
              <p className="px-4 py-4 text-sm text-fg-muted">
                {isFiltering(filter)
                  ? "Nothing waiting on your review matches the filter."
                  : "Nothing waiting on your review."}
              </p>
            </Card>
          )}
          {shown.map((repo) => (
            <WaitingGroup
              key={`${repo.slug}:${repo.repo}`}
              app={app}
              repo={repo}
              reports={reports}
              going={going}
              now={now}
              startReview={startReview}
            />
          ))}
        </div>
      )}
    </Section>
  );
}

function WaitingGroup({
  app,
  repo,
  reports,
  going,
  now,
  startReview,
}: {
  app: AppSummary;
  repo: WaitingRepo;
  reports: ReportEntry[];
  going: Run[];
  now: number;
  startReview: (review: StartReview) => Promise<Run>;
}) {
  const runFor = (pull: WaitingPull, report: ReportEntry | null): Run | null =>
    going.find((run) => {
      if (runClient(run)?.toLowerCase() !== repo.repo.toLowerCase()) return false;
      const target = String(run.inputs.params.target ?? "");
      return (
        targetNames(target, pullName(pull.ticketKey, pull.number)) ||
        (!!report && targetNames(target, report))
      );
    }) ?? null;

  return (
    <div role="group" aria-label={repo.slug} className="flex flex-col gap-2">
      <h3 className="flex flex-wrap items-center gap-2 text-[13px]">
        <GitPullRequest className="size-4 text-fg-muted" strokeWidth={1.5} />
        <span className="font-mono text-fg">{repo.slug}</span>
        <span className="text-fg-muted">
          {repo.client && <span className="text-fg-subtle">{repo.client} › </span>}
          <span className="font-mono">{repo.repo}</span>
        </span>
      </h3>
      {repo.error ? (
        <p className="rounded-md border border-border bg-bg-subtle px-4 py-3 text-sm text-fg-muted">
          {repo.error}
        </p>
      ) : (
        <Table aria-label={`Waiting in ${repo.slug}`}>
          <TableHeader>
            <TableRow className="hover:bg-transparent">
              <TableHead>Pull request</TableHead>
              <TableHead className="w-32">Author</TableHead>
              <TableHead className="w-32">Ticket</TableHead>
              <TableHead className="w-28">Updated</TableHead>
              <TableHead className="w-72 text-right">
                <span className="sr-only">Action</span>
              </TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            {repo.pulls.map((pull) => {
              const report = reportForPull(reports, repo.slug, pull.ticketKey, pull.number);
              return (
                <WaitingRow
                  key={pull.number}
                  app={app}
                  repo={repo}
                  pull={pull}
                  report={report}
                  run={runFor(pull, report)}
                  now={now}
                  startReview={startReview}
                />
              );
            })}
          </TableBody>
        </Table>
      )}
    </div>
  );
}

const REASONS: Record<WaitingPull["reasons"][number], string> = {
  review: "Review requested",
  assigned: "Assigned",
};

function WaitingRow({
  app,
  repo,
  pull,
  report,
  run,
  now,
  startReview,
}: {
  app: AppSummary;
  repo: WaitingRepo;
  pull: WaitingPull;
  report: ReportEntry | null;
  run: Run | null;
  now: number;
  startReview: (review: StartReview) => Promise<Run>;
}) {
  const [starting, setStarting] = useState(false);

  const review = (target: string, what: string) => {
    setStarting(true);
    startReview({ client: repo.repo, target, env: { FULL: false } })
      .then(() =>
        toast(`${what} started`, { description: `${target} for ${repo.repo}`, variant: "success" }),
      )
      .catch((err: unknown) => {
        const fields = inputErrors(err);
        toast(`Couldn't start the ${what.toLowerCase()}`, {
          description: fields
            ? Object.values(fields).join(" ")
            : err instanceof Error
              ? err.message
              : String(err),
          variant: "error",
        });
      })
      .finally(() => setStarting(false));
  };

  return (
    <TableRow className="text-[13px]" aria-label={`#${pull.number} ${pull.title}`}>
      <TableCell className="max-w-0">
        <div className="flex min-w-0 flex-col gap-1">
          <span className="flex min-w-0 items-baseline gap-1.5">
            <span className="shrink-0 font-mono text-xs text-fg-muted">#{pull.number}</span>
            <button
              type="button"
              title={pull.url}
              className="focus-ring truncate rounded-sm text-left text-fg hover:underline"
              onClick={() =>
                void ipc
                  .openUrl(pull.url)
                  .catch((err: Error) =>
                    toast("Couldn't open the PR", { description: err.message, variant: "error" }),
                  )
              }
            >
              {pull.title}
            </button>
          </span>
          <span className="flex flex-wrap items-center gap-1.5">
            {pull.reasons.map((r) => (
              <Badge key={r}>{REASONS[r]}</Badge>
            ))}
            {pull.isDraft && <Badge>Draft</Badge>}
          </span>
        </div>
      </TableCell>
      <TableCell className="truncate text-fg-muted">{pull.author}</TableCell>
      <TableCell className="font-mono text-xs">
        {pull.ticketKey ?? <span className="font-sans text-fg-subtle">None found</span>}
      </TableCell>
      <TableCell className="text-fg-muted">
        <span title={formatDateTime(pull.updatedAt)}>{formatRelative(pull.updatedAt)}</span>
      </TableCell>
      <TableCell>
        <div className="flex items-center justify-end gap-2">
          {run ? (
            <RunLine run={run} now={now} />
          ) : report ? (
            <ReportAction
              app={app}
              report={report}
              headSha={pull.headSha}
              starting={starting}
              onReReview={() => review(targetFor(report), "Re-review")}
            />
          ) : (
            <Button
              size="sm"
              variant="primary"
              disabled={starting}
              onClick={() => review(pullTarget(pull.ticketKey, pull.number), "Review")}
            >
              <Play strokeWidth={1.5} />
              {starting ? "Starting…" : "Review"}
            </Button>
          )}
        </div>
      </TableCell>
    </TableRow>
  );
}

/** Open report, and Re-review when the PR has commits the report didn't see. */
function ReportAction({
  app,
  report,
  headSha,
  starting,
  onReReview,
}: {
  app: AppSummary;
  report: ReportEntry;
  headSha: string;
  starting: boolean;
  onReReview: () => void;
}) {
  const sha = useAgentOutput(app, AGENT_ID, `pulls/${report.name}.sha`);
  const reviewed = sha.data?.text.trim() ?? "";
  const head = headSha.trim();
  const newCommits =
    !!reviewed && !!head && !reviewed.startsWith(head) && !head.startsWith(reviewed);
  return (
    <>
      {newCommits && (
        <Badge
          variant="warning"
          title={`Reviewed at ${reviewed.slice(0, 7)}; the PR is now at ${head.slice(0, 7)}.`}
        >
          New commits
        </Badge>
      )}
      <Button asChild size="sm">
        <Link to={`r/${encodeURIComponent(report.name)}`}>Open report</Link>
      </Button>
      {newCommits && (
        <Button size="sm" variant="primary" disabled={starting} onClick={onReReview}>
          <RefreshCw strokeWidth={1.5} />
          {starting ? "Starting…" : "Re-review"}
        </Button>
      )}
    </>
  );
}

function Reports({
  app,
  filter,
  shown,
}: {
  app: AppSummary;
  filter: ReviewFilter;
  /** The reports the filter keeps. */
  shown: ReportEntry[];
}) {
  const id = useId();
  const { reports, isPending, error } = useReports(app);
  const groups = new Map<string, ReportEntry[]>();
  for (const r of shown) groups.set(r.slug, [...(groups.get(r.slug) ?? []), r]);
  return (
    <Section
      id={`${id}-reports`}
      title="Reports"
      aside={
        reports.length > 0 && (
          <span className="font-mono text-xs text-fg-muted">
            {isFiltering(filter) ? `${shown.length} of ${reports.length}` : reports.length}
          </span>
        )
      }
    >
      {isPending ? (
        <Skeleton className="h-32 w-full" />
      ) : error ? (
        <p className="text-sm text-error">{error.message}</p>
      ) : reports.length === 0 ? (
        <EmptyState
          icon={FileSearch}
          title="No reports yet"
          description="Start a review above. Its report shows here once the agent has written it."
        />
      ) : shown.length === 0 ? (
        <Card>
          <p className="px-4 py-4 text-sm text-fg-muted">No reports match the filter.</p>
        </Card>
      ) : (
        <div className="flex flex-col gap-6">
          {[...groups].map(([slug, entries]) => (
            <div key={slug} className="flex flex-col gap-2">
              <h3 className="flex items-center gap-2 font-mono text-[13px] text-fg">
                <GitPullRequest className="size-4 text-fg-muted" strokeWidth={1.5} />
                {slug}
              </h3>
              <Table aria-label={slug}>
                <TableHeader>
                  <TableRow className="hover:bg-transparent">
                    <TableHead className="w-36">Ticket</TableHead>
                    <TableHead>Pull request</TableHead>
                    <TableHead className="w-40">Verdict</TableHead>
                    <TableHead className="w-24">Round</TableHead>
                    <TableHead className="w-40">Comments</TableHead>
                    <TableHead className="w-28">Updated</TableHead>
                  </TableRow>
                </TableHeader>
                <TableBody>
                  {entries.map((entry) => (
                    <ReportRow key={entry.name} app={app} entry={entry} />
                  ))}
                </TableBody>
              </Table>
            </div>
          ))}
        </div>
      )}
    </Section>
  );
}

function ReportRow({ app, entry }: { app: AppSummary; entry: ReportEntry }) {
  const navigate = useNavigate();
  const summary = useReportSummary(app, entry.name);
  const href = `r/${encodeURIComponent(entry.name)}`;
  const updated = new Date(entry.modified * 1000).toISOString();
  return (
    <TableRow className="cursor-pointer text-[13px]" onClick={() => navigate(href)}>
      <TableCell className="font-mono text-xs">
        <Link to={href} className="hover:underline" onClick={(e) => e.stopPropagation()}>
          {reportLabel(entry)}
        </Link>
      </TableCell>
      <TableCell className="max-w-0 truncate">
        <span className="font-mono text-xs text-fg-muted">#{entry.pr}</span>{" "}
        {summary.title ??
          (!summary.loading && <span className="text-fg-subtle">Title not saved</span>)}
      </TableCell>
      <TableCell>
        {!summary.loading && (
          <Badge variant={verdictVariant(summary.verdict ?? "")}>
            {summary.verdict || "no verdict"}
          </Badge>
        )}
      </TableCell>
      <TableCell className="text-fg-muted">
        {entry.rounds.length > 0 ? `Round ${entry.rounds.length + 1}` : "Round 1"}
      </TableCell>
      <TableCell className="text-fg-muted">
        {summary.loading
          ? null
          : summary.comments === 0
            ? "None suggested"
            : `${summary.approved} approved · ${summary.pending} pending`}
      </TableCell>
      <TableCell className="text-fg-muted">
        <span title={formatDateTime(updated)}>{formatRelative(updated)}</span>
      </TableCell>
    </TableRow>
  );
}

function without(errors: Record<string, string>, key: string): Record<string, string> {
  return Object.fromEntries(Object.entries(errors).filter(([k]) => k !== key));
}
