/**
 * Agent sessions: the Runs page's Agent sessions view (`AgentSessions`), a run's sessions
 * (`RunSessions`), and this page, one session replayed with its graph, timeline, inspector and
 * playhead.
 */
import { useState } from "react";
import { Link, useParams } from "react-router";
import { useQuery } from "@tanstack/react-query";
import { CircleAlert, Pause, Play, SearchX } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";
import { Page } from "@/components/ui/page";
import { Segmented } from "@/components/ui/segmented";
import { Skeleton } from "@/components/ui/skeleton";
import { StatusDot } from "@/components/ui/status-dot";
import { formatDateTime, formatDuration } from "@/features/runs/format";
import { useNow } from "@/features/runs/useNow";
import { ipc, IpcError, type SessionView } from "@/lib/ipc";
import { useProjects } from "@/lib/queries";
import { cn } from "@/lib/utils";
import { formatCost, formatTokens, isLive, plural, sessionStatus } from "./format";
import { Graph } from "./Graph";
import { Inspector } from "./Inspector";
import { span, type GraphMode } from "./model";
import { agentKeys } from "./queries";
import type { Selection } from "./selection";
import { SessionFlags } from "./SessionsTable";
import { Timeline } from "./Timeline";
import { usePlayback } from "./usePlayback";

function useSessionParams() {
  const params = useParams();
  return { projectId: params.projectId ?? "", id: params["*"] ?? "" };
}

function useSession(projectId: string, id: string) {
  return useQuery({
    queryKey: [...agentKeys.all, "view", projectId, id],
    queryFn: () => ipc.agentSession(projectId, id),
    // Re-read every 2 s while the session is going; Rust re-parses the log
    // only when it has changed.
    refetchInterval: (query) =>
      query.state.data && isLive(query.state.data.summary) ? 2000 : false,
  });
}

/** A replayable view of one agent session: its graph, timeline and inspector. */
export function SessionPage() {
  const { projectId, id } = useSessionParams();
  const query = useSession(projectId, id);

  if (query.isPending) {
    return (
      <div className="px-8 py-8" aria-busy="true">
        <Skeleton className="h-8 w-72" />
        <Skeleton className="mt-3 h-4 w-96" />
        <Skeleton className="mt-8 h-64 w-full" />
      </div>
    );
  }
  if (query.isError) {
    const missing = query.error instanceof IpcError && query.error.error.kind === "notFound";
    return (
      <Page title={missing ? "Session not found" : "Couldn't read this session"}>
        <EmptyState
          icon={missing ? SearchX : CircleAlert}
          title={
            missing ? "This log isn't among the project's agent logs" : "Couldn't read the log"
          }
          description={missing ? "It may have been moved or deleted." : query.error.message}
        />
      </Page>
    );
  }
  return <SessionScreen key={id} projectId={projectId} view={query.data} />;
}

function SessionScreen({ projectId, view }: { projectId: string; view: SessionView }) {
  const live = isLive(view.summary);
  const now = useNow(live);
  const { start, end } = span(view, live, now);
  const playback = usePlayback(start, end);
  const { t } = playback;
  const [mode, setMode] = useState<GraphMode>(view.agents.length <= 8 ? "expanded" : "aggregated");
  const [selection, setSelection] = useState<Selection>({ kind: "agent", index: 0 });
  const select = (s: Selection) => {
    setSelection(s);
    playback.hold();
  };
  const single = view.agents.length === 1;

  return (
    <div className="flex h-full flex-col">
      <Header projectId={projectId} view={view} live={live} now={now} />
      <Controls start={start} end={end} live={live} playback={playback} />
      <div className="flex min-h-0 flex-1">
        <div className="flex min-w-0 flex-1 flex-col overflow-y-auto">
          {!single && (
            <section aria-label="Graph" className="border-b border-border">
              <div className="flex items-center justify-between px-6 pt-4">
                <h2 className="text-sm font-medium">Agents</h2>
                <div className="flex items-center gap-4">
                  <Legend />
                  <Segmented
                    aria-label="Graph"
                    value={mode}
                    onValueChange={setMode}
                    options={[
                      { value: "aggregated", label: "By role" },
                      { value: "expanded", label: "Each agent" },
                    ]}
                  />
                </div>
              </div>
              <Graph
                view={view}
                mode={mode}
                live={live}
                t={t}
                start={start}
                end={end}
                selection={selection}
                onSelect={select}
              />
            </section>
          )}
          <section aria-label="Timeline" className="pb-14">
            <Timeline
              view={view}
              live={live}
              t={t}
              start={start}
              end={end}
              selection={selection}
              onSelect={select}
              onSeek={playback.seek}
            />
          </section>
        </div>
        <aside
          aria-label="Inspector"
          className="w-[340px] shrink-0 overflow-y-auto border-l border-border bg-bg-subtle p-5"
        >
          <Inspector
            view={view}
            mode={mode}
            live={live}
            t={t}
            start={start}
            selection={selection}
            onSelect={select}
          />
        </aside>
      </div>
    </div>
  );
}

function Header({
  projectId,
  view,
  live,
  now,
}: {
  projectId: string;
  view: SessionView;
  live: boolean;
  now: number;
}) {
  const s = view.summary;
  const { status, label } = sessionStatus(s, now);
  const { start, end } = span(view, live, now);
  return (
    <header className="flex flex-col gap-2 border-b border-border px-8 pt-6 pb-4">
      <div className="flex items-center gap-3">
        <h1 className="truncate text-2xl font-semibold tracking-tight">
          {s.ticket ?? "Agent session"}
        </h1>
        <StatusDot status={status} label={label} />
        <SessionFlags session={s} />
      </div>
      <div className="flex flex-wrap items-center gap-x-4 gap-y-1 text-sm text-fg-muted">
        {s.startedAt && <span>{formatDateTime(s.startedAt)}</span>}
        <span className="font-mono text-xs">{formatDuration(end - start)}</span>
        <span>{plural(s.agents, "agent")}</span>
        <span>{plural(s.modelCalls, "model call")}</span>
        <span>
          peak context{" "}
          <span className="font-mono text-xs text-fg">{formatTokens(s.peakContext)}</span>
        </span>
        <span className="font-mono text-xs text-fg">{formatCost(s.costUsd)}</span>
        {s.runId ? (
          <Link
            to={`/runs/${s.runId}`}
            className="focus-ring rounded-sm text-accent hover:underline"
          >
            Open run
          </Link>
        ) : (
          <span className="text-fg-subtle">Started outside DevSpace</span>
        )}
        {view.claudeCodeVersion && (
          <Badge className="font-mono">Claude Code {view.claudeCodeVersion}</Badge>
        )}
      </div>
      <code className="truncate font-mono text-xs text-fg-subtle select-text" title={s.id}>
        {projectId}/{s.id}
      </code>
    </header>
  );
}

function Controls({
  start,
  end,
  live,
  playback,
}: {
  start: number;
  end: number;
  live: boolean;
  playback: ReturnType<typeof usePlayback>;
}) {
  const { t, follow, playing, speed } = playback;
  return (
    <div className="flex h-12 shrink-0 items-center gap-3 border-b border-border bg-bg-subtle px-8">
      <Button
        variant="ghost"
        size="icon-sm"
        aria-label={playing ? "Pause" : "Play"}
        onClick={playback.toggle}
      >
        {playing ? <Pause strokeWidth={1.5} /> : <Play strokeWidth={1.5} />}
      </Button>
      {live && (
        <Button
          variant="ghost"
          size="sm"
          aria-pressed={follow}
          onClick={playback.goLive}
          className={cn(follow && "bg-bg-hover text-fg")}
        >
          <span
            className={cn(
              "size-2 rounded-full",
              follow ? "animate-pulse bg-error" : "bg-fg-subtle",
            )}
            aria-hidden
          />
          Live
        </Button>
      )}
      <input
        type="range"
        aria-label="Playhead"
        min={start}
        max={end}
        step={Math.max(1, (end - start) / 2000)}
        value={t}
        onChange={(e) => playback.seek(Number(e.target.value))}
        className="h-1 flex-1 cursor-pointer accent-fg"
      />
      <span className="w-32 shrink-0 text-right font-mono text-xs text-fg-muted">
        {formatDuration(t - start)} / {formatDuration(end - start)}
      </span>
      {speed > 1 && (
        <span className="shrink-0 font-mono text-xs text-fg-subtle" title="Replay speed">
          {speed < 10 ? speed.toFixed(1) : Math.round(speed)}×
        </span>
      )}
    </div>
  );
}

function Legend() {
  return (
    <div className="flex items-center gap-3 text-xs text-fg-muted">
      <span className="flex items-center gap-1.5">
        <span className="h-0.5 w-4 rounded-full bg-strand-task" aria-hidden />
        Task down
      </span>
      <span className="flex items-center gap-1.5">
        <span className="h-0.5 w-4 rounded-full bg-strand-result" aria-hidden />
        Result up
      </span>
    </div>
  );
}

/** Breadcrumb for the session route: `Project / ticket`. */
export function SessionCrumb() {
  const { projectId, id } = useSessionParams();
  const projects = useProjects();
  const session = useSession(projectId, id);
  return (
    <>
      <span data-tauri-drag-region className="text-fg-muted">
        {projects.data?.find((p) => p.id === projectId)?.name ?? projectId}
      </span>
      <span data-tauri-drag-region className="text-fg-subtle">
        /
      </span>
      <span data-tauri-drag-region className="font-medium text-fg">
        {session.data?.summary.ticket ?? "Agent session"}
      </span>
    </>
  );
}
