import { useState, type ReactNode } from "react";
import { Link, useSearchParams } from "react-router";
import { Bot, CircleAlert } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import { EmptyState } from "@/components/ui/empty-state";
import { Segmented } from "@/components/ui/segmented";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Skeleton } from "@/components/ui/skeleton";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import { Tooltip } from "@/components/ui/tooltip";
import { useNow } from "@/features/runs/useNow";
import { useProjects } from "@/lib/queries";
import { formatCost, plural, totalCost } from "./format";
import { useAllAgentSessions, type SessionRow } from "./queries";
import {
  byWeek,
  formatWeek,
  groupBy,
  niceMax,
  refusedByTool,
  weekStart,
  type Group,
  type Week,
} from "./spending";

const ALL = "all";
const PERIODS = [
  { value: "4w", label: "4 weeks", weeks: 4 },
  { value: "12w", label: "12 weeks", weeks: 12 },
  { value: "all", label: "All time", weeks: null },
] as const;
type Period = (typeof PERIODS)[number]["value"];

/** How much the agents cost: by week, project, repo and ticket, and what they were refused. */
export function Spend() {
  const [params, setParams] = useSearchParams();
  const project = params.get("project");
  const period = PERIODS.find((p) => p.value === params.get("period")) ?? PERIODS[2];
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
  const now = useNow(false);
  const projectName = (id: string) => projects.data?.find((p) => p.id === id)?.name ?? id;

  if (sessions.isPending) return <Skeleton className="h-64 w-full" />;
  if (sessions.error) {
    return (
      <EmptyState
        icon={CircleAlert}
        title="Couldn't read the agent logs"
        description={sessions.error.message}
      />
    );
  }
  if (sessions.rows.length === 0) {
    return (
      <EmptyState
        icon={Bot}
        title="Nothing spent yet"
        description="Spend shows up here once an agent writes a log a project's manifest names with agentLogs."
      />
    );
  }

  const weeks = byWeek(
    sessions.rows.filter((r) => !project || r.projectId === project),
    period.weeks,
    now,
  );
  const from = weeks[0]?.start ?? weekStart(now);
  const rows = sessions.rows.filter(
    (r) =>
      (!project || r.projectId === project) &&
      (period.weeks === null ||
        (r.session.startedAt !== null && Date.parse(r.session.startedAt) >= from)),
  );

  return (
    <div className="flex flex-col gap-6">
      <div role="search" aria-label="Filter spend" className="flex flex-wrap items-center gap-2">
        <Segmented
          aria-label="Period"
          value={period.value}
          onValueChange={(v: Period) => update({ period: v === "all" ? null : v })}
          options={PERIODS.map((p) => ({ value: p.value, label: p.label }))}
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
      </div>

      <Totals rows={rows} thisWeek={weeks.at(-1)} />
      <WeeklyChart weeks={weeks} />

      <div className="grid gap-6 lg:grid-cols-2">
        {sessions.projects.length > 1 && !project && (
          <GroupTable
            title="By project"
            label="Project"
            groups={groupBy(rows, (r) => r.projectId)}
            name={(k) => (
              <button
                type="button"
                onClick={() => update({ project: k })}
                className="focus-ring rounded-sm hover:underline"
              >
                {projectName(k)}
              </button>
            )}
          />
        )}
        <GroupTable
          title="By repository"
          label="Repository"
          groups={groupBy(rows, (r) => r.session.repo)}
          name={(k) => <span className="font-mono text-xs">{k}</span>}
        />
        <GroupTable
          title="By ticket"
          label="Ticket"
          groups={groupBy(rows, (r) => r.session.ticket)}
          limit={10}
          name={(k) => (
            <Link
              to={`/runs?view=sessions&ticket=${encodeURIComponent(k)}`}
              className="focus-ring rounded-sm font-mono text-xs hover:underline"
            >
              {k}
            </Link>
          )}
        />
        <RefusedTable rows={rows} />
      </div>
    </div>
  );
}

function Totals({ rows, thisWeek }: { rows: SessionRow[]; thisWeek: Week | undefined }) {
  const total = totalCost(rows.map((r) => r.session));
  const priced = rows.filter((r) => r.session.costUsd !== null).length;
  const unpriced = rows.length - priced;
  return (
    <div className="grid grid-cols-2 gap-3 md:grid-cols-4">
      <Tile label="Spent" value={formatCost(total)} />
      <Tile
        label="Sessions"
        value={String(rows.length)}
        note={unpriced > 0 ? `${unpriced} without a cost yet` : undefined}
      />
      <Tile
        label="Per session"
        value={priced ? formatCost(total / priced) : "—"}
        note="on average"
      />
      <Tile
        label="This week"
        value={formatCost(thisWeek?.cost ?? 0)}
        note={thisWeek ? plural(thisWeek.sessions, "session") : undefined}
      />
    </div>
  );
}

function Tile({ label, value, note }: { label: string; value: string; note?: string }) {
  return (
    <Card role="group" aria-label={label} className="flex flex-col gap-1 p-4">
      <span className="text-xs text-fg-muted">{label}</span>
      <span className="font-mono text-2xl font-semibold tracking-tight">{value}</span>
      {note && <span className="text-xs text-fg-subtle">{note}</span>}
    </Card>
  );
}

const CHART_H = 160;

/** Spend per week as bars, with a tooltip per week. */
function WeeklyChart({ weeks }: { weeks: Week[] }) {
  const max = niceMax(Math.max(...weeks.map((w) => w.cost)));
  const every = Math.ceil(weeks.length / 8);
  return (
    <Card className="flex flex-col gap-4 p-5">
      <h2 className="text-sm font-medium">Spend per week</h2>
      <div className="flex gap-3">
        <div
          className="flex flex-col justify-between text-right font-mono text-xs text-fg-subtle"
          style={{ height: CHART_H }}
          aria-hidden
        >
          <span>{formatCost(max)}</span>
          <span>{formatCost(max / 2)}</span>
          <span>$0</span>
        </div>
        <div className="flex min-w-0 flex-1 flex-col gap-1.5">
          <div
            role="list"
            aria-label="Spend per week"
            className="relative flex items-end gap-0.5 border-b border-border"
            style={{ height: CHART_H }}
          >
            {/* Recessive gridlines at the top and the middle. */}
            <span className="pointer-events-none absolute inset-x-0 top-0 border-t border-dashed border-border/60" />
            <span className="pointer-events-none absolute inset-x-0 top-1/2 border-t border-dashed border-border/60" />
            {weeks.map((w) => (
              <Tooltip
                key={w.start}
                content={`Week of ${formatWeek(w.start)}: ${formatCost(w.cost)}, ${plural(w.sessions, "session")}`}
              >
                <div
                  role="listitem"
                  tabIndex={0}
                  aria-label={`Week of ${formatWeek(w.start)}: ${formatCost(w.cost)}, ${plural(w.sessions, "session")}`}
                  className="focus-ring group flex h-full flex-1 items-end rounded-sm"
                >
                  <span
                    className="w-full rounded-t-[4px] bg-accent transition-opacity group-hover:opacity-80"
                    style={{ height: w.cost > 0 ? `max(2px, ${(w.cost / max) * 100}%)` : 0 }}
                  />
                </div>
              </Tooltip>
            ))}
          </div>
          <div className="flex gap-0.5 font-mono text-xs text-fg-subtle" aria-hidden>
            {weeks.map((w, i) => (
              <span key={w.start} className="flex-1 truncate text-center">
                {i % every === 0 ? formatWeek(w.start) : ""}
              </span>
            ))}
          </div>
        </div>
      </div>
    </Card>
  );
}

function GroupTable({
  title,
  label,
  groups,
  name,
  limit,
}: {
  title: string;
  label: string;
  groups: Group[];
  name: (key: string) => ReactNode;
  limit?: number;
}) {
  const [all, setAll] = useState(false);
  const shown = limit && !all ? groups.slice(0, limit) : groups;
  return (
    <section aria-label={title} className="flex flex-col gap-2">
      <h2 className="text-sm font-medium">{title}</h2>
      {groups.length === 0 ? (
        <p className="text-sm text-fg-muted">Nothing in this period.</p>
      ) : (
        <Table>
          <TableHeader>
            <TableRow className="hover:bg-transparent">
              <TableHead>{label}</TableHead>
              <TableHead className="w-20 text-right">Sessions</TableHead>
              <TableHead className="w-24 text-right">Cost</TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            {shown.map((g) => (
              <TableRow key={g.key}>
                <TableCell className="max-w-0 truncate">{name(g.key)}</TableCell>
                <TableCell className="text-right font-mono text-xs text-fg-muted">
                  {g.sessions}
                </TableCell>
                <TableCell className="text-right font-mono text-xs">{formatCost(g.cost)}</TableCell>
              </TableRow>
            ))}
          </TableBody>
        </Table>
      )}
      {limit && groups.length > limit && (
        <Button variant="ghost" size="sm" className="self-start" onClick={() => setAll(!all)}>
          {all ? "Show fewer" : `Show all ${groups.length}`}
        </Button>
      )}
    </section>
  );
}

function RefusedTable({ rows }: { rows: SessionRow[] }) {
  const tools = refusedByTool(rows);
  return (
    <section aria-label="Refused tool calls" className="flex flex-col gap-2">
      <h2 className="text-sm font-medium">Refused tool calls</h2>
      {tools.length === 0 ? (
        <p className="text-sm text-fg-muted">No tool calls were refused in this period.</p>
      ) : (
        <Table>
          <TableHeader>
            <TableRow className="hover:bg-transparent">
              <TableHead>Tool</TableHead>
              <TableHead className="w-20 text-right">Refused</TableHead>
              <TableHead className="w-24 text-right">Sessions</TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            {tools.map((t) => (
              <TableRow key={t.tool}>
                <TableCell className="font-mono text-xs">{t.tool}</TableCell>
                <TableCell className="text-right font-mono text-xs">{t.count}</TableCell>
                <TableCell className="text-right font-mono text-xs text-fg-muted">
                  {t.sessions}
                </TableCell>
              </TableRow>
            ))}
          </TableBody>
        </Table>
      )}
    </section>
  );
}
