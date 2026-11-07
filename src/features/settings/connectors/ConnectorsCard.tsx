import { Link } from "react-router";
import { ChevronRight, Plug } from "lucide-react";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Page } from "@/components/ui/page";
import { Skeleton } from "@/components/ui/skeleton";
import { StatusDot } from "@/components/ui/status-dot";
import type { ConnectorSettings } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { useConnectorSettings } from "@/features/settings/clients/queries";
import { connectorPath, connectorsPath } from "./paths";

const DESCRIPTION =
  "Read-only reads DevSpace makes for runner agents, with your logins and each repo's settings. The agent never holds a token, and nothing here can write.";

/** Settings › Connectors on the Settings page. */
export function ConnectorsCard() {
  return (
    <Card role="region" aria-label="Connectors">
      <CardHeader>
        <CardTitle>
          <Link to={connectorsPath} className="hover:underline">
            Connectors
          </Link>
        </CardTitle>
        <CardDescription>{DESCRIPTION}</CardDescription>
      </CardHeader>
      <CardContent>
        <ConnectorsList />
      </CardContent>
    </Card>
  );
}

/** `/settings/connectors`. */
export function ConnectorsPage() {
  return (
    <Page title="Connectors" description={DESCRIPTION}>
      <ConnectorsList />
    </Page>
  );
}

function ConnectorsList() {
  const settings = useConnectorSettings();
  if (settings.isPending) return <Skeleton className="h-32 w-full" />;
  if (settings.error) {
    return (
      <p className="text-sm text-error">Couldn't read the connectors: {settings.error.message}</p>
    );
  }
  return (
    <ul
      aria-label="Services"
      className="divide-y divide-border overflow-hidden rounded-md border border-border bg-bg-subtle"
    >
      {settings.data.map((c) => (
        <li key={c.id}>
          <Link
            to={connectorPath(c.id)}
            aria-label={c.name}
            className="focus-ring group flex items-center gap-4 px-4 py-3 transition-colors hover:bg-bg-hover"
          >
            <div className="flex size-8 shrink-0 items-center justify-center rounded-sm border border-border bg-bg">
              <Plug className="size-4 text-fg-muted" strokeWidth={1.5} />
            </div>
            <div className="flex min-w-0 flex-1 flex-col">
              <span className="text-sm font-medium text-fg">{c.name}</span>
              <span className="truncate text-sm text-fg-muted">{c.description}</span>
            </div>
            <div className="flex shrink-0 items-center gap-4 text-xs text-fg-muted">
              <LoginStatus connector={c} />
              <ReposReady connector={c} />
            </div>
            <ChevronRight
              className="size-4 shrink-0 text-fg-subtle transition-colors group-hover:text-fg"
              strokeWidth={1.5}
            />
          </Link>
        </li>
      ))}
    </ul>
  );
}

export function LoginStatus({ connector: c }: { connector: ConnectorSettings }) {
  if (c.loginKeys.length === 0) return <span className="text-fg-subtle">No login here</span>;
  return c.loginSet ? (
    <StatusDot status="succeeded" label="Login set" />
  ) : (
    <StatusDot status="queued" label="Login missing" className="text-warning" />
  );
}

function ReposReady({ connector: c }: { connector: ConnectorSettings }) {
  const ready = c.repos.filter((r) => r.ready).length;
  const total = c.repos.length;
  return (
    <span className={cn("w-28 text-right", ready < total && "text-warning")}>
      {total === 0 ? "No repos" : `${total} ${total === 1 ? "repo" : "repos"}`}
    </span>
  );
}
