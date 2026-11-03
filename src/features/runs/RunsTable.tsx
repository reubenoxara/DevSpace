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
import type { Run } from "@/lib/ipc";
import { formatDateTime, formatRelative, runDuration } from "./format";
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
}: {
  runs: Run[];
  showTool?: boolean;
  projectName?: (projectId: string) => string;
  onProjectClick?: (projectId: string) => void;
}) {
  const navigate = useNavigate();
  const now = useNow(runs.some(isActive));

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
                aria-label={`${run.toolName}, ${run.status}, ${formatRelative(run.createdAt, now)}`}
                className="focus-ring rounded-sm"
              >
                <StatusDot status={run.status} />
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
