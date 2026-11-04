import { useState } from "react";
import { Bot, CircleAlert } from "lucide-react";
import { EmptyState } from "@/components/ui/empty-state";
import { Input } from "@/components/ui/input";
import { Skeleton } from "@/components/ui/skeleton";
import { formatCost, plural, totalCost } from "./format";
import { useAgentSessions } from "./queries";
import { SessionsTable } from "./SessionsTable";

/** Every session in the project's agent logs, with what each cost. */
export function SessionsTab({ projectId, logs }: { projectId: string; logs: string }) {
  const query = useAgentSessions(projectId);
  const [search, setSearch] = useState("");

  if (query.isPending) {
    return (
      <div className="flex flex-col gap-2" aria-busy="true">
        <Skeleton className="h-8 w-60" />
        <Skeleton className="h-40 w-full" />
      </div>
    );
  }
  if (query.isError) {
    return (
      <EmptyState
        icon={CircleAlert}
        title="Couldn't read the agent logs"
        description={query.error.message}
      />
    );
  }

  const sessions = query.data;
  if (sessions.length === 0) {
    return (
      <EmptyState
        icon={Bot}
        title="No agent sessions yet"
        description={
          <>
            Sessions show up here once the agent writes a log matching{" "}
            <code className="font-mono text-fg">{logs}</code>.
          </>
        }
      />
    );
  }

  const needle = search.trim().toLowerCase();
  const shown = needle
    ? sessions.filter((s) => (s.ticket ?? s.id).toLowerCase().includes(needle))
    : sessions;

  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
        <Input
          type="search"
          aria-label="Filter by ticket"
          placeholder="Filter by ticket…"
          value={search}
          onChange={(e) => setSearch(e.target.value)}
          className="w-60"
        />
        <p className="text-sm text-fg-muted">
          {plural(shown.length, "session")}, {formatCost(totalCost(shown))} in all
          <span className="text-fg-subtle">
            {" "}
            · from <code className="font-mono text-xs">{logs}</code>
          </span>
        </p>
      </div>
      {shown.length > 0 ? (
        <SessionsTable sessions={shown} />
      ) : (
        <p className="py-8 text-center text-sm text-fg-muted">
          No sessions for <span className="font-mono">{search.trim()}</span>.
        </p>
      )}
    </div>
  );
}
