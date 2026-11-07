import { Link } from "react-router";
import { ArrowRight, Bot, LayoutGrid, Play, TriangleAlert } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import { EmptyState } from "@/components/ui/empty-state";
import { Page } from "@/components/ui/page";
import { Skeleton } from "@/components/ui/skeleton";
import type { AppSummary } from "@/lib/ipc";
import { AppIcon } from "./icons";
import { useApps } from "./queries";

/** What an App lacks for having no pages built into DevSpace. */
export const NO_PAGES = "This App has no pages yet";

/** The Apps page: a card per App with its agents, tools and problems. */
export function AppsPage({ registered }: { registered: string[] }) {
  const apps = useApps();
  return (
    <Page
      title="Apps"
      description="Agents with pages of their own: start them, see their runs and work with what they produce."
    >
      {apps.isPending ? (
        <div className="grid gap-4 md:grid-cols-2" aria-busy="true">
          <Skeleton className="h-40" />
          <Skeleton className="h-40" />
        </div>
      ) : apps.error ? (
        <EmptyState
          icon={TriangleAlert}
          title="Couldn't list the Apps"
          description={apps.error.message}
        />
      ) : apps.data.length === 0 ? (
        <EmptyState
          icon={LayoutGrid}
          title="No Apps yet"
          description="An App is a folder in apps/ with an app.json, found through a manifest's apps glob."
        />
      ) : (
        <div className="grid gap-4 md:grid-cols-2">
          {apps.data.map((app) => (
            <AppCard
              key={`${app.projectId}/${app.id}`}
              app={app}
              hasPages={registered.includes(app.id)}
            />
          ))}
        </div>
      )}
    </Page>
  );
}

function AppCard({ app, hasPages }: { app: AppSummary; hasPages: boolean }) {
  const problems = hasPages ? app.problems : [NO_PAGES, ...app.problems];
  const href = `/apps/${encodeURIComponent(app.id)}`;
  return (
    <Card className="flex flex-col" aria-label={app.name}>
      <div className="flex items-start gap-3 p-5 pb-4">
        <div className="flex size-9 shrink-0 items-center justify-center rounded-md border border-border bg-bg">
          <AppIcon name={app.icon} className="text-fg-muted" />
        </div>
        <div className="flex min-w-0 flex-1 flex-col gap-1">
          <h2 className="text-base font-semibold tracking-tight">
            <Link to={href} className="focus-ring rounded-sm hover:underline">
              {app.name}
            </Link>
          </h2>
          {app.description && <p className="text-sm text-fg-muted">{app.description}</p>}
        </div>
      </div>

      <div className="flex flex-col gap-3 px-5 pb-4 text-[13px]">
        {app.agents.length > 0 && (
          <div className="flex flex-wrap items-center gap-2">
            <span className="text-xs text-fg-muted">Agents</span>
            {app.agents.map((a) => (
              <Link
                key={a.id}
                to={`/agents/${encodeURIComponent(app.projectId)}/${encodeURIComponent(a.toolId)}`}
                className="inline-flex items-center gap-1 rounded-sm text-fg hover:underline"
              >
                <Bot className="size-3.5 text-fg-muted" strokeWidth={1.5} />
                {a.name}
              </Link>
            ))}
          </div>
        )}
        {app.tools.length > 0 && (
          <div className="flex flex-wrap items-center gap-2">
            <span className="text-xs text-fg-muted">Tools</span>
            {app.tools.map((t) => (
              <Link
                key={`${t.projectId}/${t.toolId}`}
                to={`/tools/${encodeURIComponent(t.projectId)}/${encodeURIComponent(t.toolId)}`}
                className="inline-flex items-center gap-1 rounded-sm text-fg hover:underline"
              >
                <Play className="size-3.5 text-fg-muted" strokeWidth={1.5} />
                {t.name}
              </Link>
            ))}
          </div>
        )}
        {problems.length > 0 && (
          <ul
            aria-label="Problems"
            className="flex flex-col gap-1 rounded-sm border border-warning/40 bg-warning/5 px-3 py-2 text-warning"
          >
            {problems.map((p) => (
              <li key={p} className="flex items-start gap-2">
                <TriangleAlert className="mt-0.5 size-3.5 shrink-0" strokeWidth={1.5} />
                <span className="break-words">{p}</span>
              </li>
            ))}
          </ul>
        )}
      </div>

      <div className="mt-auto flex items-center justify-between gap-3 rounded-b-md border-t border-border bg-bg px-5 py-3">
        <span className="font-mono text-xs text-fg-subtle">apps/{app.id}</span>
        {hasPages && (
          <Button asChild size="sm">
            <Link to={href}>
              Open
              <ArrowRight strokeWidth={1.5} />
            </Link>
          </Button>
        )}
      </div>
    </Card>
  );
}
