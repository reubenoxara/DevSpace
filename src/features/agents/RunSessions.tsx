import { Link } from "react-router";
import { StatusDot } from "@/components/ui/status-dot";
import { useNow } from "@/features/runs/useNow";
import type { AgentSession } from "@/lib/ipc";
import {
  formatCost,
  formatTokens,
  isLive,
  plural,
  sessionDuration,
  sessionPath,
  sessionStatus,
} from "./format";
import { useAgentSessions } from "./queries";
import { SessionFlags } from "./SessionsTable";

/**
 * The agent sessions a run wrote, as one line each under the run's header.
 * Shows nothing for runs that wrote none (a dry run, a script).
 */
export function RunSessions({
  projectId,
  runId,
  active,
}: {
  projectId: string;
  runId: string;
  active: boolean;
}) {
  const { data } = useAgentSessions(projectId, { runId, watch: active });
  const now = useNow(!!data?.some((s) => isLive(s)));
  if (!data?.length) return null;

  return (
    <section
      aria-label="Agent sessions"
      className="flex flex-col gap-1.5 border-b border-border px-8 py-2.5"
    >
      {data.map((s) => (
        <SessionLine key={s.id} projectId={projectId} session={s} now={now} />
      ))}
    </section>
  );
}

function SessionLine({
  projectId,
  session: s,
  now,
}: {
  projectId: string;
  session: AgentSession;
  now: number;
}) {
  const { status, label } = sessionStatus(s, now);
  const duration = sessionDuration(s, now);
  return (
    <div className="flex flex-wrap items-center gap-x-4 gap-y-1 text-sm">
      <span className="font-medium">Agent session</span>
      {s.ticket && <span className="font-mono text-xs">{s.ticket}</span>}
      <StatusDot status={status} label={label} />
      <span className="text-fg-muted">
        {plural(s.agents, "agent")}, {plural(s.modelCalls, "model call")}
      </span>
      {s.peakContext > 0 && (
        <span className="text-fg-muted">
          peak context{" "}
          <span className="font-mono text-xs text-fg">{formatTokens(s.peakContext)}</span>
        </span>
      )}
      {duration && <span className="font-mono text-xs text-fg-muted">{duration}</span>}
      <span className="font-mono text-xs">{formatCost(s.costUsd)}</span>
      <SessionFlags session={s} />
      <Link
        to={sessionPath(projectId, s.id)}
        className="focus-ring ml-auto rounded-sm text-accent hover:underline"
      >
        View agents
      </Link>
    </div>
  );
}
