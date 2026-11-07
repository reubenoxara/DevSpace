import { useMemo, useState, type FormEvent } from "react";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogBody,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Label } from "@/components/ui/input";
import {
  Select,
  SelectContent,
  SelectGroup,
  SelectItem,
  SelectLabel,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Skeleton } from "@/components/ui/skeleton";
import type { PipelineView, Project, Tool } from "@/lib/ipc";
import { useProjects } from "@/lib/queries";
import { usePipelines } from "@/features/pipelines/queries";

/** What a new schedule runs. */
export type ScheduleTarget =
  { kind: "tool"; project: Project; tool: Tool } | { kind: "pipeline"; pipeline: PipelineView };

type Choice = { value: string; label: string; detail: string; target: ScheduleTarget | null };

/** The Schedules page's first step: pick the agent, script or pipeline to schedule. */
export function NewScheduleDialog({
  onPick,
  onOpenChange,
}: {
  onPick: (target: ScheduleTarget) => void;
  onOpenChange: (open: boolean) => void;
}) {
  const projects = useProjects();
  const pipelines = usePipelines();
  const [value, setValue] = useState("");

  const groups = useMemo(() => {
    const agents: Choice[] = [];
    const scripts: Choice[] = [];
    for (const project of projects.data ?? []) {
      for (const tool of project.manifest?.tools ?? []) {
        const choice: Choice = {
          value: `tool:${project.id}/${tool.id}`,
          label: tool.name,
          detail: tool.interactive ? `${project.name}, asks questions` : project.name,
          // A tool that asks questions needs someone at the terminal.
          target: tool.interactive ? null : { kind: "tool", project, tool },
        };
        (tool.kind === "agent" ? agents : scripts).push(choice);
      }
    }
    const flows: Choice[] = (pipelines.data ?? []).map((p) => ({
      value: `pipeline:${p.id}`,
      label: p.def.name,
      detail: p.problems.length ? "has problems" : `${p.def.steps.length} steps`,
      target: p.problems.length ? null : { kind: "pipeline", pipeline: p },
    }));
    const byName = (a: Choice, b: Choice) => a.label.localeCompare(b.label);
    return [
      { label: "Agents", choices: agents.sort(byName) },
      { label: "Scripts", choices: scripts.sort(byName) },
      { label: "Pipelines", choices: flows.sort(byName) },
    ].filter((g) => g.choices.length > 0);
  }, [projects.data, pipelines.data]);

  const picked = groups.flatMap((g) => g.choices).find((c) => c.value === value)?.target ?? null;
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (picked) onPick(picked);
  };

  return (
    <Dialog open onOpenChange={onOpenChange}>
      <DialogContent className="max-w-lg">
        <DialogHeader>
          <DialogTitle>New schedule</DialogTitle>
          <DialogDescription>
            Pick an agent, a script or a pipeline to run on its own, even with DevSpace closed.
          </DialogDescription>
        </DialogHeader>
        <form onSubmit={submit} className="flex flex-col">
          <DialogBody>
            {projects.isPending || pipelines.isPending ? (
              <Skeleton className="h-8 w-full" />
            ) : groups.length === 0 ? (
              <p className="text-sm text-fg-muted">
                Nothing to schedule yet: add a workspace folder in Settings, or a pipeline.
              </p>
            ) : (
              <div className="flex flex-col gap-1.5">
                <Label htmlFor="schedule-target">Run</Label>
                <Select value={value} onValueChange={setValue}>
                  <SelectTrigger id="schedule-target" aria-label="Run">
                    <SelectValue placeholder="Choose what to run" />
                  </SelectTrigger>
                  <SelectContent>
                    {groups.map((g) => (
                      <SelectGroup key={g.label}>
                        <SelectLabel>{g.label}</SelectLabel>
                        {g.choices.map((c) => (
                          <SelectItem key={c.value} value={c.value} disabled={!c.target}>
                            {c.label}
                            <span className="ml-2 text-fg-subtle">{c.detail}</span>
                          </SelectItem>
                        ))}
                      </SelectGroup>
                    ))}
                  </SelectContent>
                </Select>
              </div>
            )}
          </DialogBody>
          <DialogFooter>
            <Button type="button" onClick={() => onOpenChange(false)}>
              Cancel
            </Button>
            <Button type="submit" variant="primary" disabled={!picked}>
              Continue
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
