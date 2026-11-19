/**
 * Pipelines: this list (`/pipelines`), a pipeline's editor with its canvas and step inspector
 * (`PipelinePage`, `/pipelines/<id>`) and a pipeline run's page (`PipelineRunPage`,
 * `/pipelines/runs/<id>`).
 */
import { useState } from "react";
import { Link, useNavigate, useSearchParams } from "react-router";
import { Plus, Workflow } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogBody,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { EmptyState } from "@/components/ui/empty-state";
import { Input, Label } from "@/components/ui/input";
import { Page } from "@/components/ui/page";
import { Skeleton } from "@/components/ui/skeleton";
import { formatRelative } from "@/features/runs/format";
import { PipelineRuns } from "./PipelinePage";
import { usePipelines, useSavePipeline } from "./queries";
import { Badge } from "@/components/ui/badge";
import type { PipelineView } from "@/lib/ipc";
import { ClientFilter } from "@/features/client-scope/ClientScope";
import { groupByClient, type ClientGroup } from "@/features/client-scope/scope";
import { useClients } from "@/features/settings/clients/queries";

/** Every pipeline, and the latest pipeline runs. */
export function PipelinesPage() {
  const pipelines = usePipelines();
  const [creating, setCreating] = useState(false);
  const [params, setParams] = useSearchParams();
  const client = params.get("client");
  const clients = useClients().data?.clients ?? [];
  // What's for every client first, then each client's own.
  const groups = groupByClient(pipelines.data ?? [], (p) => p.def.for, clients, MISSING).filter(
    (g) => !client || g.client === null || g.client === client,
  );
  return (
    <Page
      title="Pipelines"
      description="Tools chained into one run: each step is a whole run, and steps that publish wait for you."
      actions={
        <div className="flex items-center gap-2">
          <ClientFilter
            value={client}
            clients={clients}
            onChange={(c) => setParams(c ? { client: c } : {}, { replace: true })}
          />
          <Button variant="primary" onClick={() => setCreating(true)}>
            <Plus className="size-4" strokeWidth={1.5} />
            New pipeline
          </Button>
        </div>
      }
    >
      <div className="flex flex-col gap-10">
        {pipelines.isPending ? (
          <Skeleton className="h-32 w-full" />
        ) : pipelines.error ? (
          <p className="text-sm text-error">Couldn&apos;t list them: {pipelines.error.message}</p>
        ) : pipelines.data.length === 0 ? (
          <EmptyState
            icon={Workflow}
            title="No pipelines yet"
            description="Chain triage, a gate and pickup, or any of your scripts and agents, into one run."
            action={<Button onClick={() => setCreating(true)}>New pipeline</Button>}
          />
        ) : groups.length === 0 ? (
          <p className="text-sm text-fg-muted">No pipelines for {client}.</p>
        ) : (
          groups.map((g) => (
            <PipelineGroup key={g.client ?? ""} group={g} missing={g.client === MISSING} />
          ))
        )}
        <PipelineRuns pipelineId={null} />
      </div>
      <NewPipelineDialog open={creating} onOpenChange={setCreating} />
    </Page>
  );
}

const MISSING = "Not in your clients";

/** One client's pipelines, or the ones for every client, under a heading. */
function PipelineGroup({ group, missing }: { group: ClientGroup<PipelineView>; missing: boolean }) {
  const title = group.client ?? "For every client";
  return (
    <section aria-label={title} className="flex flex-col gap-3">
      <header className="flex items-baseline gap-3">
        <h2 className="text-base font-semibold tracking-tight">{title}</h2>
        <span className="text-xs text-fg-muted">
          {group.client === null
            ? "Run on any repo"
            : missing
              ? "Marked for a client or repo that's been renamed or deleted"
              : `${group.client}'s repos only`}
        </span>
        <span className="ml-auto text-xs text-fg-muted">
          {group.items.length} pipeline{group.items.length === 1 ? "" : "s"}
        </span>
      </header>
      <ul
        aria-label={`${title} pipelines`}
        className="divide-y divide-border rounded-lg border border-border"
      >
        {group.items.map(({ item: p, repos }) => (
          <li key={p.id}>
            <Link
              to={`/pipelines/${p.id}`}
              className="flex items-center gap-4 px-4 py-3 transition-colors hover:bg-bg-hover"
            >
              <span className="flex min-w-0 flex-1 flex-col">
                <span className="truncate text-sm font-medium">{p.def.name}</span>
                <span className="truncate text-xs text-fg-muted">
                  {p.def.steps.length} step{p.def.steps.length === 1 ? "" : "s"}
                  {p.def.description ? ` · ${p.def.description}` : ""}
                </span>
              </span>
              {repos && (
                <span className="flex shrink-0 gap-1.5">
                  {repos.map((r) => (
                    <Badge
                      key={r}
                      variant={missing ? "warning" : undefined}
                      className="font-mono"
                      title={missing ? `${r} isn't in your clients` : `Only ${r}`}
                    >
                      {r}
                    </Badge>
                  ))}
                </span>
              )}
              {p.problems.length > 0 && (
                <span className="shrink-0 text-xs text-error">
                  {p.problems.length} problem{p.problems.length === 1 ? "" : "s"}
                </span>
              )}
              <span
                className="w-16 shrink-0 text-right text-xs whitespace-nowrap text-fg-muted"
                title={p.updatedAt}
              >
                {formatRelative(p.updatedAt)}
              </span>
            </Link>
          </li>
        ))}
      </ul>
    </section>
  );
}

function NewPipelineDialog({
  open,
  onOpenChange,
}: {
  open: boolean;
  onOpenChange: (o: boolean) => void;
}) {
  const navigate = useNavigate();
  const save = useSavePipeline();
  const [name, setName] = useState("");
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>New pipeline</DialogTitle>
        </DialogHeader>
        <DialogBody className="flex flex-col gap-1.5">
          <Label htmlFor="new-pipeline-name">Name</Label>
          <Input
            id="new-pipeline-name"
            value={name}
            placeholder="Bug to draft PR"
            onChange={(e) => setName(e.target.value)}
          />
          <p className="text-xs text-fg-muted">
            Saved as a file in the repo's <span className="font-mono">pipelines/</span> folder,
            named after it, so it can be shared like an agent.
          </p>
          {save.error && <p className="text-sm text-error">{save.error.message}</p>}
        </DialogBody>
        <DialogFooter>
          <Button onClick={() => onOpenChange(false)}>Cancel</Button>
          <Button
            variant="primary"
            disabled={!name.trim() || save.isPending}
            onClick={() =>
              save.mutate(
                {
                  id: null,
                  version: null,
                  def: {
                    name: name.trim(),
                    description: null,
                    inputs: [
                      { name: "client", label: "Client", required: true },
                      { name: "ticket", label: "Ticket", required: false },
                    ],
                    steps: [],
                  },
                },
                { onSuccess: (p) => navigate(`/pipelines/${p.id}`) },
              )
            }
          >
            Create
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
