import { useState } from "react";
import { useNavigate } from "react-router";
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
import { toast } from "@/components/ui/toast-store";
import { useSchedules } from "@/features/schedules/queries";
import { plural } from "./model";
import { useDeleteAgent } from "./queries";

/**
 * Deleting a runner agent: its folder goes to the Trash (so Finder's Put Back
 * undoes it), its schedules are removed, and its runs stay in history.
 */
export function DeleteAgent({
  projectId,
  agentId,
  name,
}: {
  projectId: string;
  agentId: string;
  name: string;
}) {
  const navigate = useNavigate();
  const [open, setOpen] = useState(false);
  const del = useDeleteAgent(projectId, agentId);
  const schedules = useSchedules({ projectId, toolId: agentId }).data?.length ?? 0;
  const scheduled = schedules
    ? ` Its ${plural(schedules, "schedule", "schedules")} ${schedules === 1 ? "is" : "are"} removed, so nothing fires for it again.`
    : "";

  return (
    <section
      aria-label="Delete agent"
      className="flex max-w-[720px] items-start justify-between gap-6 rounded-md border border-border px-4 py-3"
    >
      <div className="flex flex-col gap-0.5">
        <span className="text-sm font-medium text-fg">Delete agent</span>
        <span className="text-xs text-fg-muted">
          Moves <span className="font-mono">{agentId}/</span> to the Trash, with its reports, logs
          and inputs.{scheduled} Its runs stay in history.
        </span>
      </div>
      <Button
        size="sm"
        variant="destructive-ghost"
        className="shrink-0"
        onClick={() => setOpen(true)}
      >
        Delete…
      </Button>
      <Dialog open={open} onOpenChange={setOpen}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Delete {name}?</DialogTitle>
            <DialogDescription>
              Its folder goes to the Trash, where Put Back in Finder restores it.{scheduled} Its
              runs stay in history.
            </DialogDescription>
          </DialogHeader>
          {del.error && (
            <DialogBody>
              <p role="alert" className="text-sm text-error">
                {del.error.message}
              </p>
            </DialogBody>
          )}
          <DialogFooter>
            <Button onClick={() => setOpen(false)}>Cancel</Button>
            <Button
              variant="destructive"
              disabled={del.isPending}
              onClick={() =>
                del.mutate(undefined, {
                  onSuccess: (done) => {
                    setOpen(false);
                    toast(`Moved ${name} to the Trash`, {
                      description: done.schedules
                        ? `And removed its ${plural(done.schedules, "schedule", "schedules")}.`
                        : undefined,
                    });
                    void navigate("/agents");
                  },
                })
              }
            >
              {del.isPending ? "Deleting…" : "Delete"}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </section>
  );
}
