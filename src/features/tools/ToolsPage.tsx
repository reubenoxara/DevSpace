import { useState } from "react";
import { Link } from "react-router";
import {
  ChevronRight,
  CircleAlert,
  FolderPlus,
  FolderSearch,
  RefreshCw,
  Search,
  Server,
} from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";
import { Input } from "@/components/ui/input";
import { Page } from "@/components/ui/page";
import { Skeleton } from "@/components/ui/skeleton";
import { StatusDot } from "@/components/ui/status-dot";
import { Tooltip } from "@/components/ui/tooltip";
import { useServices } from "@/features/services/queries";
import type { Project, Service, Tool } from "@/lib/ipc";
import { useProjects, useRescanProjects, useWorkspaces } from "@/lib/queries";
import { cn } from "@/lib/utils";
import { ToolBadges, ToolIcon } from "./ToolBadges";

export function ToolsPage() {
  const workspaces = useWorkspaces();
  const projects = useProjects();
  const rescan = useRescanProjects();
  const [query, setQuery] = useState("");

  const hasWorkspaces = (workspaces.data?.length ?? 0) > 0;
  const visible = filterProjects(projects.data ?? [], query);

  return (
    <Page
      title="Scripts"
      description="Your scripts and hand-written agents, found in your workspace folders."
      actions={
        <>
          <Tooltip content="Scan the workspace folders again">
            <Button
              variant="ghost"
              size="icon"
              aria-label="Rescan"
              disabled={!hasWorkspaces || rescan.isPending}
              onClick={() => rescan.mutate()}
            >
              <RefreshCw className={cn(rescan.isPending && "animate-spin")} strokeWidth={1.5} />
            </Button>
          </Tooltip>
          <Button asChild>
            <Link to="/settings">
              <FolderPlus strokeWidth={1.5} />
              Add workspace
            </Link>
          </Button>
        </>
      }
    >
      {workspaces.isPending || projects.isPending ? (
        <LoadingList />
      ) : projects.error ? (
        <p className="text-sm text-error">Couldn't scan for tools: {projects.error.message}</p>
      ) : !hasWorkspaces ? (
        <EmptyState
          icon={FolderSearch}
          title="No tools yet"
          description={
            <>
              Add a workspace folder in Settings. DevSpace looks inside it for{" "}
              <code className="font-mono text-fg">*.devspace.json</code> manifests.
            </>
          }
          action={
            <Button asChild variant="primary">
              <Link to="/settings">Open Settings</Link>
            </Button>
          }
        />
      ) : projects.data.length === 0 ? (
        <EmptyState
          icon={FolderSearch}
          title="No manifests found"
          description={
            <>
              None of your workspace folders has a manifest yet. Add a{" "}
              <code className="font-mono text-fg">&lt;name&gt;.devspace.json</code> to a manifests
              folder, or a <code className="font-mono text-fg">devspace.json</code> next to a tool,
              and it shows up here.
            </>
          }
        />
      ) : (
        <div className="flex flex-col gap-8">
          <div className="relative w-full max-w-80">
            <Search
              className="pointer-events-none absolute top-1/2 left-2.5 size-4 -translate-y-1/2 text-fg-subtle"
              strokeWidth={1.5}
            />
            <Input
              type="search"
              placeholder="Search tools…"
              aria-label="Search tools"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              className="pl-8"
            />
          </div>
          {visible.length === 0 ? (
            <p className="text-sm text-fg-muted">No tools match “{query}”.</p>
          ) : (
            visible.map(({ project, tools, services }) => (
              <ProjectSection
                key={project.manifestPath}
                project={project}
                tools={tools}
                services={services}
              />
            ))
          )}
        </div>
      )}
    </Page>
  );
}

type Visible = { project: Project; tools: Tool[]; services: Service[] };

/** Projects with the tools and services matching `query`. Broken projects match on their name only. */
function filterProjects(projects: Project[], query: string): Visible[] {
  const q = query.trim().toLowerCase();
  return (
    projects
      // Runner agents have their own page.
      .filter((project) => !project.manifest?.agents)
      .map((project) => {
        const ok = !project.errors.length;
        const tools = ok ? (project.manifest?.tools ?? []) : [];
        const services = ok ? (project.manifest?.services ?? []) : [];
        if (!q) return { project, tools, services };
        const projectMatches = project.name.toLowerCase().includes(q);
        const matches = (x: { name: string; description: string | null }) =>
          projectMatches ||
          x.name.toLowerCase().includes(q) ||
          (x.description ?? "").toLowerCase().includes(q);
        const visible = {
          project,
          tools: tools.filter(matches),
          services: services.filter(matches),
        };
        return projectMatches || visible.tools.length || visible.services.length ? visible : null;
      })
      .filter((x): x is Visible => x !== null)
  );
}

function ProjectSection({ project, tools, services }: Visible) {
  const broken = project.errors.length > 0;
  const count = project.manifest?.tools.length ?? 0;
  const serviceCount = project.manifest?.services.length ?? 0;

  return (
    <section aria-label={project.name} className="flex flex-col gap-3">
      <header className="flex items-baseline justify-between gap-4">
        <div className="flex min-w-0 items-baseline gap-3">
          <h2 className="text-base font-semibold tracking-tight">{project.name}</h2>
          <span className="truncate font-mono text-xs text-fg-subtle">{project.displayDir}</span>
        </div>
        {!broken && (
          <span className="shrink-0 text-xs text-fg-muted">
            {count} {count === 1 ? "tool" : "tools"}
            {serviceCount > 0 &&
              ` · ${serviceCount} ${serviceCount === 1 ? "service" : "services"}`}
          </span>
        )}
      </header>

      {broken ? (
        <ManifestErrors project={project} />
      ) : (
        <ul className="divide-y divide-border overflow-hidden rounded-md border border-border bg-bg-subtle">
          {tools.map((tool) => (
            <li key={tool.id}>
              <Link
                to={`/tools/${encodeURIComponent(project.id)}/${encodeURIComponent(tool.id)}`}
                className="focus-ring group flex items-center gap-4 px-4 py-3 transition-colors hover:bg-bg-hover"
              >
                <ToolIcon kind={tool.kind} />
                <div className="flex min-w-0 flex-1 flex-col">
                  <span className="text-sm font-medium text-fg">{tool.name}</span>
                  {tool.description && (
                    <span className="truncate text-sm text-fg-muted">{tool.description}</span>
                  )}
                </div>
                <div className="flex shrink-0 items-center gap-1.5">
                  <ToolBadges tool={tool} />
                </div>
                <ChevronRight
                  className="size-4 shrink-0 text-fg-subtle transition-colors group-hover:text-fg"
                  strokeWidth={1.5}
                />
              </Link>
            </li>
          ))}
          {services.length > 0 && <ServiceRows project={project} services={services} />}
        </ul>
      )}
    </section>
  );
}

/** A project's services, with whether each is running, opening their own page. */
function ServiceRows({ project, services }: { project: Project; services: Service[] }) {
  const status = useServices(project.id);
  return services.map((service) => {
    const info = status.data?.find((s) => s.id === service.id);
    return (
      <li key={service.id}>
        <Link
          to={`/tools/${encodeURIComponent(project.id)}/services/${encodeURIComponent(service.id)}`}
          className="focus-ring group flex items-center gap-4 px-4 py-3 transition-colors hover:bg-bg-hover"
        >
          <div className="flex size-8 shrink-0 items-center justify-center rounded-sm border border-border bg-bg">
            <Server className="size-4 text-fg-muted" strokeWidth={1.5} />
          </div>
          <div className="flex min-w-0 flex-1 flex-col">
            <span className="text-sm font-medium text-fg">{service.name}</span>
            {service.description && (
              <span className="truncate text-sm text-fg-muted">{service.description}</span>
            )}
          </div>
          <div className="flex shrink-0 items-center gap-3">
            {info && info.status !== "idle" && <StatusDot status={info.status} />}
            <Badge>Service</Badge>
          </div>
          <ChevronRight
            className="size-4 shrink-0 text-fg-subtle transition-colors group-hover:text-fg"
            strokeWidth={1.5}
          />
        </Link>
      </li>
    );
  });
}

function ManifestErrors({ project }: { project: Project }) {
  const n = project.errors.length;
  return (
    <div role="alert" className="rounded-md border border-error/40 bg-error/5 px-4 py-3">
      <div className="flex items-center gap-2 text-sm font-medium text-error">
        <CircleAlert className="size-4" strokeWidth={1.5} />
        {n === 1 ? "This manifest has a problem" : `This manifest has ${n} problems`}
      </div>
      <ul className="mt-2 flex flex-col gap-1 pl-6">
        {project.errors.map((error) => (
          <li key={error} className="font-mono text-xs text-fg-muted select-text">
            {error}
          </li>
        ))}
      </ul>
      <p className="mt-2 pl-6 text-xs text-fg-subtle">
        Fix <span className="font-mono">{project.displayManifestPath}</span> and it reloads on save.
      </p>
    </div>
  );
}

function LoadingList() {
  return (
    <div className="flex flex-col gap-3" aria-busy="true" aria-label="Loading tools">
      <Skeleton className="h-5 w-40" />
      <div className="divide-y divide-border rounded-md border border-border">
        {[0, 1, 2].map((i) => (
          <div key={i} className="flex items-center gap-4 px-4 py-3">
            <Skeleton className="size-8" />
            <div className="flex flex-1 flex-col gap-1.5">
              <Skeleton className="h-4 w-48" />
              <Skeleton className="h-3.5 w-80" />
            </div>
          </div>
        ))}
      </div>
    </div>
  );
}
