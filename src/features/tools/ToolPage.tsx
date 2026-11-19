/**
 * One tool's page, for a script (`/tools/<project>/<tool>`) or a runner agent
 * (`/agents/<project>/<tool>`): Overview, Agent (runner agents only, from
 * `features/agent-editor`), Run, Runs, Schedules, Config and Outputs (when the manifest names
 * config files and outputs).
 */
import type { ReactNode } from "react";
import { Link, Navigate, useLocation, useParams, useSearchParams } from "react-router";
import { Bell, BellRing, Play, SearchX, Star, TriangleAlert } from "lucide-react";
import { AgentTab } from "@/features/agent-editor/AgentTab";
import { ConfigTab } from "@/features/config/ConfigTab";
import {
  useFavourites,
  useNotificationSettings,
  useSetFavourite,
  useSetNotificationSettings,
} from "@/features/settings/queries";
import { OutputsTab } from "@/features/outputs/OutputsTab";
import { SchedulesTab } from "@/features/schedules/SchedulesTab";
import { RunForm } from "@/features/runs/RunForm";
import { RunHistory } from "@/features/runs/RunHistory";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { EmptyState } from "@/components/ui/empty-state";
import { Page } from "@/components/ui/page";
import { Skeleton } from "@/components/ui/skeleton";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { toast } from "@/components/ui/toast-store";
import { Tooltip } from "@/components/ui/tooltip";
import type { Param, Project, Tool } from "@/lib/ipc";
import { useTool } from "@/lib/queries";
import { cn } from "@/lib/utils";
import { CommandPreview } from "./CommandPreview";
import { formatDefault, formatType, optionLabel, optionValue } from "./format";
import { ToolBadges } from "./ToolBadges";

export function ToolPage() {
  const { projectId, toolId } = useParams();
  const location = useLocation();
  const [searchParams, setSearchParams] = useSearchParams();
  const { project, tool, isPending } = useTool(projectId, toolId);
  const isAgent = !!project?.manifest?.agents;

  if (isPending) {
    return (
      <div className="mx-auto w-full max-w-[1200px] px-8 py-10" aria-busy="true">
        <Skeleton className="h-10 w-72" />
        <Skeleton className="mt-3 h-5 w-[480px]" />
      </div>
    );
  }

  // Runner agents live under Agents; older links (runs, schedules, the menu bar) still work.
  if (isAgent && location.pathname.startsWith("/tools/")) {
    return (
      <Navigate
        replace
        to={`/agents/${encodeURIComponent(projectId ?? "")}/${encodeURIComponent(toolId ?? "")}${location.search}`}
      />
    );
  }

  const problem = project?.agentProblems.find((p) => p.id === toolId);
  if (project && !tool && problem && !project.errors.length) {
    return (
      <Page title={toolId ?? ""} description="This agent can't run until it's fixed.">
        <div
          role="alert"
          className="mb-6 flex items-start gap-2 rounded-sm border border-warning/40 bg-warning/5 px-3 py-2 text-sm text-warning"
        >
          <TriangleAlert className="mt-0.5 size-4 shrink-0" strokeWidth={1.5} />
          <span className="font-mono text-xs break-words">{problem.message}</span>
        </div>
        <AgentTab projectId={project.id} agentId={problem.id} />
      </Page>
    );
  }

  if (!project || !tool || project.errors.length) {
    const back = isAgent
      ? { to: "/agents", label: "Back to Agents" }
      : { to: "/tools", label: "Back to Scripts" };
    return (
      <Page title="Tool not found">
        <EmptyState
          icon={SearchX}
          title="This tool isn't in any manifest"
          description="It may have been renamed or removed, or its manifest has a problem. The Scripts page lists every manifest it found."
          action={
            <Button asChild variant="primary">
              <Link to={back.to}>{back.label}</Link>
            </Button>
          }
        />
      </Page>
    );
  }

  const hasConfig = (project.manifest?.configFiles.length ?? 0) > 0;
  const hasOutputs = (project.manifest?.outputs.length ?? 0) > 0 || !!project.manifest?.worktrees;
  const available: Record<TabName, boolean> = {
    overview: true,
    agent: isAgent,
    run: true,
    runs: true,
    schedules: true,
    config: hasConfig,
    outputs: hasOutputs,
  };
  const requested = searchParams.get("tab") as TabName;
  const tab = TABS.includes(requested) && available[requested] ? requested : "overview";
  const setTab = (value: string) => setSearchParams({ tab: value }, { replace: true });

  return (
    <Page
      title={tool.name}
      description={tool.description}
      actions={
        <>
          <ToolToggles projectId={project.id} toolId={tool.id} />
          {tab !== "run" && (
            <Button variant="primary" onClick={() => setTab("run")}>
              <Play strokeWidth={1.5} />
              Run
            </Button>
          )}
        </>
      }
    >
      <div className="-mt-4 mb-6 flex flex-wrap items-center gap-1.5">
        <ToolBadges tool={tool} />
      </div>
      <Tabs value={tab} onValueChange={setTab}>
        <TabsList>
          <TabsTrigger value="overview">Overview</TabsTrigger>
          {isAgent && <TabsTrigger value="agent">Agent</TabsTrigger>}
          <TabsTrigger value="run">Run</TabsTrigger>
          <TabsTrigger value="runs">Runs</TabsTrigger>
          <TabsTrigger value="schedules">Schedules</TabsTrigger>
          {hasConfig && <TabsTrigger value="config">Config</TabsTrigger>}
          {hasOutputs && <TabsTrigger value="outputs">Outputs</TabsTrigger>}
        </TabsList>
        <TabsContent value="overview">
          <Overview project={project} tool={tool} />
        </TabsContent>
        {isAgent && (
          <TabsContent value="agent">
            <AgentTab projectId={project.id} agentId={tool.id} />
          </TabsContent>
        )}
        <TabsContent value="run">
          <RunForm project={project} tool={tool} />
        </TabsContent>
        <TabsContent value="runs">
          <ToolRuns projectId={project.id} toolId={tool.id} />
        </TabsContent>
        <TabsContent value="schedules">
          <SchedulesTab project={project} tool={tool} />
        </TabsContent>
        {hasConfig && (
          <TabsContent value="config">
            <ConfigTab projectId={project.id} />
          </TabsContent>
        )}
        {hasOutputs && (
          <TabsContent value="outputs">
            <OutputsTab projectId={project.id} hasWorktrees={!!project.manifest?.worktrees} />
          </TabsContent>
        )}
      </Tabs>
    </Page>
  );
}

/** Star: in the menu bar's favourites. Bell: notify when a run succeeds. */
function ToolToggles({ projectId, toolId }: { projectId: string; toolId: string }) {
  const key = `${projectId}/${toolId}`;
  const favourites = useFavourites();
  const setFavourite = useSetFavourite();
  const notifications = useNotificationSettings();
  const setNotifications = useSetNotificationSettings();
  const starred = favourites.data?.includes(key) ?? false;
  const belled = notifications.data?.successTools.includes(key) ?? false;
  const failed = (err: Error) =>
    toast("Couldn't save", { description: err.message, variant: "error" });

  return (
    <>
      <Tooltip content={starred ? "Remove from the menu bar" : "Add to the menu bar"}>
        <Button
          variant="ghost"
          size="icon"
          aria-label="In the menu bar"
          aria-pressed={starred}
          disabled={!favourites.data}
          onClick={() =>
            setFavourite.mutate({ projectId, toolId, on: !starred }, { onError: failed })
          }
        >
          <Star className={cn(starred && "fill-fg text-fg")} strokeWidth={1.5} />
        </Button>
      </Tooltip>
      <Tooltip content={belled ? "Stop notifying when it succeeds" : "Notify when it succeeds too"}>
        <Button
          variant="ghost"
          size="icon"
          aria-label="Notify when it succeeds"
          aria-pressed={belled}
          disabled={!notifications.data}
          onClick={() => {
            if (!notifications.data) return;
            const others = notifications.data.successTools.filter((k) => k !== key);
            setNotifications.mutate(
              { ...notifications.data, successTools: belled ? others : [...others, key] },
              { onError: failed },
            );
          }}
        >
          {belled ? <BellRing className="text-fg" strokeWidth={1.5} /> : <Bell strokeWidth={1.5} />}
        </Button>
      </Tooltip>
    </>
  );
}

const TABS = ["overview", "agent", "run", "runs", "schedules", "config", "outputs"] as const;
type TabName = (typeof TABS)[number];

function ToolRuns({ projectId, toolId }: { projectId: string; toolId: string }) {
  return (
    <RunHistory
      tool={{ projectId, toolId }}
      emptyTitle="Not run yet"
      emptyDescription="Runs of this tool show up here, with their output."
    />
  );
}

function Overview({ project, tool }: { project: Project; tool: Tool }) {
  const cwd =
    tool.cwd && tool.cwd !== "." ? `${project.displayDir}/${tool.cwd}` : project.displayDir;

  return (
    <div className="grid gap-6 lg:grid-cols-[minmax(0,1fr)_280px]">
      <div className="flex min-w-0 flex-col gap-6">
        {tool.confirm && (
          <div
            role="note"
            className="flex gap-3 rounded-md border border-warning/40 bg-warning/5 px-4 py-3"
          >
            <TriangleAlert className="mt-0.5 size-4 shrink-0 text-warning" strokeWidth={1.5} />
            <div className="flex flex-col gap-0.5 text-sm">
              <span className="font-medium text-warning">Asks before every run</span>
              <span className="text-fg-muted">{tool.confirm}</span>
            </div>
          </div>
        )}

        <Card>
          <CardHeader className="pb-4">
            <CardTitle className="text-base">Command</CardTitle>
            <CardDescription>
              Runs without a shell in <span className="font-mono text-fg">{cwd}</span>. Bracketed
              groups are left out when their inputs are empty.
            </CardDescription>
          </CardHeader>
          <CardContent>
            <CommandPreview command={tool.command} />
          </CardContent>
        </Card>

        {tool.params.length > 0 && (
          <InputsCard
            title="Arguments"
            description="Fill the command's placeholders."
            params={tool.params}
          />
        )}
        {tool.env.length > 0 && (
          <InputsCard
            title="Environment"
            description="Passed as environment variables. A switched-on boolean is set to 1."
            params={tool.env}
            mono
          />
        )}
      </div>

      <aside aria-label="Details" className="flex flex-col gap-5 text-sm">
        <Detail label="Project">{project.name}</Detail>
        <Detail label="Tool folder">
          <span className="font-mono text-xs break-all text-fg select-text">
            {project.displayDir}
          </span>
        </Detail>
        <Detail label="Manifest">
          <span className="font-mono text-xs break-all text-fg select-text">
            {project.displayManifestPath}
          </span>
        </Detail>
        {project.clients.length > 0 && (
          <Detail label="Clients">
            <div className="flex flex-wrap gap-1.5">
              {project.clients.map((c) => (
                <Badge key={c} className="font-mono">
                  {c}
                </Badge>
              ))}
            </div>
          </Detail>
        )}
        {Object.keys(tool.setEnv).length > 0 && (
          <Detail label="Always sets">
            <ul className="flex flex-col gap-0.5 font-mono text-xs text-fg">
              {Object.entries(tool.setEnv).map(([k, v]) => (
                <li key={k}>
                  {k}={v}
                </li>
              ))}
            </ul>
          </Detail>
        )}
      </aside>
    </div>
  );
}

function InputsCard({
  title,
  description,
  params,
  mono = false,
}: {
  title: string;
  description: string;
  params: Param[];
  mono?: boolean;
}) {
  return (
    <section aria-label={title} className="flex flex-col gap-3">
      <div>
        <h3 className="text-base font-semibold tracking-tight">{title}</h3>
        <p className="text-sm text-fg-muted">{description}</p>
      </div>
      <Table>
        <TableHeader>
          <TableRow className="hover:bg-transparent">
            <TableHead className="w-[30%]">Name</TableHead>
            <TableHead className="w-24">Type</TableHead>
            <TableHead className="w-28">Default</TableHead>
            <TableHead>Description</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {params.map((p) => (
            <TableRow key={p.name}>
              <TableCell className="py-2.5 align-top">
                <div className="flex flex-col">
                  <span className="flex items-center gap-2 font-medium">
                    {p.label ?? p.name}
                    {p.required && <Badge variant="accent">Required</Badge>}
                  </span>
                  {(mono || p.label) && (
                    <span className="font-mono text-xs text-fg-subtle">
                      {mono ? p.name : `{${p.name}}`}
                    </span>
                  )}
                </div>
              </TableCell>
              <TableCell className="py-2.5 align-top font-mono text-xs text-fg-muted">
                {formatType(p)}
              </TableCell>
              <TableCell className="py-2.5 align-top font-mono text-xs">
                {formatDefault(p.default) ?? <span className="text-fg-subtle">—</span>}
              </TableCell>
              <TableCell className="py-2.5 align-top text-fg-muted">
                <ParamDescription param={p} />
              </TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </section>
  );
}

function ParamDescription({ param }: { param: Param }) {
  return (
    <div className="flex flex-col gap-1">
      {param.description && <span>{param.description}</span>}
      {param.flag && (
        <span className="text-xs">
          Adds <code className="font-mono text-fg">{param.flag}</code> when on.
        </span>
      )}
      {param.glob && (
        <span className="text-xs">
          Suggests <code className="font-mono text-fg">{param.glob}</code>
        </span>
      )}
      {param.options.length > 0 && (
        <ul className="flex flex-col gap-0.5 text-xs">
          {param.options.map((o) => (
            <li key={optionValue(o)}>
              <code className="font-mono text-fg">{optionValue(o)}</code>
              {optionLabel(o) !== optionValue(o) && <> {optionLabel(o)}</>}
            </li>
          ))}
        </ul>
      )}
      {!param.description && !param.flag && !param.glob && param.options.length === 0 && (
        <span className="text-fg-subtle">—</span>
      )}
    </div>
  );
}

function Detail({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="flex flex-col gap-1.5">
      <span className="text-xs font-medium text-fg-subtle">{label}</span>
      <div className="text-fg">{children}</div>
    </div>
  );
}

/** Breadcrumb for the tool route: `Project / Tool`, from the scanned projects. */
/** An agent's crumb under Agents: just its name. */
export function AgentCrumb() {
  const { projectId, toolId } = useParams();
  const { tool } = useTool(projectId, toolId);
  return (
    <span data-tauri-drag-region className="font-medium text-fg">
      {tool?.name ?? toolId}
    </span>
  );
}

export function ToolCrumb() {
  const { projectId, toolId } = useParams();
  const { project, tool } = useTool(projectId, toolId);
  return (
    <>
      <span data-tauri-drag-region className="text-fg-muted">
        {project?.name ?? projectId}
      </span>
      <span data-tauri-drag-region className="text-fg-subtle">
        /
      </span>
      <span data-tauri-drag-region className="font-medium text-fg">
        {tool?.name ?? toolId}
      </span>
    </>
  );
}
