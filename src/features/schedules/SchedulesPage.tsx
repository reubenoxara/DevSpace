/**
 * Every schedule. New schedule picks an agent, a script or a pipeline (grouped; tools that ask
 * questions and pipelines with problems are shown but can't be picked), then opens the same
 * editor as a tool's Schedules tab or the pipeline's page. Duplicate opens that editor on a copy.
 */
import { useState } from "react";
import { CalendarClock, Plus } from "lucide-react";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";
import { Page } from "@/components/ui/page";
import { Skeleton } from "@/components/ui/skeleton";
import type { ScheduleView } from "@/lib/ipc";
import { useProjects } from "@/lib/queries";
import { usePipeline } from "@/features/pipelines/queries";
import { NewScheduleDialog, type ScheduleTarget } from "./NewScheduleDialog";
import { PipelineScheduleDialog } from "./PipelineScheduleDialog";
import { ScheduleDialog } from "./ScheduleDialog";
import { ScheduleTable } from "./ScheduleTable";
import { useSchedules } from "./queries";

export function SchedulesPage() {
  const schedules = useSchedules();
  const projects = useProjects();
  const [editing, setEditing] = useState<{ view: ScheduleView; copy: boolean } | null>(null);
  const [creating, setCreating] = useState<ScheduleTarget | "pick" | null>(null);
  const project = editing && projects.data?.find((p) => p.id === editing.view.schedule.projectId);
  const tool = project?.manifest?.tools.find((t) => t.id === editing?.view.schedule.toolId);

  const newButton = (
    <Button variant="primary" onClick={() => setCreating("pick")}>
      <Plus strokeWidth={1.5} />
      New schedule
    </Button>
  );

  return (
    <Page
      title="Schedules"
      description="Agents, scripts and pipelines that run on their own, even when DevSpace is closed."
      actions={schedules.data && schedules.data.length > 0 ? newButton : undefined}
    >
      {schedules.isPending ? (
        <Skeleton className="h-40 w-full" />
      ) : schedules.error ? (
        <p className="text-sm text-error">Couldn't load schedules: {schedules.error.message}</p>
      ) : schedules.data.length === 0 ? (
        <EmptyState
          icon={CalendarClock}
          title="No schedules"
          description="Run an agent, a script or a pipeline every day, on weekdays or every few minutes."
          action={newButton}
        />
      ) : (
        <ScheduleTable
          schedules={schedules.data}
          showTool
          onEdit={(view) => setEditing({ view, copy: false })}
          onDuplicate={(view) => setEditing({ view, copy: true })}
        />
      )}
      {editing?.view.schedule.pipeline && (
        <EditPipelineSchedule
          view={editing.view}
          copy={editing.copy}
          onClose={() => setEditing(null)}
        />
      )}
      {editing && !editing.view.schedule.pipeline && project && tool && (
        <ScheduleDialog
          project={project}
          tool={tool}
          schedule={editing.view.schedule}
          copy={editing.copy}
          onOpenChange={(open) => !open && setEditing(null)}
        />
      )}
      {creating === "pick" && (
        <NewScheduleDialog
          onPick={setCreating}
          onOpenChange={(open) => !open && setCreating(null)}
        />
      )}
      {creating !== null && creating !== "pick" && creating.kind === "tool" && (
        <ScheduleDialog
          project={creating.project}
          tool={creating.tool}
          onOpenChange={(open) => !open && setCreating(null)}
        />
      )}
      {creating !== null && creating !== "pick" && creating.kind === "pipeline" && (
        <PipelineScheduleDialog
          pipeline={creating.pipeline}
          onOpenChange={(open) => !open && setCreating(null)}
        />
      )}
    </Page>
  );
}

function EditPipelineSchedule({
  view,
  copy,
  onClose,
}: {
  view: ScheduleView;
  copy: boolean;
  onClose: () => void;
}) {
  const pipeline = usePipeline(view.schedule.pipeline?.id ?? "");
  if (!pipeline.data) return null;
  return (
    <PipelineScheduleDialog
      pipeline={pipeline.data}
      schedule={view.schedule}
      copy={copy}
      onOpenChange={(open) => !open && onClose()}
    />
  );
}
