import { useState } from "react";
import { CalendarClock } from "lucide-react";
import { EmptyState } from "@/components/ui/empty-state";
import { Page } from "@/components/ui/page";
import { Skeleton } from "@/components/ui/skeleton";
import type { ScheduleView } from "@/lib/ipc";
import { useProjects } from "@/lib/queries";
import { usePipeline } from "@/features/pipelines/queries";
import { PipelineScheduleDialog } from "./PipelineScheduleDialog";
import { ScheduleDialog } from "./ScheduleDialog";
import { ScheduleTable } from "./ScheduleTable";
import { useSchedules } from "./queries";

export function SchedulesPage() {
  const schedules = useSchedules();
  const projects = useProjects();
  const [editing, setEditing] = useState<ScheduleView | null>(null);
  const project = editing && projects.data?.find((p) => p.id === editing.schedule.projectId);
  const tool = project?.manifest?.tools.find((t) => t.id === editing?.schedule.toolId);

  return (
    <Page
      title="Schedules"
      description="Tools and pipelines that run on their own, even when DevSpace is closed."
    >
      {schedules.isPending ? (
        <Skeleton className="h-40 w-full" />
      ) : schedules.error ? (
        <p className="text-sm text-error">Couldn't load schedules: {schedules.error.message}</p>
      ) : schedules.data.length === 0 ? (
        <EmptyState
          icon={CalendarClock}
          title="No schedules"
          description="Open a tool and add a schedule on its Schedules tab, or a pipeline and add one under Schedules, to run it every day, on weekdays or every few minutes."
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
