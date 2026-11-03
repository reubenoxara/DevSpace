import { useEffect, useRef, useState } from "react";
import { Link, useParams } from "react-router";
import { ExternalLink, Play, RotateCw, ScrollText, Server, Square } from "lucide-react";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";
import { Page } from "@/components/ui/page";
import { Skeleton } from "@/components/ui/skeleton";
import { StatusDot } from "@/components/ui/status-dot";
import { toast } from "@/components/ui/toast-store";
import { ipc, type ServiceInfo } from "@/lib/ipc";
import { useProjects } from "@/lib/queries";
import { cn } from "@/lib/utils";
import { useServiceAction, useServiceLog, useServices } from "./queries";

/** One service of a project, such as code-review's review UI, on its own page. */
export function ServicePage() {
  const { projectId = "", serviceId = "" } = useParams();
  const projects = useProjects();
  const services = useServices(projectId);
  const project = projects.data?.find((p) => p.id === projectId);
  const service = services.data?.find((s) => s.id === serviceId);

  if (projects.isPending || services.isPending) {
    return (
      <div className="mx-auto w-full max-w-[1200px] px-8 py-10" aria-busy="true">
        <Skeleton className="h-10 w-72" />
        <Skeleton className="mt-3 h-5 w-[480px]" />
      </div>
    );
  }
  if (!project || !service) {
    return (
      <Page title="Service not found">
        <EmptyState
          icon={Server}
          title="This service isn't in any manifest"
          description="Its manifest may have changed or been removed."
          action={
            <Button asChild variant="primary">
              <Link to="/tools">Back to Tools</Link>
            </Button>
          }
        />
      </Page>
    );
  }
  return (
    <Page title={service.name} description={service.description ?? undefined}>
      <ServicePanel projectId={projectId} service={service} />
    </Page>
  );
}

/** Breadcrumb for the service route: project, then service. */
export function ServiceCrumb() {
  const { projectId = "", serviceId = "" } = useParams();
  const projects = useProjects();
  const services = useServices(projectId);
  return (
    <>
      <span data-tauri-drag-region className="text-fg-muted">
        {projects.data?.find((p) => p.id === projectId)?.name ?? projectId}
      </span>
      <span data-tauri-drag-region className="text-fg-subtle">
        /
      </span>
      <span data-tauri-drag-region className="font-medium text-fg">
        {services.data?.find((s) => s.id === serviceId)?.name ?? serviceId}
      </span>
    </>
  );
}

function ServicePanel({ projectId, service: s }: { projectId: string; service: ServiceInfo }) {
  const action = useServiceAction(projectId);
  const active = s.status === "starting" || s.status === "running";
  const ready = s.status === "running" && !!s.url;
  // Show the output while it's starting or after it failed; the page otherwise.
  const [logOpen, setLogOpen] = useState(false);
  const showLog = logOpen || s.status === "failed" || (active && !ready);

  const run = (kind: "start" | "stop" | "restart") =>
    action.mutate(
      { action: kind, serviceId: s.id },
      {
        onError: (err) =>
          toast(`Couldn't ${kind} ${s.name}`, { description: err.message, variant: "error" }),
      },
    );

  return (
    <section aria-label={s.name} className="flex flex-col gap-4">
      <header className="flex items-center justify-between gap-4">
        <div className="flex items-center gap-3">
          <StatusDot status={s.status} />
          {s.port !== null && active && (
            <span className="font-mono text-xs text-fg-subtle">port {s.port}</span>
          )}
        </div>
        <div className="flex shrink-0 items-center gap-1">
          {ready && s.url && (
            <Button variant="ghost" size="sm" onClick={() => openInBrowser(s.url!)}>
              <ExternalLink strokeWidth={1.5} />
              Open in browser
            </Button>
          )}
          {s.status !== "idle" && (
            <Button
              variant="ghost"
              size="sm"
              aria-pressed={logOpen}
              onClick={() => setLogOpen(!logOpen)}
              className={cn(logOpen && "bg-bg-hover text-fg")}
            >
              <ScrollText strokeWidth={1.5} />
              Output
            </Button>
          )}
          {active ? (
            <>
              <Button size="sm" disabled={action.isPending} onClick={() => run("restart")}>
                <RotateCw strokeWidth={1.5} />
                Restart
              </Button>
              <Button
                size="sm"
                variant="destructive-ghost"
                className="border border-error/40"
                disabled={action.isPending}
                onClick={() => run("stop")}
              >
                <Square strokeWidth={1.5} />
                Stop
              </Button>
            </>
          ) : (
            <Button
              variant="primary"
              size="sm"
              disabled={action.isPending}
              onClick={() => run("start")}
            >
              <Play strokeWidth={1.5} />
              Start
            </Button>
          )}
        </div>
      </header>

      {s.error && (
        <div
          role="alert"
          className="rounded-sm border border-error/40 bg-error/5 px-3 py-2 text-sm text-error"
        >
          {s.error}
        </div>
      )}
      {active && !ready && (
        <p className="text-sm text-fg-muted">
          Waiting for it to answer
          {s.port !== null && (
            <>
              {" "}
              on port <span className="font-mono">{s.port}</span>
            </>
          )}
          …
        </p>
      )}
      {showLog && <ServiceLog projectId={projectId} serviceId={s.id} />}
      {ready && s.url && s.embeddable === null && (
        <p className="text-sm text-fg-muted">Checking whether it can be shown here…</p>
      )}
      {ready && s.url && s.embeddable === true && (
        <iframe
          title={s.name}
          src={s.url}
          className="h-[calc(100vh-300px)] min-h-[480px] w-full rounded-md border border-border bg-bg"
        />
      )}
      {ready && s.url && s.embeddable === false && (
        <EmptyState
          icon={ExternalLink}
          title="It opens in your browser"
          description={
            <>
              {s.name} is running, but it tells browsers not to show it inside other apps (its{" "}
              <code className="font-mono">frame-ancestors</code> setting), so DevSpace can't show it
              here.
            </>
          }
          action={
            <Button variant="primary" onClick={() => openInBrowser(s.url!)}>
              <ExternalLink strokeWidth={1.5} />
              Open in browser
            </Button>
          }
        />
      )}
      {s.status === "idle" && (
        <p className="text-sm text-fg-subtle">
          Not running. Start it to use it here; it stops when DevSpace quits.
        </p>
      )}
    </section>
  );
}

function openInBrowser(url: string) {
  void ipc
    .openUrl(url)
    .catch((err: Error) =>
      toast("Couldn't open it", { description: err.message, variant: "error" }),
    );
}

function ServiceLog({ projectId, serviceId }: { projectId: string; serviceId: string }) {
  const log = useServiceLog(projectId, serviceId, true);
  const pre = useRef<HTMLPreElement>(null);
  useEffect(() => {
    if (pre.current) pre.current.scrollTop = pre.current.scrollHeight;
  }, [log.data]);
  return (
    <pre
      ref={pre}
      aria-label="Output"
      className="max-h-56 overflow-y-auto rounded-md border border-border bg-bg p-3 font-mono text-[12px] leading-5 whitespace-pre-wrap text-fg-muted select-text"
    >
      {log.data || "No output yet."}
    </pre>
  );
}
