import { useQuery } from "@tanstack/react-query";
import { Link } from "react-router";
import { Button } from "@/components/ui/button";
import { formatRelative } from "@/features/runs/format";
import { ipc } from "@/lib/ipc";

/**
 * Agent runs going and waiting: "2 running · 3 queued", why each waits, and
 * accounts paused after a rate-limit rejection. Shown only while something
 * waits or is paused.
 */
export function QueueStrip() {
  const queue = useQuery({
    queryKey: ["runQueue"],
    queryFn: ipc.runQueue,
    refetchInterval: 3000,
  });
  const q = queue.data;
  const paused = Object.entries(q?.paused ?? {});
  if (!q || (q.queued.length === 0 && paused.length === 0)) return null;
  return (
    <section
      aria-label="Queue"
      className="mb-6 flex flex-col gap-2 rounded-lg border border-border bg-bg-subtle p-4"
    >
      <h2 className="text-sm font-medium">
        {q.running} running · {q.queued.length} queued
        <span className="ml-2 font-normal text-fg-muted">
          (at most {q.limits.agents || "any number of"} agent runs at once,{" "}
          {q.limits.perAccount || "any number"} per account)
        </span>
      </h2>
      {paused.map(([account, until]) => (
        <div key={account} className="flex items-center gap-3 text-[13px] text-warning">
          <span>
            The {account} account is paused until {new Date(until).toLocaleTimeString()} after a
            rate-limit rejection.
          </span>
          <Button
            size="sm"
            variant="ghost"
            onClick={() => void ipc.resumeAccount(account).then(() => queue.refetch())}
          >
            Resume now
          </Button>
        </div>
      ))}
      {q.queued.length > 0 && (
        <ul className="flex flex-col divide-y divide-border text-[13px]">
          {q.queued.map((r) => (
            <li key={r.runId} className="flex items-center gap-3 py-1.5">
              <Link to={`/runs/${r.runId}`}>{r.toolName}</Link>
              <span className="font-mono text-xs text-fg-muted">{r.account}</span>
              <span className="text-fg-muted">{r.reason}</span>
              <span className="ml-auto text-xs text-fg-muted" title={r.createdAt}>
                {formatRelative(r.createdAt)}
              </span>
              <Button
                size="sm"
                variant="destructive-ghost"
                onClick={() => void ipc.stopRun(r.runId).then(() => queue.refetch())}
              >
                Cancel
              </Button>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
