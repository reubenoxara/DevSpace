import { useState } from "react";
import { CalendarClock } from "lucide-react";
import { EmptyState } from "@/components/ui/empty-state";
import { Page } from "@/components/ui/page";
import { Skeleton } from "@/components/ui/skeleton";
import type { ScheduleView } from "@/lib/ipc";
import { useProjects } from "@/lib/queries";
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
      description="Tools that run on their own, even when DevSpace is closed."
    >
      {schedules.isPending ? (
        <Skeleton className="h-40 w-full" />
      ) : schedules.error ? (
        <p className="text-sm text-error">Couldn't load schedules: {schedules.error.message}</p>
      ) : schedules.data.length === 0 ? (
        <EmptyState
          icon={CalendarClock}
          title="No schedules"
          description="Open a tool and add a schedule on its Schedules tab to run it every day, on weekdays or every few minutes."
        />
      ) : (
        <ScheduleTable schedules={schedules.data} showTool onEdit={setEditing} />
      )}
      {editing && project && tool && (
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
