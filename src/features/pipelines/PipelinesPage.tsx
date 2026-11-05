import { useState } from "react";
import { Link, useNavigate } from "react-router";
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
import { OrchestrationsSection } from "./Orchestrations";
import { PipelineRuns } from "./PipelinePage";
import { usePipelines, useSavePipeline } from "./queries";

/** Every pipeline, and the latest pipeline runs. */
export function PipelinesPage() {
  const pipelines = usePipelines();
  const [creating, setCreating] = useState(false);
  return (
    <Page
      title="Pipelines"
      description="Tools chained into one run: each step is a whole run, and steps that publish wait for you."
      actions={
        <Button variant="primary" onClick={() => setCreating(true)}>
          <Plus className="size-4" strokeWidth={1.5} />
          New pipeline
        </Button>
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
        ) : (
          <ul
            aria-label="Pipelines"
            className="divide-y divide-border rounded-lg border border-border"
          >
            {pipelines.data.map((p) => (
              <li key={p.id}>
                <Link
                  to={`/pipelines/${p.id}`}
                  className="flex items-center gap-4 px-4 py-3 transition-colors hover:bg-bg-hover"
                >
                  <span className="flex min-w-0 flex-col">
                    <span className="truncate text-sm font-medium">{p.def.name}</span>
                    <span className="truncate text-xs text-fg-muted">
                      {p.def.steps.length} step{p.def.steps.length === 1 ? "" : "s"}
                      {p.def.description ? ` · ${p.def.description}` : ""}
                    </span>
                  </span>
                  {p.problems.length > 0 && (
                    <span className="text-xs text-error">
                      {p.problems.length} problem{p.problems.length === 1 ? "" : "s"}
                    </span>
                  )}
                  <span className="ml-auto text-xs text-fg-muted" title={p.updatedAt}>
                    {formatRelative(p.updatedAt)}
                  </span>
                </Link>
              </li>
            ))}
          </ul>
        )}
        <PipelineRuns pipelineId={null} />
        <OrchestrationsSection />
      </div>
      <NewPipelineDialog open={creating} onOpenChange={setCreating} />
    </Page>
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
