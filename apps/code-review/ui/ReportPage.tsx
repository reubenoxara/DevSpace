import { useMemo, useRef, useState, type ReactNode } from "react";
import { Link, useParams, useSearchParams } from "react-router";
import {
  Copy,
  ExternalLink,
  FileQuestion,
  GitPullRequestDraft,
  RefreshCw,
  Save,
  Send,
  ShieldAlert,
  Sparkles,
} from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import { Checkbox } from "@/components/ui/checkbox";
import {
  Dialog,
  DialogBody,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { EmptyState } from "@/components/ui/empty-state";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { Segmented } from "@/components/ui/segmented";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Skeleton } from "@/components/ui/skeleton";
import { StatusDot } from "@/components/ui/status-dot";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { Textarea } from "@/components/ui/textarea";
import { toast } from "@/components/ui/toast-store";
import { Tooltip } from "@/components/ui/tooltip";
import { ipc, type AppFileSaved, type AppFileText, type AppSummary, type Run } from "@/lib/ipc";
import { useTool } from "@/lib/queries";
import { Markdown } from "@/features/outputs/Markdown";
import { formatDateTime, formatRelative } from "@/features/runs/format";
import { isActive } from "@/features/runs/queries";
import { useNow } from "@/features/runs/useNow";
import { useAutosave } from "@/apps/kit/autosave";
import { ClientPicker } from "@/apps/kit/ClientPicker";
import { scopedProject } from "@/features/client-scope/scope";
import { useCurrentApp } from "@/apps/kit/context";
import {
  appTool,
  useAppFiles,
  useAppRuns,
  useAgentOutputPath,
  useStartAppRun,
  useWriteAppFile,
  type ToolRef,
} from "@/apps/kit/queries";
import { RunLine } from "@/apps/kit/RunLine";
import { answeredCount, splitNotes, writeAnswers } from "./answers";
import { CommentCard } from "./CommentCard";
import { ChatCount, CommentChat } from "./CommentChat";
import { chatDir } from "./chat";
import { Conversation } from "./Conversation";
import { useDraftResult, useReportData, useReportRuns, useReports } from "./data";
import { commentableLines, findFile } from "./diff";
import { DraftReviewDialog } from "./DraftReviewDialog";
import { FilesView } from "./FilesView";
import {
  AGENT_ID,
  commentState,
  discussedPath,
  draftPath,
  draftResultPath,
  parseReportName,
  POST_REVIEW,
  questionState,
  readState,
  reportLabel,
  SUBMIT_REVIEW,
  targetFor,
  verdictVariant,
  writeState,
  type ReportEntry,
  type ReportName,
} from "./names";
import { lineOf } from "./placement";
import { QuestionCard } from "./QuestionCard";
import { conversationOf } from "./threads";
import {
  attributionLines,
  buildReview,
  diffMentions,
  draftReview,
  eventLabel,
  repoFromUrl,
  REVIEW_EVENTS,
  withDraftBody,
  type Mention,
} from "./review";
import type { DraftResult, ParsedReport, PlacedComment, ReviewEvent, ReviewState } from "./types";

/** `/apps/code-review/r/<name>`: a report beside its PR's diff. */
export function ReportPage() {
  const app = useCurrentApp();
  const { name = "" } = useParams();
  const [params, setParams] = useSearchParams();
  const info = parseReportName(name);
  const { reports, isPending } = useReports(app);
  const entry = reports.find((r) => r.name === name);

  if (isPending) return <Loading />;
  if (!info || !entry) {
    return (
      <Frame>
        <EmptyState
          icon={FileQuestion}
          title="No report with this name"
          description={`The code-review agent has no report called ${name}.`}
          action={
            <Button asChild variant="primary">
              <Link to={`/apps/${encodeURIComponent(app.id)}`}>Back to reviews</Link>
            </Button>
          }
        />
      </Frame>
    );
  }
  const current = entry.rounds.length + 1;
  const asked = Number(params.get("round"));
  const round = asked >= 1 && asked < current && entry.rounds.includes(asked) ? asked : current;
  return (
    <ReportRound
      key={`${name}:${round}`}
      app={app}
      entry={entry}
      round={round}
      current={current}
      onRound={(r) => setParams(r === current ? {} : { round: String(r) }, { replace: true })}
    />
  );
}

/** The report's name in the breadcrumbs. */
export function ReportCrumb() {
  const { name = "" } = useParams();
  const info = parseReportName(name);
  return (
    <span data-tauri-drag-region aria-current="page" className="font-medium text-fg">
      {info ? (
        <>
          {reportLabel(info)}
          {!info.noTicket && <span className="font-normal text-fg-muted"> · PR #{info.pr}</span>}
        </>
      ) : (
        name
      )}
    </span>
  );
}

function Frame({ children }: { children: ReactNode }) {
  return <div className="mx-auto w-full max-w-[1200px] px-8 py-10">{children}</div>;
}

function Loading() {
  return (
    <Frame>
      <div aria-busy="true" className="flex flex-col gap-3">
        <Skeleton className="h-10 w-96" />
        <Skeleton className="h-5 w-[560px]" />
        <Skeleton className="mt-6 h-64 w-full" />
      </div>
    </Frame>
  );
}

function ReportRound({
  app,
  entry,
  round,
  current,
  onRound,
}: {
  app: AppSummary;
  entry: ReportEntry;
  round: number;
  current: number;
  onRound: (round: number) => void;
}) {
  const latest = round === current;
  const data = useReportData(app, entry.name, round, latest);
  if (data.pending) return <Loading />;
  if (!data.report) {
    return (
      <Frame>
        <EmptyState
          icon={FileQuestion}
          title="The report couldn't be read"
          description={data.error?.message ?? "Its file is missing. It may have been moved."}
        />
      </Frame>
    );
  }
  return (
    <ReportView
      key={data.sha}
      app={app}
      entry={entry}
      round={round}
      current={current}
      onRound={onRound}
      readOnly={!latest}
      report={data.report}
      sha={data.sha}
      statePath={data.statePath}
      stateFile={data.stateFile}
      discussed={data.discussed}
      data={data}
    />
  );
}

type Data = ReturnType<typeof useReportData>;

function ReportView({
  app,
  entry,
  round,
  current,
  onRound,
  readOnly,
  report,
  sha,
  statePath,
  stateFile,
  discussed,
  data,
}: {
  app: AppSummary;
  entry: ReportEntry;
  round: number;
  current: number;
  onRound: (round: number) => void;
  readOnly: boolean;
  report: ParsedReport;
  sha: string;
  statePath: string;
  stateFile: AppFileText | null;
  discussed: AppFileText | null;
  data: Data;
}) {
  const info: ReportName = entry;
  const { pr, files, sinceFiles, placed, threads } = data;
  const allThreads = pr?.review_threads ?? [];
  const [tab, setTab] = useState("review");

  // The decisions, saved half a second after each change.
  const [state, setState] = useState<ReviewState>(() => readState(stateFile?.text));
  const latestState = useRef(state);
  const autosave = useAutosave(app, statePath, stateFile?.version ?? null);
  const update = (change: (s: ReviewState) => ReviewState) => {
    if (readOnly) return;
    const next = change(latestState.current);
    latestState.current = next;
    setState(next);
    autosave.save(writeState(next));
  };

  // The discussed notes: free notes, then the answers block.
  const [notes, setNotes] = useState(() => splitNotes(discussed?.text ?? "").notes);
  const [notesChanged, setNotesChanged] = useState(false);
  const notesVersion = useRef<string | null>(discussed?.version ?? null);
  const writeFile = useWriteAppFile(app);
  const hasNotes = notes.trim() !== "" || answeredCount(report.questions, state) > 0;

  // The agent's runs on this PR, for its client and whether one is going.
  const runs = useReportRuns(app, info);
  const start = useStartAppRun(app);
  const [askClient, setAskClient] = useState<((client: string) => void) | null>(null);
  const now = useNow(!!runs.active);
  const reportPath = useAgentOutputPath(app, AGENT_ID, data.reportPath).data;

  // The publish tool and its runs for this report.
  const postTool = appTool(app, `${POST_REVIEW.projectId}/${POST_REVIEW.toolId}`);
  const postFound = useTool(postTool?.projectId, postTool?.toolId);
  const isDraftRun = (run: Run) =>
    String(run.inputs.params.review ?? "").endsWith(`/${draftPath(info.name)}`);
  // What post-review wrote once the draft was on GitHub: what marks it pushed.
  // A state file's `pushed` (from before the result file) still shows when
  // there's none.
  const draft = useDraftResult(app, info.name);
  const result = draft.result;
  const refetchDraft = draft.refetch;
  const postRuns = useAppRuns(app, postTool, {
    search: info.name,
    onFinish: (run) => {
      if (isDraftRun(run)) void refetchDraft();
    },
  });
  const [draftOpen, setDraftOpen] = useState(false);
  const [posted, setPosted] = useState<Run | null>(null);
  const [posting, setPosting] = useState(false);
  const postedRun = posted
    ? ((postRuns.data ?? []).find((r) => r.id === posted.id) ?? posted)
    : null;
  const lastPost = (postRuns.data ?? []).find(isDraftRun) ?? null;

  const allowed = useMemo(() => diffMentions(files), [files]);
  const built = useMemo(
    () => buildReview(placed, report.questions, files, state, sha),
    [placed, report.questions, files, state, sha],
  );

  const linesByPath = useMemo(() => {
    const map = new Map<string, number[]>();
    for (const c of placed) {
      const file = findFile(files, c.path);
      if (file && !map.has(c.path)) {
        map.set(
          c.path,
          [...commentableLines(file).keys()].sort((a, b) => a - b),
        );
      }
    }
    return map;
  }, [placed, files]);

  const withClient = (go: (client: string) => void) => {
    if (runs.client) go(runs.client);
    else setAskClient(() => go);
  };

  const failed = (what: string) => (err: unknown) =>
    toast(what, {
      description: err instanceof Error ? err.message : String(err),
      variant: "error",
    });

  /** Writes the free notes and the answers to `discussed/<name>.md`. */
  const saveNotes = async (): Promise<AppFileSaved | null> => {
    const text = writeAnswers(notes, report.questions, latestState.current);
    if (!text && notesVersion.current === null) return null;
    const saved = await writeFile.mutateAsync({
      path: discussedPath(info.name),
      text,
      version: notesVersion.current,
    });
    notesVersion.current = saved.version;
    setNotesChanged(false);
    return text ? saved : null;
  };

  const startAgent = async (
    client: string,
    env: Record<string, boolean>,
    notesFile: string | null,
    what: string,
  ) => {
    if (!runs.tool) return;
    await start.mutateAsync({
      tool: runs.tool,
      inputs: {
        params: {
          client,
          target: targetFor(info),
          ...(notesFile ? { in_notes: notesFile } : {}),
        },
        env,
      },
    });
    toast(`${what} started`, {
      description: `${targetFor(info)} for ${client}`,
      variant: "success",
    });
  };

  const revise = () =>
    withClient((client) => {
      void (async () => {
        await autosave.flush();
        const saved = await saveNotes();
        if (!saved) {
          toast("There are no notes to revise with", { variant: "error" });
          return;
        }
        await startAgent(client, { REVISE: true }, saved.absPath, "Revise");
      })().catch(failed("Couldn't start the revise"));
    });

  const reReview = (full: boolean) =>
    withClient((client) => {
      void (async () => {
        const notesFile =
          notesVersion.current !== null
            ? await ipc.appFilePath(app.projectId, app.id, discussedPath(info.name))
            : null;
        await startAgent(client, { FULL: full }, notesFile, "Re-review");
      })().catch(failed("Couldn't start the review"));
    });

  const post = () => {
    if (!postTool) return;
    const repo = (pr && repoFromUrl(pr.url)) ?? info.slug;
    const draft = draftReview(built, repo, pr?.number || info.pr);
    setPosting(true);
    void (async () => {
      await autosave.flush();
      const saved = await writeFile.mutateAsync({
        path: draftPath(info.name),
        text: JSON.stringify(draft, null, 2) + "\n",
        version: null,
      });
      const run = await start.mutateAsync({
        tool: postTool,
        inputs: { params: { review: saved.absPath }, env: {} },
        confirmed: true,
      });
      setPosted(run);
    })()
      .catch(failed("Couldn't create the draft review"))
      .finally(() => setPosting(false));
  };

  // Chats about comments: which have one, and the one open.
  const chats = useAppFiles(app, chatDir(info.name));
  const hasChat = (id: string) => (chats.data ?? []).some((f) => f.name === `${id}.json`);
  const [asking, setAsking] = useState<PlacedComment | null>(null);

  const renderComment = (c: PlacedComment) => (
    <CommentCard
      key={c.id}
      comment={c}
      state={commentState(state, c.id)}
      conversation={c.replyTo !== null ? conversationOf(allThreads, c.replyTo) : undefined}
      viewer={pr?.viewer ?? null}
      lines={linesByPath.get(c.path)}
      showPlacement={!readOnly}
      readOnly={readOnly}
      onChange={(next) => update((s) => ({ ...s, comments: { ...s.comments, [c.id]: next } }))}
      onAsk={() => setAsking(c)}
      chatHint={hasChat(c.id) ? <ChatCount app={app} name={info.name} commentId={c.id} /> : null}
    />
  );

  const approved = placed.filter((c) => commentState(state, c.id).status === "approved").length;
  const busy = !!runs.active;
  const reviseBlocked = busy
    ? "A run on this PR is going: wait for it to finish."
    : !hasNotes
      ? "Write notes or answer a question first: Revise folds them into the report."
      : null;
  const replies = placed.filter((c) => c.replyTo !== null);
  const offDiff = placed.filter((c) => c.replyTo === null && !c.diffPath);
  const onDiff = placed.filter((c) => c.replyTo === null && c.diffPath);

  return (
    <Frame>
      <header className="mb-6 flex flex-col gap-3">
        <div className="flex items-start justify-between gap-6">
          <div className="flex min-w-0 flex-col gap-2">
            <h1 className="text-3xl font-semibold tracking-tight">
              {pr?.url ? (
                <button
                  type="button"
                  className="focus-ring rounded-sm text-left hover:underline"
                  title={pr.url}
                  onClick={() => void ipc.openUrl(pr.url).catch(failed("Couldn't open the PR"))}
                >
                  {pr.title || `PR #${info.pr}`}
                  <ExternalLink
                    className="ml-2 inline size-4 align-middle text-fg-muted"
                    strokeWidth={1.5}
                  />
                </button>
              ) : (
                pr?.title || `PR #${info.pr}`
              )}
            </h1>
            <div className="flex flex-wrap items-center gap-x-3 gap-y-1.5 text-sm text-fg-muted">
              <span className="font-mono text-fg">{reportLabel(info)}</span>
              <span className="font-mono">#{info.pr}</span>
              <span className="font-mono">{info.slug}</span>
              {pr?.author && <span className="text-fg">{pr.author.login}</span>}
              {pr?.baseRefName && (
                <span className="font-mono text-xs">
                  {pr.baseRefName} ← {pr.headRefName}
                </span>
              )}
              <Badge variant={verdictVariant(report.verdict)}>
                {report.verdict || "no verdict"}
              </Badge>
              {sha && (
                <span>
                  Reviewed at <span className="font-mono text-fg">{sha.slice(0, 7)}</span>
                </span>
              )}
              {report.fields.status?.toLowerCase().startsWith("incomplete") && (
                <Badge variant="warning">Report incomplete</Badge>
              )}
            </div>
          </div>
          <div className="flex shrink-0 items-center gap-2">
            {entry.rounds.length > 0 && (
              <Select value={String(round)} onValueChange={(v) => onRound(Number(v))}>
                <SelectTrigger aria-label="Round" className="w-36">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value={String(current)}>Round {current} (latest)</SelectItem>
                  {[...entry.rounds].reverse().map((r) => (
                    <SelectItem key={r} value={String(r)}>
                      Round {r}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            )}
            {!readOnly && (
              <>
                <ReReviewButton disabled={busy || !runs.tool} onStart={reReview} />
                <Button variant="primary" onClick={() => setDraftOpen(true)}>
                  <GitPullRequestDraft strokeWidth={1.5} />
                  Create draft review
                  {approved > 0 && <span className="font-mono text-xs">· {approved}</span>}
                </Button>
              </>
            )}
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-x-6 gap-y-2 text-sm">
          {readOnly && (
            <span className="text-fg-muted">
              Round {round}, kept from an earlier review. Its decisions are shown as they were.
            </span>
          )}
          {runs.active && (
            <span className="flex items-center gap-2">
              <span className="text-fg-muted">
                {runs.active.inputs.env.REVISE === true ? "Revising" : "Reviewing"}
              </span>
              <RunLine run={runs.active} now={now} />
            </span>
          )}
          {!readOnly && result && <DraftOnGitHub result={result} onError={failed} />}
          {!readOnly && !result && (lastPost || state.pushed) && (
            <span className="flex items-center gap-2 text-fg-muted">
              Draft review
              {lastPost ? (
                <>
                  <StatusDot status={lastPost.status} />
                  <Link to={`/runs/${lastPost.id}`} className="text-accent hover:underline">
                    Open the run for the link to your draft review
                  </Link>
                </>
              ) : (
                state.pushed && (
                  <span title={formatDateTime(state.pushed.at)}>
                    created {formatDateTime(state.pushed.at)}
                  </span>
                )
              )}
            </span>
          )}
          {!readOnly && <SaveStatus status={autosave.status} />}
          <Button
            variant="ghost"
            size="sm"
            className="ml-auto"
            disabled={!reportPath}
            onClick={() => {
              if (!reportPath) return;
              navigator.clipboard
                .writeText(reportPath)
                .then(() => toast("Copied the report's path", { description: reportPath }))
                .catch(failed("Couldn't copy the report's path"));
            }}
          >
            <Copy strokeWidth={1.5} />
            Copy report path
          </Button>
        </div>
      </header>

      <Tabs value={tab} onValueChange={setTab}>
        <TabsList>
          <TabsTrigger value="review">Review</TabsTrigger>
          {!readOnly && (
            <TabsTrigger value="files">
              Files <span className="ml-1 font-mono text-xs text-fg-muted">{files.length}</span>
            </TabsTrigger>
          )}
          <TabsTrigger value="conversation">Conversation</TabsTrigger>
          {!readOnly && sinceFiles && (
            <TabsTrigger value="since">Changes since last review</TabsTrigger>
          )}
        </TabsList>

        <TabsContent value="review" className="flex max-w-4xl flex-col gap-8">
          {!readOnly && result && !result.submitted && draft.data && (
            <SubmitReview
              key={result.reviewId}
              app={app}
              name={info.name}
              result={result}
              file={draft.data}
              sha={sha}
              allowed={allowed}
              onFinished={() => void refetchDraft()}
            />
          )}
          {report.summaryMarkdown && <Markdown text={report.summaryMarkdown} />}

          <section aria-label="Questions for you" className="flex flex-col gap-3">
            <h2 className="text-base font-semibold tracking-tight">
              Questions for you{" "}
              <span className="font-mono text-xs font-normal text-fg-muted">
                {report.questions.length}
              </span>
            </h2>
            {report.questions.length === 0 && (
              <p className="text-sm text-fg-muted">The report has no questions for you.</p>
            )}
            {report.questions.map((q) => (
              <QuestionCard
                key={q.id}
                question={q}
                state={questionState(state, q)}
                readOnly={readOnly}
                onChange={(next) =>
                  update((s) => ({ ...s, questions: { ...s.questions, [q.id]: next } }))
                }
              />
            ))}
          </section>

          {!readOnly && (
            <Card className="flex flex-col gap-3 p-4" aria-label="Discussed notes">
              <div className="flex flex-col gap-1">
                <h2 className="text-base font-semibold tracking-tight">Discussed notes</h2>
                <p className="text-[13px] text-fg-muted">
                  What you've agreed with the developer. Your answers above are saved below these
                  notes; Revise folds both into the report. They stay on this Mac.
                </p>
              </div>
              <Textarea
                aria-label="Notes"
                value={notes}
                rows={4}
                placeholder="e.g. Agreed with Sam: the image exclusions stay; the CDN plan was dropped."
                onChange={(e) => {
                  setNotes(e.target.value);
                  setNotesChanged(true);
                }}
              />
              <div className="flex flex-wrap items-center gap-2">
                <Button
                  disabled={writeFile.isPending}
                  onClick={() =>
                    void saveNotes()
                      .then(() => toast("Answers saved", { variant: "success" }))
                      .catch(failed("Couldn't save the answers"))
                  }
                >
                  <Save strokeWidth={1.5} />
                  Save answers
                </Button>
                {reviseBlocked ? (
                  <Tooltip content={reviseBlocked}>
                    <span tabIndex={0} className="focus-ring rounded-sm">
                      <Button disabled>
                        <Sparkles strokeWidth={1.5} />
                        Revise
                      </Button>
                    </span>
                  </Tooltip>
                ) : (
                  <Button onClick={revise} disabled={start.isPending}>
                    <Sparkles strokeWidth={1.5} />
                    Revise
                  </Button>
                )}
                <span className="text-xs text-fg-muted">
                  {reviseBlocked && !busy
                    ? reviseBlocked
                    : notesChanged
                      ? "Notes not saved yet."
                      : `discussed/${info.name}.md`}
                </span>
              </div>
            </Card>
          )}

          <section aria-label="Suggested comments" className="flex flex-col gap-3">
            <h2 className="text-base font-semibold tracking-tight">
              Suggested comments{" "}
              <span className="font-mono text-xs font-normal text-fg-muted">{placed.length}</span>
            </h2>
            {placed.length === 0 && (
              <p className="text-sm text-fg-muted">The report suggests no comments.</p>
            )}
            {placed.map(renderComment)}
          </section>

          <section className="flex flex-col gap-2">
            <label htmlFor="review-summary" className="text-base font-semibold tracking-tight">
              Review summary
            </label>
            <p className="text-[13px] text-fg-muted">
              The draft review's own text, above any questions you ask on the PR.
            </p>
            <Textarea
              id="review-summary"
              value={state.summary}
              rows={3}
              readOnly={readOnly}
              placeholder="e.g. A couple of things on the middleware before this goes in."
              onChange={(e) => update((s) => ({ ...s, summary: e.target.value }))}
            />
          </section>

          <details className="rounded-md border border-border bg-bg-subtle">
            <summary className="cursor-pointer px-4 py-2.5 text-sm font-medium text-fg-muted hover:text-fg">
              Full report
            </summary>
            <div className="border-t border-border px-4 py-3">
              <Markdown text={report.markdown} />
            </div>
          </details>
        </TabsContent>

        {!readOnly && (
          <TabsContent value="files" className="flex flex-col gap-4">
            {replies.length > 0 && (
              <Card className="flex flex-col gap-3 p-4">
                <h2 className="text-sm font-semibold">Replies to earlier comments</h2>
                <p className="text-xs text-fg-muted">
                  Approved replies go into your draft under the comment they answer.
                </p>
                {replies.map(renderComment)}
              </Card>
            )}
            {offDiff.length > 0 && (
              <Card className="flex flex-col gap-3 p-4">
                <h2 className="text-sm font-semibold">Comments on files this PR doesn't change</h2>
                <p className="text-xs text-fg-muted">
                  GitHub can't take these inline. Approved ones go in the review text.
                </p>
                {offDiff.map(renderComment)}
              </Card>
            )}
            <FilesView
              files={files}
              comments={onDiff}
              lineOf={(c) => lineOf(c, commentState(state, c.id))}
              renderComment={renderComment}
            />
          </TabsContent>
        )}

        <TabsContent value="conversation">
          <Conversation pr={pr} />
        </TabsContent>

        {!readOnly && sinceFiles && (
          <TabsContent value="since" className="flex flex-col gap-3">
            <p className="text-sm text-fg-muted">
              What changed since the last round reviewed it. After a rebase, this includes what came
              in from the base branch.
            </p>
            <FilesView files={sinceFiles} anchor="since" empty="Nothing changed since." />
          </TabsContent>
        )}
      </Tabs>

      {!readOnly && (
        <DraftReviewDialog
          open={draftOpen}
          onOpenChange={(open) => {
            setDraftOpen(open);
            if (!open) setPosted(null);
          }}
          built={built}
          threads={threads}
          confirm={postFound.tool?.confirm ?? null}
          canPost={
            postTool
              ? null
              : `This App's publish tool, ${POST_REVIEW.projectId}/${POST_REVIEW.toolId}, wasn't found.`
          }
          posting={posting}
          run={postedRun}
          result={result}
          onPost={post}
        />
      )}

      {asking && (
        <CommentChat
          key={asking.id}
          app={app}
          info={info}
          comment={asking}
          body={commentState(state, asking.id).body ?? asking.body}
          conversation={
            asking.replyTo !== null ? conversationOf(allThreads, asking.replyTo) : undefined
          }
          pr={pr}
          client={runs.client}
          account={runs.runs.find((r) => r.account)?.account ?? null}
          open
          onOpenChange={(open) => !open && setAsking(null)}
        />
      )}

      <ChooseClient
        tool={runs.tool}
        open={askClient !== null}
        onOpenChange={(open) => !open && setAskClient(null)}
        onChoose={(client) => {
          const go = askClient;
          setAskClient(null);
          go?.(client);
        }}
      />
    </Frame>
  );
}

/** The draft review on GitHub: when it was created, or how it was submitted, and its link. */
function DraftOnGitHub({
  result,
  onError,
}: {
  result: DraftResult;
  onError: (what: string) => (err: unknown) => void;
}) {
  const open = (url: string) => void ipc.openUrl(url).catch(onError("Couldn't open the review"));
  const { submitted } = result;
  return (
    <span className="flex flex-wrap items-center gap-x-2 gap-y-1 text-fg-muted">
      {submitted ? (
        <>
          <span className="text-fg">
            Submitted as {eventLabel(submitted.event)}
            {submitted.at && (
              <>
                {" · "}
                <span title={formatDateTime(submitted.at)}>{formatRelative(submitted.at)}</span>
              </>
            )}
          </span>
          <LinkButton onClick={() => open(submitted.url)}>Open it on GitHub</LinkButton>
        </>
      ) : (
        <>
          Draft review on GitHub
          {result.createdAt && (
            <span title={formatDateTime(result.createdAt)}>
              · created {formatRelative(result.createdAt)}
            </span>
          )}
          <LinkButton onClick={() => open(result.url)}>Open it on GitHub</LinkButton>
        </>
      )}
    </span>
  );
}

function LinkButton({ onClick, children }: { onClick: () => void; children: ReactNode }) {
  return (
    <button
      type="button"
      onClick={onClick}
      className="focus-ring inline-flex items-center gap-1 rounded-sm text-accent hover:underline"
    >
      {children}
      <ExternalLink className="size-4" strokeWidth={1.5} />
    </button>
  );
}

/**
 * Submits the draft review on GitHub as a comment, an approval or a request
 * for changes, through code-review's `submit-review.ts`, with the review text
 * written here, as GitHub's Finish your review does. It starts as the text the
 * draft was created with; a changed text is saved into the result file first,
 * which is where `submit-review.ts` reads it.
 */
function SubmitReview({
  app,
  name,
  result,
  file,
  sha,
  allowed,
  onFinished,
}: {
  app: AppSummary;
  name: string;
  result: DraftResult;
  /** The result file as read, for saving a changed review text into it. */
  file: AppFileText;
  /** The commit this round of the report reviewed. */
  sha: string;
  /** The words the PR's diff uses, which the review text may use too. */
  allowed: ReadonlySet<Mention>;
  onFinished: () => void;
}) {
  const tool = appTool(app, `${SUBMIT_REVIEW.projectId}/${SUBMIT_REVIEW.toolId}`);
  const found = useTool(tool?.projectId, tool?.toolId);
  const start = useStartAppRun(app);
  const isSubmitRun = (run: Run) =>
    String(run.inputs.params.result ?? "").endsWith(`/${draftResultPath(name)}`);
  const runs = useAppRuns(app, tool, {
    search: name,
    onFinish: (run) => {
      if (isSubmitRun(run)) onFinished();
    },
  });
  const [event, setEvent] = useState<ReviewEvent>("COMMENT");
  const [text, setText] = useState(result.body);
  const [view, setView] = useState("write");
  const write = useWriteAppFile(app);
  const [confirming, setConfirming] = useState(false);
  const [started, setStarted] = useState<Run | null>(null);
  const [submitting, setSubmitting] = useState(false);

  const list = runs.data ?? [];
  const last = started
    ? (list.find((r) => r.id === started.id) ?? started)
    : (list.find(isSubmitRun) ?? null);
  const going = last && isActive(last) ? last : null;
  const now = useNow(!!going);

  const hits = attributionLines(text, allowed);
  const blocked = !tool
    ? `This App's tool ${SUBMIT_REVIEW.projectId}/${SUBMIT_REVIEW.toolId} wasn't found.`
    : null;

  const submit = () => {
    if (!tool) return;
    setSubmitting(true);
    void (async () => {
      if (text !== result.body) {
        await write.mutateAsync({
          path: draftResultPath(name),
          text: withDraftBody(file.text, text),
          version: file.version,
        });
      }
      const path = await ipc.appFilePath(app.projectId, app.id, draftResultPath(name));
      const run = await start.mutateAsync({
        tool,
        inputs: { params: { result: path, event }, env: {} },
        confirmed: true,
      });
      setStarted(run);
      setConfirming(false);
    })()
      .catch((err: unknown) =>
        toast("Couldn't submit the review", {
          description: err instanceof Error ? err.message : String(err),
          variant: "error",
        }),
      )
      .finally(() => setSubmitting(false));
  };

  return (
    <Card className="flex flex-col gap-4 p-4" role="region" aria-label="Submit review">
      <div className="flex flex-col gap-1">
        <h2 className="text-base font-semibold tracking-tight">Submit review</h2>
        <p className="text-[13px] text-fg-muted">
          GitHub doesn't show the review text until the draft is submitted, and submitting it from
          Finish your review on GitHub can lose it. Submit it here instead.
        </p>
        {result.commit_id && sha && !sha.startsWith(result.commit_id) && (
          <p className="text-[13px] text-warning">
            The draft is on commit <span className="font-mono">{result.commit_id.slice(0, 7)}</span>
            , from an earlier round of this report.
          </p>
        )}
      </div>

      <Tabs value={view} onValueChange={setView} className="flex flex-col gap-2">
        <TabsList aria-label="Review text" className="h-9">
          <TabsTrigger value="write" className="h-8">
            Write
          </TabsTrigger>
          <TabsTrigger value="preview" className="h-8">
            Preview
          </TabsTrigger>
        </TabsList>
        <TabsContent value="write" className="pt-0">
          <Textarea
            aria-label="Review text"
            value={text}
            rows={5}
            readOnly={!!going}
            placeholder="Leave a comment"
            onChange={(e) => setText(e.target.value)}
          />
        </TabsContent>
        <TabsContent value="preview" className="pt-0">
          <div className="min-h-24 rounded-sm border border-border bg-bg px-3 py-2 text-sm">
            {text.trim() ? (
              <Markdown text={text} />
            ) : (
              <p className="text-fg-muted">Nothing to preview.</p>
            )}
          </div>
        </TabsContent>
        <p className="text-xs text-fg-muted">
          {text.trim()
            ? "Shown at the top of your review. Starts as the draft's text."
            : "No review text: only the draft's comments are submitted."}
        </p>
      </Tabs>

      {hits.length > 0 && (
        <div
          role="alert"
          className="flex gap-2 rounded-sm border border-error/40 bg-error/5 px-3 py-2 text-sm text-error"
        >
          <ShieldAlert className="mt-0.5 size-4 shrink-0" strokeWidth={1.5} />
          <div className="min-w-0">
            <span className="font-medium">
              It mentions Claude, Anthropic or AI where the PR doesn't, or credits them, so it can't
              be submitted. Edit the review text.
            </span>
            <ul aria-label="Attribution" className="mt-1 flex flex-col gap-0.5 font-mono text-xs">
              {hits.map((h, i) => (
                <li key={`${i}:${h}`}>{h}</li>
              ))}
            </ul>
          </div>
        </div>
      )}
      {blocked && <p className="text-sm text-error">{blocked}</p>}

      {going ? (
        <span className="flex items-center gap-2 text-sm">
          <span className="text-fg-muted">Submitting as {eventLabel(event)}</span>
          <RunLine run={going} now={now} />
        </span>
      ) : (
        <div className="flex flex-wrap items-center gap-3">
          <Segmented
            aria-label="Submit as"
            value={event}
            onValueChange={setEvent}
            options={REVIEW_EVENTS}
          />
          <Button
            variant="primary"
            disabled={hits.length > 0 || !!blocked || start.isPending}
            onClick={() => setConfirming(true)}
          >
            <Send strokeWidth={1.5} />
            Submit
          </Button>
          {last && (last.status === "failed" || last.status === "lost") && (
            <span className="flex items-center gap-2 text-sm text-error">
              The last submit failed.
              <Link to={`/runs/${last.id}`} className="text-accent hover:underline">
                Open the run
              </Link>
            </span>
          )}
        </div>
      )}

      <Dialog open={confirming} onOpenChange={setConfirming}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Submit review as {eventLabel(event)}?</DialogTitle>
            <DialogDescription>
              {found.tool?.confirm ??
                "Submits your draft review on GitHub. Everyone on the PR will see it."}
            </DialogDescription>
          </DialogHeader>
          <DialogBody className="text-sm text-fg-muted">
            Submits the draft on{" "}
            <span className="font-mono text-fg">
              {result.repo}#{result.pr}
            </span>{" "}
            as <span className="font-medium text-fg">{eventLabel(event)}</span>,{" "}
            {text.trim() ? "with the review text above." : "with no review text."}
          </DialogBody>
          <DialogFooter>
            <Button onClick={() => setConfirming(false)}>Cancel</Button>
            <Button variant="primary" disabled={submitting} onClick={submit}>
              {submitting ? "Submitting…" : `Submit as ${eventLabel(event)}`}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </Card>
  );
}

function SaveStatus({ status }: { status: ReturnType<typeof useAutosave>["status"] }) {
  if (status.kind === "idle") return null;
  if (status.kind === "error") {
    return (
      <span role="alert" className="text-error">
        Your decisions weren't saved: {status.message}
      </span>
    );
  }
  return (
    <span className="text-xs text-fg-subtle" aria-live="polite">
      {status.kind === "saving" ? "Saving…" : "Saved"}
    </span>
  );
}

function ReReviewButton({
  disabled,
  onStart,
}: {
  disabled: boolean;
  onStart: (full: boolean) => void;
}) {
  const [open, setOpen] = useState(false);
  const [full, setFull] = useState(false);
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger asChild>
        <Button disabled={disabled}>
          <RefreshCw strokeWidth={1.5} />
          Re-review
        </Button>
      </PopoverTrigger>
      <PopoverContent className="flex flex-col gap-3" aria-label="Re-review">
        <p className="text-sm text-fg-muted">
          A follow-up review of the commits since this one. With no new commits, nothing runs.
        </p>
        <label className="flex items-center gap-2 text-sm text-fg">
          <Checkbox checked={full} onCheckedChange={(on) => setFull(on === true)} />
          Full review
        </label>
        <Button
          variant="primary"
          onClick={() => {
            setOpen(false);
            onStart(full);
          }}
        >
          Start
        </Button>
      </PopoverContent>
    </Popover>
  );
}

/** Asks which client to run on when no earlier run of this PR says. */
function ChooseClient({
  tool,
  open,
  onOpenChange,
  onChoose,
}: {
  tool: ToolRef | null;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onChoose: (client: string) => void;
}) {
  const found = useTool(tool?.projectId, tool?.toolId);
  // Only the repos the agent is for, when it's marked for some clients.
  const project =
    found.project && found.tool ? scopedProject(found.project, found.tool) : found.project;
  const [client, setClient] = useState("");
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Which client?</DialogTitle>
          <DialogDescription>
            No earlier run of this PR says which client it's for. Choose the repo's client.
          </DialogDescription>
        </DialogHeader>
        <DialogBody>
          {project ? (
            <ClientPicker project={project} value={client} onChange={setClient} />
          ) : (
            <p className="text-sm text-fg-muted">The code-review agent wasn't found.</p>
          )}
        </DialogBody>
        <DialogFooter>
          <Button onClick={() => onOpenChange(false)}>Cancel</Button>
          <Button variant="primary" disabled={!client} onClick={() => onChoose(client)}>
            Continue
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
