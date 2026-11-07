import { Link } from "react-router";
import { StatusDot } from "@/components/ui/status-dot";
import type { Run } from "@/lib/ipc";
import { formatDateTime, formatDuration } from "@/features/runs/format";

/** A queued or running run: its status dot, how long it's been going and a link to its page. */
export function RunLine({ run, now, label }: { run: Run; now: number; label?: string }) {
  const going = run.status === "running" && run.startedAt;
  return (
    <span className="inline-flex min-w-0 items-center gap-2 text-[13px]">
      <StatusDot status={run.status} />
      {label && <span className="truncate font-mono text-xs text-fg">{label}</span>}
      <span className="font-mono text-xs text-fg-muted" title={formatDateTime(run.createdAt)}>
        {going
          ? formatDuration(now - Date.parse(run.startedAt ?? run.createdAt))
          : `waiting ${formatDuration(now - Date.parse(run.createdAt))}`}
      </span>
      <Link to={`/runs/${run.id}`} className="text-accent hover:underline">
        Open run
      </Link>
    </span>
  );
}
