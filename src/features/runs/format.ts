import type { InputValue, Param, Project, RunInputs, Tool } from "@/lib/ipc";

/**
 * Whether the run's report says it couldn't finish its work (its `status`
 * field starts with `incomplete`), though the run itself may have succeeded.
 */
export function reportIncomplete(run: { reportStatus?: string | null }): boolean {
  return !!run.reportStatus?.trim().toLowerCase().startsWith("incomplete");
}

/** `45s`, `2m 14s`, `1h 3m`. */
export function formatDuration(ms: number): string {
  const s = Math.max(0, Math.round(ms / 1000));
  if (s < 60) return `${s}s`;
  const m = Math.floor(s / 60);
  if (m < 60) return `${m}m ${s % 60}s`;
  return `${Math.floor(m / 60)}h ${m % 60}m`;
}

/** `512 B`, `4.2 MB`, `1.3 GB`. */
export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  const units = ["KB", "MB", "GB", "TB"];
  let value = bytes / 1024;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit++;
  }
  return `${value < 10 ? value.toFixed(1) : Math.round(value)} ${units[unit]}`;
}

/** `just now`, `5m ago`, `3h ago`, `2d ago`, then the date. */
export function formatRelative(iso: string, now = Date.now()): string {
  const diff = (now - Date.parse(iso)) / 1000;
  if (diff < 45) return "just now";
  if (diff < 3600) return `${Math.round(diff / 60)}m ago`;
  if (diff < 86400) return `${Math.round(diff / 3600)}h ago`;
  if (diff < 7 * 86400) return `${Math.round(diff / 86400)}d ago`;
  return new Date(iso).toLocaleDateString("en-GB", {
    day: "numeric",
    month: "short",
    year: "numeric",
  });
}

export function formatDateTime(iso: string): string {
  return new Date(iso).toLocaleString("en-GB", {
    day: "numeric",
    month: "short",
    year: "numeric",
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
  });
}

/** How long a run took, or has been going. */
export function runDuration(
  run: { startedAt: string | null; endedAt: string | null },
  now = Date.now(),
): string | null {
  if (!run.startedAt) return null;
  const end = run.endedAt ? Date.parse(run.endedAt) : now;
  return formatDuration(end - Date.parse(run.startedAt));
}

/** The command as you'd type it: arguments with spaces or quotes are single-quoted. */
export function formatArgv(argv: string[], env: Record<string, string> = {}): string {
  const quote = (s: string) =>
    s === "" ? "''" : /^[\w@%+=:,./-]+$/.test(s) ? s : `'${s.replace(/'/g, `'\\''`)}'`;
  const vars = Object.entries(env).map(([k, v]) => `${k}=${quote(v)}`);
  return [...vars, ...argv.map(quote)].join(" ");
}

/** The form's starting values: the manifest's defaults. */
export function defaultInputs(params: Param[], env: Param[]): RunInputs {
  const values = (list: Param[]) =>
    Object.fromEntries(
      list.flatMap((p): [string, InputValue][] => {
        if (p.default === null) return [];
        if (Array.isArray(p.default)) return [[p.name, p.default.map(String)]];
        if (p.type === "number" && typeof p.default === "number") {
          return [[p.name, String(p.default)]];
        }
        return [[p.name, p.default]];
      }),
    );
  return { params: values(params), env: values(env) };
}

/** A run of one of DevSpace's own agents (`DevSpace __agent …`), which keeps its report. */
export function isAgentRun(run: { argv: string[] }): boolean {
  return run.argv[1] === "__agent";
}

/** The env inputs every runner agent's tool has: the Claude account, model and effort for one run. */
export const CLAUDE_INPUTS = {
  account: "CLAUDE_ACCOUNT",
  model: "CLAUDE_MODEL",
  effort: "CLAUDE_EFFORT",
} as const;

/** A tool run by `DevSpace __agent`: one of DevSpace's own runner agents. */
export function isRunnerAgentTool(tool: Tool): boolean {
  return tool.command[1] === "__agent";
}

/**
 * A project's client options grouped by the client each repo belongs to, in
 * the order they come; ones without a client last. `null` when none has one.
 */
export function clientGroups(
  project: Project,
): { client: string | null; names: string[] }[] | null {
  const options = project.clientOptions;
  if (!options.some((o) => o.group)) return null;
  const groups = new Map<string, string[]>();
  const loose: string[] = [];
  for (const o of options) {
    if (o.group) groups.set(o.group, [...(groups.get(o.group) ?? []), o.name]);
    else loose.push(o.name);
  }
  return [
    ...[...groups].map(([client, names]) => ({ client, names })),
    ...(loose.length > 0 ? [{ client: null, names: loose }] : []),
  ];
}
