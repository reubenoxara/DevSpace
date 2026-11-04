import { useEffect, useRef, useState } from "react";
import { useSearchParams } from "react-router";
import { Activity, SearchX, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";
import { Input } from "@/components/ui/input";
import { Segmented } from "@/components/ui/segmented";
import {
  Select,
  SelectContent,
  SelectGroup,
  SelectItem,
  SelectLabel,
  SelectSeparator,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Skeleton } from "@/components/ui/skeleton";
import type { RunFilter, RunStatus, ToolFacet, Trigger } from "@/lib/ipc";
import { useAllAgentSessions } from "@/features/agents/queries";
import { useProjects } from "@/lib/queries";
import { cn } from "@/lib/utils";
import { useRunFacets, useRunHistory } from "./queries";
import { RunsTable } from "./RunsTable";

type StatusFilter = "all" | "running" | "failed" | "succeeded" | "cancelled";

const STATUS_OPTIONS: { value: StatusFilter; label: string; statuses: RunStatus[] }[] = [
  { value: "all", label: "All", statuses: [] },
  { value: "running", label: "Running", statuses: ["queued", "running"] },
  // Lost runs never finished either.
  { value: "failed", label: "Failed", statuses: ["failed", "lost"] },
  { value: "succeeded", label: "Succeeded", statuses: ["succeeded"] },
  { value: "cancelled", label: "Cancelled", statuses: ["cancelled"] },
];

const TRIGGER_LABELS: Record<Trigger, string> = {
  manual: "Manual",
  schedule: "Schedule",
  tray: "Menu bar",
};

/** Select value for "no filter"; Radix doesn't allow an empty one. */
const ALL = "all";
const FILTER_KEYS = ["status", "tool", "client", "trigger", "q"] as const;

/**
 * Run history with filters kept in the URL (`?status=failed&tool=fp-bau`), so
 * going back from a run returns to the same list. `tool` fixes it to one tool.
 */
export function RunHistory({
  tool,
  emptyTitle,
  emptyDescription,
}: {
  tool?: { projectId: string; toolId: string };
  emptyTitle: string;
  emptyDescription: string;
}) {
  const [params, setParams] = useSearchParams();
  const status = STATUS_OPTIONS.find((o) => o.value === params.get("status")) ?? STATUS_OPTIONS[0];
  const toolParam = tool ? null : params.get("tool");
  const client = params.get("client");
  const triggerParam = params.get("trigger");
  const trigger = triggerParam && triggerParam in TRIGGER_LABELS ? (triggerParam as Trigger) : null;
  const q = params.get("q") ?? "";

  const [projectId, toolId] = tool
    ? [tool.projectId, tool.toolId]
    : (toolParam?.split("/", 2) ?? [null, null]);
  const filter: RunFilter = {
    projectId: projectId ?? null,
    toolId: toolId ?? null,
    statuses: status.statuses,
    trigger,
    client,
    search: q || null,
  };
  const filtered = status.value !== "all" || !!toolParam || !!client || !!trigger || !!q;

  const update = (changes: Partial<Record<(typeof FILTER_KEYS)[number], string | null>>) =>
    setParams(
      (prev) => {
        const next = new URLSearchParams(prev);
        for (const [key, value] of Object.entries(changes)) {
          if (!value || value === ALL) next.delete(key);
          else next.set(key, value);
        }
        return next;
      },
      { replace: true },
    );

  // The search box updates the URL once typing pauses.
  const [search, setSearch] = useState(q);
  const searchTimer = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => () => clearTimeout(searchTimer.current), []);
  const onSearch = (value: string) => {
    setSearch(value);
    clearTimeout(searchTimer.current);
    searchTimer.current = setTimeout(() => update({ q: value.trim() || null }), 250);
  };
  const clear = () => {
    clearTimeout(searchTimer.current);
    setSearch("");
    update(Object.fromEntries(FILTER_KEYS.map((k) => [k, null])));
  };

  const runs = useRunHistory(filter);
  const facets = useRunFacets(tool?.projectId);
  const projects = useProjects();
  const projectName = (id: string) => projects.data?.find((p) => p.id === id)?.name ?? id;
  const loaded = runs.data?.pages.flat() ?? [];
  const agentSessions = useAllAgentSessions();

  return (
    <div className="flex flex-col gap-4">
      <div role="search" aria-label="Filter runs" className="flex flex-wrap items-center gap-2">
        <Input
          type="search"
          aria-label="Search runs"
          placeholder="Search inputs, e.g. PXM-1817"
          value={search}
          onChange={(e) => onSearch(e.target.value)}
          className="h-8 w-60"
        />
        <Segmented
          aria-label="Status"
          value={status.value}
          onValueChange={(value) => update({ status: value })}
          options={STATUS_OPTIONS}
        />
        {!tool && (
          <ToolSelect
            value={toolParam ?? ALL}
            onChange={(value) => update({ tool: value })}
            tools={facets.data?.tools ?? []}
            projectName={projectName}
          />
        )}
        {(facets.data?.clients.length ?? 0) > 0 && (
          <Select value={client ?? ALL} onValueChange={(value) => update({ client: value })}>
            <SelectTrigger aria-label="Client" className="w-36">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value={ALL}>All clients</SelectItem>
              {facets.data?.clients.map((c) => (
                <SelectItem key={c} value={c} className="font-mono">
                  {c}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        )}
        <Select value={trigger ?? ALL} onValueChange={(value) => update({ trigger: value })}>
          <SelectTrigger aria-label="Trigger" className="w-36">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value={ALL}>Any trigger</SelectItem>
            {Object.entries(TRIGGER_LABELS).map(([value, label]) => (
              <SelectItem key={value} value={value}>
                {label}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
        {filtered && (
          <Button variant="ghost" size="sm" onClick={clear}>
            <X strokeWidth={1.5} />
            Clear
          </Button>
        )}
      </div>

      {runs.isPending ? (
        <Skeleton className="h-40 w-full" />
      ) : runs.error ? (
        <p className="text-sm text-error">Couldn't load runs: {runs.error.message}</p>
      ) : loaded.length === 0 ? (
        filtered ? (
          <EmptyState
            icon={SearchX}
            title="No runs match"
            description="Try a different filter, or clear them to see every run."
            action={<Button onClick={clear}>Clear filters</Button>}
          />
        ) : (
          <EmptyState icon={Activity} title={emptyTitle} description={emptyDescription} />
        )
      ) : (
        <div className={cn("flex flex-col gap-3", runs.isPlaceholderData && "opacity-60")}>
          <RunsTable
            runs={loaded}
            showTool={!tool}
            projectName={projectName}
            onProjectClick={tool ? undefined : (id) => update({ tool: id })}
            sessions={agentSessions.rows.map((r) => r.session)}
          />
          <div className="flex items-center justify-between text-xs text-fg-subtle">
            <span>
              {loaded.length} {loaded.length === 1 ? "run" : "runs"}
              {runs.hasNextPage && " so far"}
            </span>
            {runs.hasNextPage && (
              <Button
                size="sm"
                onClick={() => void runs.fetchNextPage()}
                disabled={runs.isFetchingNextPage}
              >
                {runs.isFetchingNextPage ? "Loading…" : "Load more"}
              </Button>
            )}
          </div>
        </div>
      )}
    </div>
  );
}

/** Every project with runs, then its tools; picking a project shows all of its tools' runs. */
function ToolSelect({
  value,
  onChange,
  tools,
  projectName,
}: {
  value: string;
  onChange: (value: string) => void;
  tools: ToolFacet[];
  projectName: (id: string) => string;
}) {
  const byProject = new Map<string, ToolFacet[]>();
  for (const t of tools) byProject.set(t.projectId, [...(byProject.get(t.projectId) ?? []), t]);

  return (
    <Select value={value} onValueChange={onChange}>
      <SelectTrigger aria-label="Tool" className="w-52">
        <SelectValue />
      </SelectTrigger>
      <SelectContent>
        <SelectItem value={ALL}>All tools</SelectItem>
        {[...byProject].map(([projectId, projectTools]) => (
          <SelectGroup key={projectId}>
            <SelectSeparator />
            <SelectLabel>{projectName(projectId)}</SelectLabel>
            <SelectItem value={projectId}>All of {projectName(projectId)}</SelectItem>
            {projectTools.map((t) => (
              <SelectItem key={t.toolId} value={`${projectId}/${t.toolId}`} className="pl-5">
                {t.toolName}
              </SelectItem>
            ))}
          </SelectGroup>
        ))}
      </SelectContent>
    </Select>
  );
}
