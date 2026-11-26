import { useState } from "react";
import { Plus } from "lucide-react";
import { Button } from "@/components/ui/button";
import { PipelineScheduleDialog } from "@/features/schedules/PipelineScheduleDialog";
import { ScheduleTable } from "@/features/schedules/ScheduleTable";
import { useSchedules } from "@/features/schedules/queries";
import type { PipelineView, Schedule } from "@/lib/ipc";

/** A pipeline's schedules, with New schedule. */
export function PipelineSchedules({ pipeline }: { pipeline: PipelineView }) {
  const schedules = useSchedules({ pipelineId: pipeline.id });
  const [editing, setEditing] = useState<{ schedule: Schedule; copy: boolean } | "new" | null>(
    null,
  );
  const canStart = pipeline.problems.length === 0;
  return (
    <section aria-label="Schedules" className="flex flex-col gap-3">
      <div className="flex items-center justify-between">
        <h2 className="text-sm font-medium">Schedules</h2>
        <Button
          size="sm"
          disabled={!canStart}
          title={canStart ? undefined : "Fix the problems first."}
          onClick={() => setEditing("new")}
        >
          <Plus className="size-4" strokeWidth={1.5} />
          New schedule
        </Button>
      </div>
      {schedules.data && schedules.data.length > 0 ? (
        <ScheduleTable
          schedules={schedules.data}
          onEdit={(v) => setEditing({ schedule: v.schedule, copy: false })}
          onDuplicate={(v) => setEditing({ schedule: v.schedule, copy: true })}
        />
      ) : (
        <p className="text-sm text-fg-muted">
          Not scheduled. A schedule starts it on its own, even with DevSpace closed.
        </p>
      )}
      {editing && (
        <PipelineScheduleDialog
          pipeline={pipeline}
          schedule={editing === "new" ? undefined : editing.schedule}
          copy={editing !== "new" && editing.copy}
          onOpenChange={(open) => !open && setEditing(null)}
        />
      )}
    </section>
  );
}
