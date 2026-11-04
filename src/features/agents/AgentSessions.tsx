import { useSearchParams } from "react-router";
import { Bot, CircleAlert, SearchX, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";
import { Input } from "@/components/ui/input";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Skeleton } from "@/components/ui/skeleton";
import { useProjects } from "@/lib/queries";
import { formatCost, plural, totalCost } from "./format";
import { useAllAgentSessions } from "./queries";
import { SessionsTable } from "./SessionsTable";

const ALL = "all";

/**
 * Every project's agent sessions, newest first, whether DevSpace started
 * them or not (code-review's review UI, a terminal). Filters live in the URL
 * (`?view=sessions&project=code-review&ticket=DE-32`).
 */
export function AgentSessions() {
  const [params, setParams] = useSearchParams();
  const project = params.get("project");
  const ticket = params.get("ticket") ?? "";
  const update = (changes: Record<string, string | null>) =>
    setParams(
      (prev) => {
        const next = new URLSearchParams(prev);
        for (const [k, v] of Object.entries(changes)) {
          if (v && v !== ALL) next.set(k, v);
          else next.delete(k);
        }
        return next;
      },
      { replace: true },
    );

  const sessions = useAllAgentSessions();
  const projects = useProjects();
  const projectName = (id: string) => projects.data?.find((p) => p.id === id)?.name ?? id;

  if (sessions.isPending) return <Skeleton className="h-40 w-full" />;
  if (sessions.error) {
    return (
      <EmptyState
        icon={CircleAlert}
        title="Couldn't read the agent logs"
        description={sessions.error.message}
      />
    );
  }
  if (sessions.projects.length === 0) {
    return (
      <EmptyState
        icon={Bot}
        title="No agent logs to read"
        description={
          <>
            A project's manifest names its agents' logs with{" "}
            <code className="font-mono text-fg">agentLogs</code>, e.g.{" "}
            <code className="font-mono text-fg">logs/*.jsonl</code>.
          </>
        }
      />
    );
  }
  if (sessions.rows.length === 0) {
    return (
      <EmptyState
        icon={Bot}
        title="No agent sessions yet"
        description="Sessions show up here as soon as an agent starts writing its log."
      />
    );
  }

  const needle = ticket.trim().toLowerCase();
  const shown = sessions.rows.filter(
    (r) =>
      (!project || r.projectId === project) &&
      (!needle || (r.session.ticket ?? r.session.id).toLowerCase().includes(needle)),
  );
  const filtered = !!project || !!needle;

  return (
    <div className="flex flex-col gap-4">
      <div role="search" aria-label="Filter sessions" className="flex flex-wrap items-center gap-2">
        <Input
          type="search"
          aria-label="Filter by ticket"
          placeholder="Filter by ticket, e.g. DE-3215"
          value={ticket}
          onChange={(e) => update({ ticket: e.target.value || null })}
          className="h-8 w-60"
        />
        {sessions.projects.length > 1 && (
          <Select value={project ?? ALL} onValueChange={(v) => update({ project: v })}>
            <SelectTrigger aria-label="Project" className="w-44">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value={ALL}>All projects</SelectItem>
              {sessions.projects.map((p) => (
                <SelectItem key={p.id} value={p.id}>
                  {p.name}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        )}
        {filtered && (
          <Button variant="ghost" size="sm" onClick={() => update({ project: null, ticket: null })}>
            <X strokeWidth={1.5} />
            Clear
          </Button>
        )}
        <p className="ml-auto text-sm text-fg-muted">
          {plural(shown.length, "session")}, {formatCost(totalCost(shown.map((r) => r.session)))} in
          all
        </p>
      </div>
      {shown.length > 0 ? (
        <SessionsTable
          rows={shown}
          projectName={projectName}
          onProjectClick={(id) => update({ project: id })}
        />
      ) : (
        <EmptyState
          icon={SearchX}
          title="No sessions match"
          description="Try a different filter, or clear them to see every session."
          action={
            <Button onClick={() => update({ project: null, ticket: null })}>Clear filters</Button>
          }
        />
      )}
    </div>
  );
}
