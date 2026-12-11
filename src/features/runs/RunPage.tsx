import { useEffect, useRef, useState } from "react";
import { Link, useLocation, useNavigate, useParams, useSearchParams } from "react-router";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  ArrowDownToLine,
  ChevronDown,
  ChevronUp,
  CircleAlert,
  Copy,
  FileText,
  FolderOpen,
  RotateCw,
  SearchX,
  Square,
  Trash2,
} from "lucide-react";
import { RunSessions } from "@/features/agents/RunSessions";
import { AttemptCompare } from "@/features/agent-editor/Attempts";
import { RefusalsView } from "@/features/agent-editor/Refusals";
import { refusedCount } from "@/features/agent-editor/model";
import { useRunRefusals } from "@/features/agent-editor/queries";
import { useMarkSeen } from "@/features/home/queries";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { EmptyState } from "@/components/ui/empty-state";
import { Input } from "@/components/ui/input";
import { Page } from "@/components/ui/page";
import { Skeleton } from "@/components/ui/skeleton";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { Markdown } from "@/features/outputs/Markdown";
import { PreviewView } from "@/features/outputs/PreviewView";
import { StatusDot } from "@/components/ui/status-dot";
import { toast } from "@/components/ui/toast-store";
import { Tooltip } from "@/components/ui/tooltip";
import { ipc, type Run, type RunReport } from "@/lib/ipc";
import { useTool } from "@/lib/queries";
import { cn } from "@/lib/utils";
import { ConfirmRunDialog } from "./ConfirmRunDialog";
import {
  formatArgv,
  formatDateTime,
  formatRelative,
  isAgentRun,
  reportIncomplete,
  runDuration,
} from "./format";
import { isActive, runKeys, useDeleteRun, useStartRun, useStopRun } from "./queries";
import { RunReadsView } from "./RunReadsView";
import { Terminal, type TerminalHandle } from "./Terminal";
import { useNow } from "./useNow";

export function RunPage() {
  const { runId = "" } = useParams();
  const query = useQuery({ queryKey: runKeys.get(runId), queryFn: () => ipc.getRun(runId) });

  if (query.isPending) {
    return (
      <div className="px-8 py-8" aria-busy="true">
        <Skeleton className="h-8 w-72" />
        <Skeleton className="mt-3 h-4 w-96" />
      </div>
    );
  }
  if (!query.data) {
    return (
      <Page title="Run not found">
        <EmptyState
          icon={SearchX}
          title="This run doesn't exist"
          description="It may have been deleted with old run history."
          action={
            <Button asChild variant="primary">
              <Link to="/runs">All runs</Link>
            </Button>
          }
        />
      </Page>
    );
  }
  return <RunView key={runId} run={query.data} />;
}

function RunView({ run }: { run: Run }) {
  const client = useQueryClient();
  const terminal = useRef<TerminalHandle>(null);
  const [follow, setFollow] = useState(true);
  const followRef = useRef(follow);
  const active = isActive(run);
  const activeRef = useRef(active);
  const now = useNow(active);
  // Seeing a finished run takes it off Home's Needs you.
  useMarkSeen(run.id, "run", !active);
  // The terminal's callbacks read these, so they don't need re-creating.
  useEffect(() => {
    followRef.current = follow;
    activeRef.current = active;
  }, [follow, active]);

  // Stream the log and status for as long as the page is open.
  useEffect(() => {
    const stream = ipc.streamRun(run.id, (event) => {
      if (event.kind === "output") {
        terminal.current?.write(event.data);
        if (followRef.current) terminal.current?.scrollToBottom();
      } else {
        client.setQueryData(runKeys.get(run.id), event.run);
        if (!isActive(event.run)) void client.invalidateQueries({ queryKey: runKeys.all });
      }
    });
    stream.started.catch((err: Error) =>
      toast("Couldn't show this run's output", { description: err.message, variant: "error" }),
    );
    return () => stream.cancel();
  }, [run.id, client]);

  // Tell the tool how big the terminal is once it's running, and focus it for
  // tools that ask questions.
  useEffect(() => {
    if (run.status !== "running") return;
    const size = terminal.current?.size();
    if (size) void ipc.resizeRun(run.id, size.cols, size.rows).catch(() => {});
    if (run.interactive) terminal.current?.focus();
  }, [run.status, run.id, run.interactive]);

  const output = (
    <>
      <Toolbar
        runId={run.id}
        terminal={terminal}
        follow={follow}
        onFollowChange={(on) => {
          setFollow(on);
          if (on) terminal.current?.scrollToBottom();
        }}
      />
      <div className="min-h-0 flex-1 bg-bg px-4 py-3">
        <Terminal
          ref={terminal}
          className="h-full"
          readOnly={!active}
          onData={(data) => {
            if (activeRef.current) void ipc.sendRunInput(run.id, data).catch(() => {});
          }}
          onResize={(cols, rows) => {
            if (activeRef.current) void ipc.resizeRun(run.id, cols, rows).catch(() => {});
          }}
        />
      </div>
    </>
  );

  return (
    <div className="flex h-full flex-col">
      <RunHeader run={run} now={now} />
      <AgentSessions run={run} />
      {isAgentRun(run) ? (
        <AgentRunTabs run={run} output={output} />
      ) : (
        <ScriptRunTabs run={run} output={output} />
      )}
    </div>
  );
}

/**
 * Output and Report, for runs of DevSpace's own agents. Opens on the report
 * once there is one, unless a tab was picked. The output stays mounted, so the
 * terminal keeps streaming while the report is shown.
 */
function AgentRunTabs({ run, output }: { run: Run; output: React.ReactNode }) {
  const finished = !isActive(run);
  const report = useQuery({
    queryKey: [...runKeys.report(run.id), finished],
    queryFn: () => ipc.runReport(run.id),
    enabled: finished,
  });
  const refusals = useRunRefusals(run.id, finished);
  const reads = useQuery({
    queryKey: ["runs", "reads", run.id, finished],
    queryFn: () => ipc.runReads(run.id),
    enabled: finished,
  });
  const attempts = useQuery({
    queryKey: ["runs", "compare", run.id, finished],
    queryFn: () => ipc.compareWithLastAttempt(run.id),
    enabled: finished,
  });
  // Every refusal, counted as the session header counts them.
  const refused = refusedCount(refusals.data);
  // Home's refused calls open the run on `?tab=refused`.
  const [params] = useSearchParams();
  const [picked, setPicked] = useState<string | null>(() =>
    params.get("tab") === "refused" ? "refused" : null,
  );
  const tab =
    picked === "refused" && refused === 0
      ? report.data
        ? "report"
        : "output"
      : (picked ?? (report.data ? "report" : "output"));
  // Looking at the Refused tab takes its calls off Home.
  useMarkSeen(run.id, "refusals", tab === "refused" && refused > 0);

  return (
    <Tabs value={tab} onValueChange={setPicked} className="flex min-h-0 flex-1 flex-col">
      <TabsList className="shrink-0 px-6">
        <TabsTrigger value="output">Output</TabsTrigger>
        <TabsTrigger value="report">Report</TabsTrigger>
        {reads.data && <TabsTrigger value="reads">Reads</TabsTrigger>}
        {attempts.data && <TabsTrigger value="compare">Compare with last attempt</TabsTrigger>}
        {refused > 0 && (
          <TabsTrigger value="refused">
            Refused <span className="font-mono text-xs text-warning">{refused}</span>
          </TabsTrigger>
        )}
      </TabsList>
      <TabsContent
        value="output"
        forceMount
        className="flex min-h-0 flex-1 flex-col pt-0 data-[state=inactive]:hidden"
      >
        {output}
      </TabsContent>
      <TabsContent value="report" className="min-h-0 flex-1 overflow-y-auto px-8 py-6">
        <RunReportView finished={finished} report={report} />
      </TabsContent>
      {reads.data && (
        <TabsContent value="reads" className="min-h-0 flex-1 overflow-y-auto px-8 py-6">
          <RunReadsView reads={reads.data} />
        </TabsContent>
      )}
      {attempts.data && (
        <TabsContent value="compare" className="min-h-0 flex-1 overflow-y-auto px-8 py-6">
          <AttemptCompare comparison={attempts.data} />
        </TabsContent>
      )}
      {refusals.data && (
        <TabsContent value="refused" className="min-h-0 flex-1 overflow-y-auto px-8 py-6">
          <RefusalsView runId={run.id} refusals={refusals.data} />
        </TabsContent>
      )}
    </Tabs>
  );
}

/**
 * A script's run: its output, a Report tab once it has finished and left a
 * `report.md` in its run folder (its fields for a pipeline's later steps), and
 * a Preview tab once it has finished, when its tool names a preview file.
 */
function ScriptRunTabs({ run, output }: { run: Run; output: React.ReactNode }) {
  const finished = !isActive(run);
  const { tool } = useTool(run.projectId, run.toolId);
  const report = useQuery({
    queryKey: [...runKeys.report(run.id), finished],
    queryFn: () => ipc.runReport(run.id),
    enabled: finished,
  });
  const preview = useQuery({
    queryKey: ["toolPreview", run.projectId, run.toolId, run.id],
    queryFn: () => ipc.readToolPreview(run.projectId, run.toolId),
    enabled: finished && !!tool?.preview,
  });
  const [picked, setPicked] = useState<string | null>(null);
  if (!report.data && !preview.data) return <>{output}</>;
  return (
    <Tabs
      value={picked ?? "output"}
      onValueChange={setPicked}
      className="flex min-h-0 flex-1 flex-col"
    >
      <TabsList className="shrink-0 px-6">
        <TabsTrigger value="output">Output</TabsTrigger>
        {report.data && <TabsTrigger value="report">Report</TabsTrigger>}
        {preview.data && (
          <TabsTrigger value="preview">{preview.data.label ?? "Preview"}</TabsTrigger>
        )}
      </TabsList>
      <TabsContent
        value="output"
        forceMount
        className="flex min-h-0 flex-1 flex-col pt-0 data-[state=inactive]:hidden"
      >
        {output}
      </TabsContent>
      {report.data && (
        <TabsContent value="report" className="min-h-0 flex-1 overflow-y-auto px-8 py-6">
          <RunReportView finished={finished} report={report} />
        </TabsContent>
      )}
      {preview.data && (
        <TabsContent value="preview" className="min-h-0 flex-1 overflow-y-auto px-8 py-6">
          <div className="mx-auto max-w-[1200px]">
            <PreviewView
              preview={preview.data}
              warning={previewWarning(run, preview.data.modified)}
              image={(path) => ipc.readToolPreviewImage(run.projectId, run.toolId, path)}
            />
          </div>
        </TabsContent>
      )}
    </Tabs>
  );
}

/**
 * The preview file is the tool's, not the run's: say so when it was written
 * outside this run. `modified` is in whole seconds, hence the second's slack.
 */
function previewWarning(run: Run, modified: number): string | undefined {
  const written = modified * 1000;
  if (run.endedAt && written > Date.parse(run.endedAt) + 1000) {
    return "Written again since this run ended, so it may not be what this run saw.";
  }
  if (run.startedAt && written + 1000 < Date.parse(run.startedAt)) {
    return "Written before this run started.";
  }
  return undefined;
}

function RunReportView({
  finished,
  report,
}: {
  finished: boolean;
  report: { data?: RunReport | null; isPending: boolean; error: Error | null };
}) {
  if (!finished) {
    return (
      <EmptyState
        icon={FileText}
        title="No report yet"
        description="The report appears here when the run finishes."
      />
    );
  }
  if (report.isPending) return <Skeleton className="h-40 w-full max-w-[78ch]" />;
  if (report.error) {
    return (
      <EmptyState
        icon={CircleAlert}
        title="Couldn't read the report"
        description={report.error.message}
      />
    );
  }
  if (!report.data) {
    return (
      <EmptyState
        icon={FileText}
        title="No report"
        description="This run didn't write one. Its output says why."
      />
    );
  }
  return (
    <div className="mx-auto flex max-w-[1200px] flex-col gap-3">
      {report.data.truncated && (
        <p className="text-xs text-fg-muted">Only the first 2 MB of the report is shown.</p>
      )}
      <Markdown text={report.data.text} />
    </div>
  );
}

/** The run's agent sessions, for tools whose project names its agent logs. */
function AgentSessions({ run }: { run: Run }) {
  const { project } = useTool(run.projectId, run.toolId);
  if (!project?.manifest?.agentLogs) return null;
  return <RunSessions projectId={run.projectId} runId={run.id} active={isActive(run)} />;
}

function RunHeader({ run, now }: { run: Run; now: number }) {
  const navigate = useNavigate();
  const { tool } = useTool(run.projectId, run.toolId);
  const stop = useStopRun();
  const start = useStartRun();
  const [confirming, setConfirming] = useState(false);
  const active = isActive(run);
  const duration = runDuration(run, now);

  const runAgain = (confirmed: boolean) =>
    start.mutate(
      { projectId: run.projectId, toolId: run.toolId, inputs: run.inputs, confirmed },
      {
        onSuccess: (r) => navigate(`/runs/${r.id}`),
        onError: (err) => {
          setConfirming(false);
          toast("Couldn't run it again", { description: err.message, variant: "error" });
        },
      },
    );

  return (
    <header className="flex flex-col gap-3 border-b border-border px-8 pt-6 pb-4">
      <div className="flex items-start justify-between gap-6">
        <div className="flex min-w-0 flex-col gap-1.5">
          <div className="flex items-center gap-3">
            <h1 className="truncate text-2xl font-semibold tracking-tight">
              {tool ? (
                <Link
                  to={`/tools/${encodeURIComponent(run.projectId)}/${encodeURIComponent(run.toolId)}`}
                  className="focus-ring rounded-sm hover:underline"
                >
                  {run.toolName}
                </Link>
              ) : (
                run.toolName
              )}
            </h1>
            <StatusDot status={run.status} />
            {reportIncomplete(run) && <ReportIncomplete status={run.reportStatus ?? ""} />}
          </div>
          <div className="flex flex-wrap items-center gap-x-4 gap-y-1 text-sm text-fg-muted">
            {run.client && <Badge className="font-mono">{run.client}</Badge>}
            {run.account && (
              <span aria-label={`Claude account ${run.account}`}>
                Claude account <span className="font-mono text-fg">{run.account}</span>
              </span>
            )}
            <span title={formatDateTime(run.createdAt)}>
              Started {formatRelative(run.startedAt ?? run.createdAt, now)}
            </span>
            {duration && <span className="font-mono text-xs">{duration}</span>}
            {run.exitCode !== null && (
              <span className="font-mono text-xs">exit {run.exitCode}</span>
            )}
            {run.trigger !== "manual" && <Badge variant="warning">{run.trigger}</Badge>}
          </div>
        </div>
        <div className="flex shrink-0 items-center gap-2">
          {active ? (
            <Button
              variant="destructive-ghost"
              className="border border-error/40"
              disabled={stop.isPending}
              onClick={() =>
                stop.mutate(run.id, {
                  onError: (err) =>
                    toast("Couldn't stop the run", { description: err.message, variant: "error" }),
                })
              }
            >
              <Square strokeWidth={1.5} />
              Stop
            </Button>
          ) : (
            <>
              <DeleteRunButton run={run} />
              <Tooltip
                content={tool ? "Run with the same inputs" : "This tool isn't in any manifest now"}
              >
                <span>
                  <Button
                    variant="primary"
                    disabled={!tool || start.isPending}
                    onClick={() => (tool?.confirm ? setConfirming(true) : runAgain(false))}
                  >
                    <RotateCw strokeWidth={1.5} />
                    Run again
                  </Button>
                </span>
              </Tooltip>
            </>
          )}
        </div>
      </div>

      <code
        className="block truncate font-mono text-xs text-fg-subtle select-text"
        title={formatArgv(run.argv)}
      >
        $ {formatArgv(run.argv)}
      </code>

      {run.error && (
        <div
          role="alert"
          className="flex items-start gap-2 rounded-sm border border-error/40 bg-error/5 px-3 py-2 text-sm text-error"
        >
          <CircleAlert className="mt-0.5 size-4 shrink-0" strokeWidth={1.5} />
          {run.error}
        </div>
      )}

      {tool?.confirm && (
        <ConfirmRunDialog
          open={confirming}
          onOpenChange={setConfirming}
          toolName={run.toolName}
          warning={tool.confirm}
          command={formatArgv(run.argv)}
          pending={start.isPending}
          onConfirm={() => runAgain(true)}
        />
      )}
    </header>
  );
}

/** "· report incomplete" beside a run's status, with the report's own words on hover. */
export function ReportIncomplete({ status }: { status: string }) {
  return (
    <Tooltip content={`The report says status: ${status}`}>
      <span className="text-sm text-warning">· report incomplete</span>
    </Tooltip>
  );
}

/** Deletes a finished run and its log, after asking, then goes back to the list it came from. */
function DeleteRunButton({ run }: { run: Run }) {
  const navigate = useNavigate();
  const location = useLocation();
  const client = useQueryClient();
  const remove = useDeleteRun();
  const [open, setOpen] = useState(false);

  const confirm = () =>
    remove.mutate(run.id, {
      onSuccess: () => {
        toast("Run deleted");
        // "default" is the first page the app opened; there's nothing to go back to.
        if (location.key === "default") void navigate("/runs", { replace: true });
        else void navigate(-1);
        client.removeQueries({ queryKey: runKeys.get(run.id) });
      },
      onError: (err) => {
        setOpen(false);
        toast("Couldn't delete the run", { description: err.message, variant: "error" });
      },
    });

  return (
    <>
      <Tooltip content="Delete run">
        <Button variant="ghost" size="icon" aria-label="Delete run" onClick={() => setOpen(true)}>
          <Trash2 strokeWidth={1.5} />
        </Button>
      </Tooltip>
      <Dialog open={open} onOpenChange={setOpen}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Delete this run?</DialogTitle>
            <DialogDescription>
              The {run.toolName} run from {formatDateTime(run.createdAt)} and its log are deleted
              from this Mac. This can't be undone.
            </DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <Button onClick={() => setOpen(false)}>Cancel</Button>
            <Button variant="destructive" onClick={confirm} disabled={remove.isPending}>
              Delete run
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </>
  );
}

function Toolbar({
  runId,
  terminal,
  follow,
  onFollowChange,
}: {
  runId: string;
  terminal: React.RefObject<TerminalHandle | null>;
  follow: boolean;
  onFollowChange: (on: boolean) => void;
}) {
  const [query, setQuery] = useState("");
  const [notFound, setNotFound] = useState(false);

  const find = (backwards: boolean) => {
    if (!query) return;
    const t = terminal.current;
    const found = backwards ? t?.findPrevious(query) : t?.findNext(query);
    setNotFound(!found);
    if (found) onFollowChange(false);
  };

  return (
    <div className="flex h-11 shrink-0 items-center gap-2 border-b border-border bg-bg-subtle px-8">
      <Input
        type="search"
        aria-label="Search output"
        placeholder="Search output…"
        value={query}
        onChange={(e) => {
          setQuery(e.target.value);
          setNotFound(false);
        }}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            find(e.shiftKey);
          }
        }}
        className={cn("h-7 w-60 text-xs", notFound && "border-error/60")}
      />
      <Tooltip content="Previous match (Shift+Enter)">
        <Button
          variant="ghost"
          size="icon-sm"
          aria-label="Previous match"
          onClick={() => find(true)}
        >
          <ChevronUp strokeWidth={1.5} />
        </Button>
      </Tooltip>
      <Tooltip content="Next match (Enter)">
        <Button variant="ghost" size="icon-sm" aria-label="Next match" onClick={() => find(false)}>
          <ChevronDown strokeWidth={1.5} />
        </Button>
      </Tooltip>

      <div className="ml-auto flex items-center gap-1">
        <Button
          variant="ghost"
          size="sm"
          aria-pressed={follow}
          onClick={() => onFollowChange(!follow)}
          className={cn(follow && "bg-bg-hover text-fg")}
        >
          <ArrowDownToLine strokeWidth={1.5} />
          Follow
        </Button>
        <Button
          variant="ghost"
          size="sm"
          onClick={() => {
            const text = terminal.current?.text() ?? "";
            void navigator.clipboard
              .writeText(text)
              .then(() => toast("Copied the output"))
              .catch(() => toast("Couldn't copy the output", { variant: "error" }));
          }}
        >
          <Copy strokeWidth={1.5} />
          Copy
        </Button>
        <Button
          variant="ghost"
          size="sm"
          onClick={() =>
            void ipc
              .revealRunLog(runId)
              .catch((err: Error) =>
                toast("Couldn't show the log", { description: err.message, variant: "error" }),
              )
          }
        >
          <FolderOpen strokeWidth={1.5} />
          Show log in Finder
        </Button>
      </div>
    </div>
  );
}

/** Breadcrumb for the run route: the tool's name. */
export function RunCrumb() {
  const { runId = "" } = useParams();
  const { data } = useQuery({ queryKey: runKeys.get(runId), queryFn: () => ipc.getRun(runId) });
  return (
    <span data-tauri-drag-region className="font-medium text-fg">
      {data?.toolName ?? runId}
    </span>
  );
}
