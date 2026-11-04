import { Link, useParams } from "react-router";
import { Check, ChevronRight, CircleAlert, Plug } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";
import { Page } from "@/components/ui/page";
import { Skeleton } from "@/components/ui/skeleton";
import type { ConnectorInfo, ConnectorServiceId, Project } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { connectorPath } from "./model";
import { useConnectorLibrary, useTestConnector } from "./queries";

const agentLink = (projectId: string, id: string) =>
  `/agents/${encodeURIComponent(projectId)}/${encodeURIComponent(id)}?tab=agent`;

/** The connectors on the Agents page. */
export function ConnectorsSection({ project }: { project: Project }) {
  const library = useConnectorLibrary(project.id);
  return (
    <section aria-label="Connectors" className="flex flex-col gap-3">
      <div className="flex flex-col gap-1">
        <h2 className="text-base font-semibold tracking-tight">Connectors</h2>
        <p className="text-sm text-fg-muted">
          Read-only reads DevSpace makes for agents with each client's login, before a run or during
          it. The agent never holds a token, and nothing here can write.
        </p>
      </div>
      {library.isPending ? (
        <Skeleton className="h-14 w-full" />
      ) : library.error ? (
        <p className="text-sm text-error">Couldn't read the connectors: {library.error.message}</p>
      ) : (
        <ul className="divide-y divide-border overflow-hidden rounded-md border border-border bg-bg-subtle">
          {(library.data ?? []).map((c) => {
            const ready = c.clients.filter((x) => x.ready).length;
            return (
              <li key={c.id}>
                <Link
                  to={connectorPath(project.id, c.id)}
                  className="focus-ring group flex items-center gap-4 px-4 py-3 transition-colors hover:bg-bg-hover"
                >
                  <div className="flex size-8 shrink-0 items-center justify-center rounded-sm border border-border bg-bg">
                    <Plug className="size-4 text-fg-muted" strokeWidth={1.5} />
                  </div>
                  <div className="flex min-w-0 flex-1 flex-col">
                    <span className="text-sm font-medium text-fg">{c.name}</span>
                    <span className="truncate text-sm text-fg-muted">{c.description}</span>
                  </div>
                  <div className="flex shrink-0 items-center gap-3 text-xs text-fg-muted">
                    <span className={cn(ready < c.clients.length && "text-warning")}>
                      {ready}/{c.clients.length} clients
                    </span>
                    <span>
                      {c.usedBy.length
                        ? `${c.usedBy.length} ${c.usedBy.length === 1 ? "agent" : "agents"}`
                        : "Unused"}
                    </span>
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
      )}
    </section>
  );
}

export function ConnectorCrumb() {
  const { projectId, service } = useParams();
  const library = useConnectorLibrary(projectId);
  const name = library.data?.find((c) => c.id === service)?.name ?? service;
  return (
    <span data-tauri-drag-region className="font-medium text-fg">
      {name}
    </span>
  );
}

/** One connector: its reads, each client's login with a Test, and who uses it. */
export function ConnectorPage() {
  const { projectId = "", service = "" } = useParams();
  const library = useConnectorLibrary(projectId);
  const connector = library.data?.find((c) => c.id === service);

  if (library.isPending) {
    return (
      <Page title={service}>
        <Skeleton className="h-64 w-full" />
      </Page>
    );
  }
  if (!connector) {
    return (
      <Page title={service}>
        <EmptyState
          icon={Plug}
          title="No such connector"
          description={<Link to="/agents">Back to Agents</Link>}
        />
      </Page>
    );
  }
  return <ConnectorView projectId={projectId} connector={connector} />;
}

function ConnectorView({ projectId, connector }: { projectId: string; connector: ConnectorInfo }) {
  return (
    <Page title={connector.name} description={connector.description}>
      <div className="flex flex-col gap-8">
        <section aria-label="Reads" className="flex flex-col gap-2">
          <h2 className="text-sm font-medium text-fg">Reads</h2>
          <ul className="divide-y divide-border rounded-md border border-border bg-bg-subtle">
            {connector.reads.map((r) => (
              <li key={r.id} className="flex flex-col gap-1 px-4 py-2.5">
                <span className="flex items-center gap-2">
                  <span className="text-sm text-fg">{r.label}</span>
                  <Badge>{r.before ? "Before or during" : "During only"}</Badge>
                </span>
                <span className="text-sm text-fg-muted">{r.description}</span>
                {r.before && (
                  <span className="text-xs text-fg-subtle">Before the run: {r.before}</span>
                )}
              </li>
            ))}
          </ul>
        </section>

        <section aria-label="Logins" className="flex flex-col gap-2">
          <h2 className="text-sm font-medium text-fg">Logins</h2>
          <p className="text-sm text-fg-muted">
            {connector.login} DevSpace shows only whether each is set, never the values.
          </p>
          <ul className="divide-y divide-border rounded-md border border-border bg-bg-subtle">
            {connector.clients.map((c) => (
              <ClientRow
                key={c.client}
                projectId={projectId}
                service={connector.id}
                client={c.client}
                ready={c.ready}
                missing={c.missing}
              />
            ))}
          </ul>
        </section>

        <section aria-label="Used by" className="flex flex-col gap-2">
          <h2 className="text-sm font-medium text-fg">Used by</h2>
          {connector.usedBy.length ? (
            <ul className="flex flex-col gap-1 text-sm">
              {connector.usedBy.map((u) => (
                <li key={u.agent} className="flex items-baseline gap-3">
                  <Link to={agentLink(projectId, u.agent)} className="font-mono text-[13px]">
                    {u.agent}
                  </Link>
                  <span className="text-xs text-fg-muted">
                    {[u.before && `${u.before} before`, u.during && `${u.during} during`]
                      .filter(Boolean)
                      .join(", ")}
                  </span>
                </li>
              ))}
            </ul>
          ) : (
            <p className="text-sm text-fg-muted">
              No agent yet. Choose its reads under an agent's Connectors.
            </p>
          )}
        </section>
      </div>
    </Page>
  );
}

function ClientRow({
  projectId,
  service,
  client,
  ready,
  missing,
}: {
  projectId: string;
  service: ConnectorServiceId;
  client: string;
  ready: boolean;
  missing: string[];
}) {
  const test = useTestConnector(projectId);
  return (
    <li className="flex flex-col gap-1 px-4 py-2.5">
      <div className="flex items-center gap-3">
        <span className="font-mono text-[13px] text-fg">{client}</span>
        {ready ? (
          <span className="flex items-center gap-1 text-xs text-success">
            <Check className="size-3.5" strokeWidth={1.5} />
            Set up
          </span>
        ) : (
          <span className="flex items-center gap-1 text-xs text-warning">
            <CircleAlert className="size-3.5" strokeWidth={1.5} />
            Needs {missing.join(", ")}
          </span>
        )}
        <Button
          size="sm"
          className="ml-auto"
          disabled={!ready || test.isPending}
          aria-label={`Test ${client}`}
          onClick={() => test.mutate({ service, client })}
        >
          {test.isPending ? "Testing…" : "Test"}
        </Button>
      </div>
      {test.data && <span className="text-xs text-success">{test.data}</span>}
      {test.error && <span className="text-xs text-error">{test.error.message}</span>}
    </li>
  );
}
