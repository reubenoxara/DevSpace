import { Link } from "react-router";
import { ChevronRight, Plug } from "lucide-react";
import { Skeleton } from "@/components/ui/skeleton";
import type { Project } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { connectorPath } from "./model";
import { useConnectorLibrary } from "./queries";

/**
 * The connectors on the Agents page: which agents use each. Each opens its
 * page in Settings › Connectors, with your login and the test reads.
 */
export function ConnectorsSection({ project }: { project: Project }) {
  const library = useConnectorLibrary(project.id);
  return (
    <section aria-label="Connectors" className="flex flex-col gap-3">
      <div className="flex flex-col gap-1">
        <h2 className="text-base font-semibold tracking-tight">Connectors</h2>
        <p className="text-sm text-fg-muted">
          Read-only reads DevSpace makes for agents, before a run or during it. The agent never
          holds a token, and nothing here can write. Logins and test reads are in{" "}
          <Link to="/settings/connectors">Settings › Connectors</Link>.
        </p>
      </div>
      {library.isPending ? (
        <Skeleton className="h-14 w-full" />
      ) : library.error ? (
        <p className="text-sm text-error">Couldn't read the connectors: {library.error.message}</p>
      ) : (
        <ul className="divide-y divide-border overflow-hidden rounded-md border border-border bg-bg-subtle">
          {(library.data ?? []).map((c) => {
            const connected = c.clients.filter((x) => x.connected);
            const notReady = connected.some((x) => !x.ready);
            return (
              <li key={c.id}>
                <Link
                  to={connectorPath(c.id)}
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
                    <span className={cn(notReady && "text-warning")}>
                      {connected.length} {connected.length === 1 ? "repo" : "repos"}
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
