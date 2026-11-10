import type { ClientScope, ClientSummary, Project, Tool } from "@/lib/ipc";

const same = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();

/** The names a mark lists, clients first. */
export function scopeNames(scope: ClientScope | null | undefined): string[] {
  return [...(scope?.clients ?? []), ...(scope?.repos ?? [])];
}

/** A mark that names nothing is no mark: for every client. */
export function isScoped(scope: ClientScope | null | undefined): scope is ClientScope {
  return scopeNames(scope).length > 0;
}

/**
 * Whether a repo is in a mark: named itself, or in a client it names. A repo
 * outside DevSpace's clients has no client (`null`). As `ClientScope::allows`.
 */
export function scopeAllows(
  scope: ClientScope | null | undefined,
  repo: string,
  client: string | null,
): boolean {
  if (!isScoped(scope)) return true;
  return (
    (scope.repos ?? []).some((r) => same(r, repo)) ||
    (client !== null && (scope.clients ?? []).some((c) => same(c, client)))
  );
}

/**
 * The project as a tool marked `for` some clients sees it: only the repos it's
 * for in its client pickers. The project itself when the tool isn't marked.
 */
export function scopedProject(project: Project, tool: Tool): Project {
  const scope = tool.for;
  if (!isScoped(scope)) return project;
  const clientOptions = project.clientOptions.filter((o) =>
    scopeAllows(scope, o.name, o.group ?? null),
  );
  return { ...project, clientOptions, clients: clientOptions.map((o) => o.name) };
}

/**
 * Whether something marked with `scope` shows when the lists are filtered to
 * `client`: what's for every client, for that client, or for one of its repos.
 */
export function shownFor(
  scope: ClientScope | null | undefined,
  client: string | null,
  clients: ClientSummary[],
): boolean {
  if (client === null || !isScoped(scope)) return true;
  if ((scope.clients ?? []).some((c) => same(c, client))) return true;
  const repos = clients.find((c) => same(c.name, client))?.repos ?? [];
  return (scope.repos ?? []).some((r) => repos.some((x) => same(x.name, r)));
}

/** "Chill", "Chill and Fortnum_Web", "Chill, Acme and Fortnum_Web". */
export function describeScope(scope: ClientScope | null | undefined): string {
  const names = scopeNames(scope);
  if (names.length <= 1) return names[0] ?? "every client";
  return `${names.slice(0, -1).join(", ")} and ${names[names.length - 1]}`;
}

/** The names a mark lists that aren't in DevSpace's clients any more. */
export function missingNames(
  scope: ClientScope | null | undefined,
  clients: ClientSummary[],
): string[] {
  const missingClients = (scope?.clients ?? []).filter(
    (c) => !clients.some((x) => same(x.name, c)),
  );
  const missingRepos = (scope?.repos ?? []).filter(
    (r) => !clients.some((x) => x.repos.some((y) => same(y.name, r))),
  );
  return [...missingClients, ...missingRepos];
}

/** A mark with `name` ticked or unticked in `list`; `null` once it names nothing. */
export function toggleScope(
  scope: ClientScope | null | undefined,
  list: "clients" | "repos",
  name: string,
  on: boolean,
): ClientScope | null {
  const current = scope?.[list] ?? [];
  const next = on
    ? current.some((n) => same(n, name))
      ? current
      : [...current, name]
    : current.filter((n) => !same(n, name));
  const result: ClientScope = { clients: scope?.clients ?? [], repos: scope?.repos ?? [] };
  result[list] = next;
  return isScoped(result) ? result : null;
}

/** One group of a list split by who it's for. */
export type ClientGroup<T> = {
  /** The client, or `null` for what's for every client. */
  client: string | null;
  /** Each item with the repos it's for in this client; `null` when it's for all of them. */
  items: { item: T; repos: string[] | null }[];
};

/**
 * A list split by who it's for: what's for every client first, then each
 * client in DevSpace's order with what's for it or some of its repos, then
 * names no longer in DevSpace's clients under `missing`. Something for two
 * clients is in both. Empty groups are left out.
 */
export function groupByClient<T>(
  items: T[],
  scopeOf: (item: T) => ClientScope | null | undefined,
  clients: ClientSummary[],
  missing = "Not in your clients",
): ClientGroup<T>[] {
  const every: ClientGroup<T>["items"] = [];
  const byClient = new Map<string, ClientGroup<T>["items"]>(clients.map((c) => [c.name, []]));
  const elsewhere: ClientGroup<T>["items"] = [];
  for (const item of items) {
    const scope = scopeOf(item);
    if (!isScoped(scope)) {
      every.push({ item, repos: null });
      continue;
    }
    for (const c of clients) {
      if ((scope.clients ?? []).some((x) => same(x, c.name))) {
        byClient.get(c.name)!.push({ item, repos: null });
        continue;
      }
      const repos = c.repos
        .map((r) => r.name)
        .filter((r) => (scope.repos ?? []).some((x) => same(x, r)));
      if (repos.length) byClient.get(c.name)!.push({ item, repos });
    }
    const gone = missingNames(scope, clients);
    if (gone.length) elsewhere.push({ item, repos: gone });
  }
  return [
    { client: null, items: every },
    ...clients.map((c) => ({ client: c.name, items: byClient.get(c.name)! })),
    { client: missing, items: elsewhere },
  ].filter((g) => g.items.length > 0);
}
