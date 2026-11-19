/**
 * Every schedule. New schedule picks an agent, a script or a pipeline (grouped; tools that ask
 * questions and pipelines with problems are shown but can't be picked), then opens the same
 * editor as a tool's Schedules tab or the pipeline's page.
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
  const [editing, setEditing] = useState<ScheduleView | null>(null);
  const [creating, setCreating] = useState<ScheduleTarget | "pick" | null>(null);
  const project = editing && projects.data?.find((p) => p.id === editing.schedule.projectId);
  const tool = project?.manifest?.tools.find((t) => t.id === editing?.schedule.toolId);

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
        <ScheduleTable schedules={schedules.data} showTool onEdit={setEditing} />
      )}
      {editing?.schedule.pipeline && (
        <EditPipelineSchedule view={editing} onClose={() => setEditing(null)} />
      )}
      {editing && !editing.schedule.pipeline && project && tool && (
        <ScheduleDialog
          project={project}
          tool={tool}
          schedule={editing.schedule}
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

function EditPipelineSchedule({ view, onClose }: { view: ScheduleView; onClose: () => void }) {
  const pipeline = usePipeline(view.schedule.pipeline?.id ?? "");
  if (!pipeline.data) return null;
  return (
    <PipelineScheduleDialog
      pipeline={pipeline.data}
      schedule={view.schedule}
      onOpenChange={(open) => !open && onClose()}
    />
  );
}
