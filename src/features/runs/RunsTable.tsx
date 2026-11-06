import { Link, useNavigate } from "react-router";
import { Badge } from "@/components/ui/badge";
import { StatusDot } from "@/components/ui/status-dot";
import { Tooltip } from "@/components/ui/tooltip";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import { formatCost, plural } from "@/features/agents/format";
import type { AgentSession, Run } from "@/lib/ipc";
import { formatDateTime, formatRelative, reportIncomplete, runDuration } from "./format";
import { isActive } from "./queries";
import { useNow } from "./useNow";

/**
 * Runs, newest first. Rows open the run. With `onProjectClick`, the project
 * under each tool's name is a button that filters to that project.
 */
export function RunsTable({
  runs,
  showTool = true,
  projectName = (id) => id,
  onProjectClick,
  sessions = [],
}: {
  runs: Run[];
  showTool?: boolean;
  projectName?: (projectId: string) => string;
  onProjectClick?: (projectId: string) => void;
  /** Agent sessions, to show the agents and cost of the runs that wrote them. */
  sessions?: AgentSession[];
}) {
  const navigate = useNavigate();
  const now = useNow(runs.some(isActive));
  const byRun = new Map<string, AgentSession[]>();
  for (const s of sessions) {
    if (s.runId) byRun.set(s.runId, [...(byRun.get(s.runId) ?? []), s]);
  }

  return (
    <Table aria-label="Runs">
      <TableHeader>
        <TableRow className="hover:bg-transparent">
          <TableHead className="w-32">Status</TableHead>
          {showTool && <TableHead>Tool</TableHead>}
          <TableHead>Inputs</TableHead>
          <TableHead className="w-28">Started</TableHead>
          <TableHead className="w-24 text-right">Duration</TableHead>
        </TableRow>
      </TableHeader>
      <TableBody>
        {runs.map((run) => (
          <TableRow
            key={run.id}
            onClick={() => navigate(`/runs/${run.id}`)}
            className="cursor-pointer"
          >
            <TableCell>
              <Link
                to={`/runs/${run.id}`}
                onClick={(e) => e.stopPropagation()}
                aria-label={`${run.toolName}, ${run.status}${reportIncomplete(run) ? ", report incomplete" : ""}, ${formatRelative(run.createdAt, now)}`}
                className="focus-ring flex items-center gap-1.5 rounded-sm"
              >
                <StatusDot status={run.status} />
                {reportIncomplete(run) && (
                  <span
                    className="text-xs whitespace-nowrap text-warning"
                    title={`The report says status: ${run.reportStatus}`}
                  >
                    · report incomplete
                  </span>
                )}
              </Link>
            </TableCell>
            {showTool && (
              <TableCell>
                <span className="font-medium">{run.toolName}</span>
                {onProjectClick ? (
                  <Tooltip content={`Only ${projectName(run.projectId)} runs`}>
                    <button
                      type="button"
                      onClick={(e) => {
                        e.stopPropagation();
                        onProjectClick(run.projectId);
                      }}
                      className="focus-ring ml-2 rounded-sm text-xs text-fg-subtle transition-colors hover:text-fg hover:underline"
                    >
                      {projectName(run.projectId)}
                    </button>
                  </Tooltip>
                ) : (
                  <span className="ml-2 text-xs text-fg-subtle">{projectName(run.projectId)}</span>
                )}
              </TableCell>
            )}
            <TableCell className="max-w-0">
              <div className="flex items-center gap-2">
                {run.client && <Badge className="font-mono">{run.client}</Badge>}
                {run.trigger !== "manual" && <Badge variant="warning">{run.trigger}</Badge>}
                <span className="truncate font-mono text-xs text-fg-muted">
                  {run.argv.slice(1).join(" ")}
                </span>
                <AgentsBadge sessions={byRun.get(run.id)} />
              </div>
            </TableCell>
            <TableCell className="text-fg-muted" title={formatDateTime(run.createdAt)}>
              {formatRelative(run.createdAt, now)}
            </TableCell>
            <TableCell className="text-right font-mono text-xs text-fg-muted">
              {runDuration(run, now) ?? "—"}
            </TableCell>
          </TableRow>
        ))}
      </TableBody>
    </Table>
  );
}

/** A run's agent sessions in brief: `3 agents · $2.31`. */
function AgentsBadge({ sessions }: { sessions: AgentSession[] | undefined }) {
  if (!sessions?.length) return null;
  const agents = sessions.reduce((n, s) => n + s.agents, 0);
  const priced = sessions.filter((s) => s.costUsd !== null);
  const cost = priced.reduce((sum, s) => sum + (s.costUsd ?? 0), 0);
  return (
    <Badge
      className="ml-auto shrink-0 font-mono"
      title={`${plural(sessions.length, "agent session")}: ${plural(agents, "agent")}`}
    >
      {plural(agents, "agent")}
      {priced.length > 0 && ` · ${formatCost(cost)}`}
    </Badge>
  );
}
