import { useState } from "react";
import { CalendarClock, MessageSquareText, Plus } from "lucide-react";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";
import { Skeleton } from "@/components/ui/skeleton";
import type { Project, Schedule, Tool } from "@/lib/ipc";
import { ScheduleDialog } from "./ScheduleDialog";
import { ScheduleTable } from "./ScheduleTable";
import { useSchedules } from "./queries";

/** The tool page's Schedules tab: this tool's schedules and the editor. */
export function SchedulesTab({ project, tool }: { project: Project; tool: Tool }) {
  const schedules = useSchedules({ projectId: project.id, toolId: tool.id });
  const [editing, setEditing] = useState<{ schedule: Schedule; copy: boolean } | "new" | null>(
    null,
  );

  if (tool.interactive) {
    return (
      <EmptyState
        icon={MessageSquareText}
        title="This tool can't be scheduled"
        description="It asks questions while it runs, so someone needs to be at the terminal."
      />
    );
  }
  if (schedules.isPending) return <Skeleton className="h-32 w-full" />;
  if (schedules.error) {
    return <p className="text-sm text-error">Couldn't load schedules: {schedules.error.message}</p>;
  }

  return (
    <div className="flex flex-col gap-4">
      {schedules.data.length === 0 ? (
        <EmptyState
          icon={CalendarClock}
          title="No schedules"
          description="Run this tool on its own every day, on weekdays or every few minutes, even with DevSpace closed."
          action={
            <Button variant="primary" onClick={() => setEditing("new")}>
              <Plus strokeWidth={1.5} />
              New schedule
            </Button>
          }
        />
      ) : (
        <>
          <div className="flex justify-end">
            <Button onClick={() => setEditing("new")}>
              <Plus strokeWidth={1.5} />
              New schedule
            </Button>
          </div>
          <ScheduleTable
            schedules={schedules.data}
            onEdit={(v) => setEditing({ schedule: v.schedule, copy: false })}
            onDuplicate={(v) => setEditing({ schedule: v.schedule, copy: true })}
          />
        </>
      )}
      {editing && (
        <ScheduleDialog
          project={project}
          tool={tool}
          schedule={editing === "new" ? undefined : editing.schedule}
          copy={editing !== "new" && editing.copy}
          onOpenChange={(open) => !open && setEditing(null)}
        />
      )}
    </div>
  );
}
