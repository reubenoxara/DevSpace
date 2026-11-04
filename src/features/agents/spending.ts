// What the Spend view adds up, from the sessions' summaries: cost by week,
// by project, repo and ticket, and refused tool calls by tool. Sessions
// without a reported cost (still going, or cut off) count as sessions but
// add nothing to cost.
import type { SessionRow } from "./queries";

/** Midnight on the Monday of `t`'s week, local time. */
export function weekStart(t: number): number {
  const d = new Date(t);
  d.setHours(0, 0, 0, 0);
  d.setDate(d.getDate() - ((d.getDay() + 6) % 7));
  return d.getTime();
}

function addWeeks(week: number, n: number): number {
  const d = new Date(week);
  d.setDate(d.getDate() + n * 7);
  return d.getTime();
}

export type Week = { start: number; cost: number; sessions: number };

/**
 * Cost per week, oldest first, with empty weeks as zero: the last `weeks`
 * weeks up to `now`, or (`weeks` null) from the first session's week, at most
 * a year.
 */
export function byWeek(rows: SessionRow[], weeks: number | null, now: number): Week[] {
  const current = weekStart(now);
  const starts = rows
    .map((r) => (r.session.startedAt ? Date.parse(r.session.startedAt) : null))
    .filter((t): t is number => t !== null);
  const first =
    weeks === null
      ? weekStart(starts.length ? Math.min(...starts) : now)
      : addWeeks(current, 1 - weeks);
  const list: Week[] = [];
  for (let w = Math.max(first, addWeeks(current, -51)); w <= current; w = addWeeks(w, 1)) {
    list.push({ start: w, cost: 0, sessions: 0 });
  }
  const index = new Map(list.map((w, i) => [w.start, i]));
  for (const r of rows) {
    if (!r.session.startedAt) continue;
    const i = index.get(weekStart(Date.parse(r.session.startedAt)));
    if (i === undefined) continue;
    list[i].cost += r.session.costUsd ?? 0;
    list[i].sessions += 1;
  }
  return list;
}

export type Group = { key: string; cost: number; sessions: number; refusals: number };

/** Sessions grouped by `key` (rows without one are left out), most expensive first. */
export function groupBy(rows: SessionRow[], key: (r: SessionRow) => string | null): Group[] {
  const groups = new Map<string, Group>();
  for (const r of rows) {
    const k = key(r);
    if (k === null) continue;
    const g = groups.get(k) ?? { key: k, cost: 0, sessions: 0, refusals: 0 };
    g.cost += r.session.costUsd ?? 0;
    g.sessions += 1;
    g.refusals += r.session.refusals;
    groups.set(k, g);
  }
  return [...groups.values()].sort((a, b) => b.cost - a.cost || a.key.localeCompare(b.key));
}

export type Refused = { tool: string; count: number; sessions: number };

/** Refused tool calls by tool, most refused first. */
export function refusedByTool(rows: SessionRow[]): Refused[] {
  const tools = new Map<string, Refused>();
  for (const r of rows) {
    const seen = new Set<string>();
    for (const tool of r.session.refusedTools) {
      const name = tool || "Unknown";
      const t = tools.get(name) ?? { tool: name, count: 0, sessions: 0 };
      t.count += 1;
      if (!seen.has(name)) t.sessions += 1;
      seen.add(name);
      tools.set(name, t);
    }
  }
  return [...tools.values()].sort((a, b) => b.count - a.count || a.tool.localeCompare(b.tool));
}

/** `3 Nov`, for a week's Monday. */
export function formatWeek(start: number): string {
  return new Date(start).toLocaleDateString("en-GB", { day: "numeric", month: "short" });
}

/** A round top for the chart's scale: 1, 2 or 5 times a power of ten. */
export function niceMax(value: number): number {
  if (value <= 0) return 1;
  const power = 10 ** Math.floor(Math.log10(value));
  const step = [1, 2, 5, 10].find((m) => m * power >= value) ?? 10;
  return step * power;
}
