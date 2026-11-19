/**
 * The Agents page: runner agents under `/agents/<project>/<id>` (grouped by who they're for),
 * the ones with problems, and the custom tool library under `/agents/<project>/tools/<file>`.
 * An agent's Agent tab (`AgentTab`) edits its canvas, settings form, skill, sub-agents, extra
 * skills and guardrails, with a diff before saving; New agent is `NewAgentDialog`.
 */
import { Link, useSearchParams } from "react-router";
import { Bot, ChevronRight, CircleAlert, TriangleAlert } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { EmptyState } from "@/components/ui/empty-state";
import { Page } from "@/components/ui/page";
import { Skeleton } from "@/components/ui/skeleton";
import { ToolIcon } from "@/features/tools/ToolBadges";
import type { Project } from "@/lib/ipc";
import { useProjects } from "@/lib/queries";
import { canAddAgents } from "./model";
import { NewAgentButton } from "./NewAgentDialog";
import { ToolsSection } from "./ToolLibrary";
import { ConnectorsSection } from "./ConnectorLibrary";
import { ClientFilter } from "@/features/client-scope/ClientScope";
import { groupByClient } from "@/features/client-scope/scope";
import { useClients } from "@/features/settings/clients/queries";
import type { ClientSummary } from "@/lib/ipc";

const agentPath = (projectId: string, agentId: string) =>
  `/agents/${encodeURIComponent(projectId)}/${encodeURIComponent(agentId)}`;

/** DevSpace's own agents, from every manifest with an `agents` glob. */
export function AgentsPage() {
  const projects = useProjects();
  const withAgents = (projects.data ?? []).filter((p) => p.manifest?.agents);
  const target = withAgents.find(canAddAgents);
  const [params, setParams] = useSearchParams();
  const client = params.get("client");
  const clients = useClients().data?.clients ?? [];

  return (
    <Page
      title="Agents"
      description="Your own agents, run by DevSpace with every guardrail."
      actions={
        <div className="flex items-center gap-2">
          <ClientFilter
            value={client}
            clients={clients}
            onChange={(c) => setParams(c ? { client: c } : {}, { replace: true })}
          />
          {target && <NewAgentButton project={target} />}
        </div>
      }
    >
      {projects.isPending ? (
        <div className="flex flex-col gap-2" aria-busy="true">
          <Skeleton className="h-14 w-full" />
          <Skeleton className="h-14 w-full" />
        </div>
      ) : projects.error ? (
        <p className="text-sm text-error">Couldn't scan for agents: {projects.error.message}</p>
      ) : withAgents.length === 0 ? (
        <EmptyState
          icon={Bot}
          title="No agents yet"
          description={
            <>
              Agents come from a manifest with{" "}
              <code className="font-mono text-fg">"agents": "*/agent.json"</code>, like DevSpace's
              own <code className="font-mono text-fg">manifests/agents.devspace.json</code>. Add the
              folder that holds it as a workspace in Settings.
            </>
          }
        />
      ) : (
        <div className="flex flex-col gap-10">
          {withAgents.map((project) => (
            <div key={project.manifestPath} className="flex flex-col gap-10">
              <AgentList
                project={project}
                titled={withAgents.length > 1}
                client={client}
                clients={clients}
              />
              {!project.errors.length && <ToolsSection project={project} />}
              {!project.errors.length && <ConnectorsSection project={project} />}
            </div>
          ))}
        </div>
      )}
    </Page>
  );
}

function AgentList({
  project,
  titled,
  client,
  clients,
}: {
  project: Project;
  titled: boolean;
  /** Show only what's for this client and what's for every client. */
  client: string | null;
  clients: ClientSummary[];
}) {
  const all = project.errors.length ? [] : (project.manifest?.tools ?? []);
  const variants = project.agentVariants ?? {};
  // Each agent followed by its variants; a variant whose original is gone at the end.
  const originals = all.filter((t) => !variants[t.id]);
  const tools = [
    ...originals.flatMap((o) => [o, ...all.filter((t) => variants[t.id] === o.id)]),
    ...all.filter((t) => variants[t.id] && !originals.some((o) => o.id === variants[t.id])),
  ];
  // What's for every client first, then each client's own.
  const groups = groupByClient(tools, (t) => t.for, clients, MISSING).filter(
    (g) => !client || g.client === null || g.client === client,
  );
  const problems = project.agentProblems;
  const broken = problems.filter((p) => !tools.some((t) => t.id === p.id));

  return (
    <section aria-label={project.name} className="flex flex-col gap-3">
      <header className="flex items-baseline justify-between gap-4">
        <div className="flex min-w-0 items-baseline gap-3">
          {titled && <h2 className="text-base font-semibold tracking-tight">{project.name}</h2>}
          <span className="truncate font-mono text-xs text-fg-subtle">{project.displayDir}</span>
        </div>
        {!project.errors.length && (
          <span className="shrink-0 text-xs text-fg-muted">
            {tools.length} {tools.length === 1 ? "agent" : "agents"}
          </span>
        )}
      </header>

      {project.errors.length > 0 ? (
        <div
          role="alert"
          className="flex flex-col gap-2 rounded-md border border-error/40 bg-error/5 px-4 py-3 text-sm"
        >
          <span className="flex items-center gap-2 font-medium text-error">
            <CircleAlert className="size-4" strokeWidth={1.5} />
            {project.displayManifestPath} has{" "}
            {project.errors.length === 1 ? "a problem" : "problems"}
          </span>
          <ul className="flex flex-col gap-1 pl-6 font-mono text-xs text-fg-muted">
            {project.errors.map((e) => (
              <li key={e}>{e}</li>
            ))}
          </ul>
        </div>
      ) : groups.length === 0 && broken.length === 0 ? (
        <p className="text-sm text-fg-muted">
          {client ? `No agents for ${client} in this folder.` : "No agents in this folder yet."}
        </p>
      ) : (
        <div className="flex flex-col gap-8">
          {groups.map((g) => {
            const title = g.client ?? "For every client";
            const missing = g.client === MISSING;
            return (
              <section key={title} aria-label={title} className="flex flex-col gap-3">
                <header className="flex items-baseline gap-3">
                  <h3 className="text-sm font-semibold tracking-tight">{title}</h3>
                  <span className="text-xs text-fg-muted">
                    {g.client === null
                      ? "Run on any repo"
                      : missing
                        ? "Marked for a client or repo that's been renamed or deleted"
                        : `${g.client}'s repos only`}
                  </span>
                  <span className="ml-auto text-xs text-fg-muted">
                    {g.items.length} {g.items.length === 1 ? "agent" : "agents"}
                  </span>
                </header>
                <ul
                  aria-label={`${title} agents`}
                  className="divide-y divide-border overflow-hidden rounded-md border border-border bg-bg-subtle"
                >
                  {g.items.map(({ item: tool, repos }) => {
                    const problem = problems.find((p) => p.id === tool.id);
                    // Drawn under its original only when that's in the same group.
                    const nested =
                      !!variants[tool.id] &&
                      g.items.some(({ item }) => item.id === variants[tool.id]);
                    return (
                      <li key={tool.id}>
                        <Link
                          to={agentPath(project.id, tool.id)}
                          className="focus-ring group flex items-center gap-4 px-4 py-3 transition-colors hover:bg-bg-hover"
                        >
                          {nested && (
                            <span
                              aria-hidden
                              className="-mr-2 w-4 shrink-0 self-stretch border-b border-l border-border-strong"
                            />
                          )}
                          <ToolIcon kind="agent" />
                          <div className="flex min-w-0 flex-1 flex-col">
                            <span className="flex items-center gap-2 text-sm font-medium text-fg">
                              {tool.name}
                              {variants[tool.id] && (
                                <Badge>
                                  Variant of{" "}
                                  {all.find((t) => t.id === variants[tool.id])?.name ??
                                    variants[tool.id]}
                                </Badge>
                              )}
                            </span>
                            {tool.description && (
                              <span className="truncate text-sm text-fg-muted">
                                {tool.description}
                              </span>
                            )}
                          </div>
                          <div className="flex shrink-0 items-center gap-1.5">
                            {problem && <Badge variant="warning">{problem.message}</Badge>}
                            {repos?.map((r) => (
                              <Badge
                                key={r}
                                variant={missing ? "warning" : undefined}
                                className="font-mono"
                                title={missing ? `${r} isn't in your clients` : `Only ${r}`}
                              >
                                {r}
                              </Badge>
                            ))}
                            {tool.params.some((p) => p.name === "target") && <Badge>Ticket</Badge>}
                          </div>
                          <ChevronRight
                            className="size-4 shrink-0 text-fg-subtle transition-colors group-hover:text-fg"
                            strokeWidth={1.5}
                          />
                        </Link>
                      </li>
                    );
                  })}
                </ul>
              </section>
            );
          })}
          {broken.length > 0 && (
            <section aria-label="Can't run" className="flex flex-col gap-3">
              <header className="flex items-baseline gap-3">
                <h3 className="text-sm font-semibold tracking-tight">Can&apos;t run</h3>
                <span className="text-xs text-fg-muted">Fix these on their Agent tab</span>
              </header>
              <ul className="divide-y divide-border overflow-hidden rounded-md border border-border bg-bg-subtle">
                {broken.map((problem) => (
                  <li key={problem.id}>
                    <Link
                      to={`${agentPath(project.id, problem.id)}?tab=agent`}
                      className="focus-ring group flex items-center gap-4 px-4 py-3 transition-colors hover:bg-bg-hover"
                    >
                      <div className="flex size-8 shrink-0 items-center justify-center rounded-sm border border-warning/40 bg-bg">
                        <TriangleAlert className="size-4 text-warning" strokeWidth={1.5} />
                      </div>
                      <div className="flex min-w-0 flex-1 flex-col">
                        <span className="font-mono text-sm text-fg">{problem.id}</span>
                        <span className="truncate font-mono text-xs text-warning">
                          {problem.message}
                        </span>
                      </div>
                      <ChevronRight
                        className="size-4 shrink-0 text-fg-subtle transition-colors group-hover:text-fg"
                        strokeWidth={1.5}
                      />
                    </Link>
                  </li>
                ))}
              </ul>
            </section>
          )}
        </div>
      )}
    </section>
  );
}

const MISSING = "Not in your clients";
