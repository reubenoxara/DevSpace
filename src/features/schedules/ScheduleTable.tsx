import { useState } from "react";
import { Link } from "react-router";
import { MoreHorizontal, Pencil, Play, Trash2 } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { StatusDot } from "@/components/ui/status-dot";
import { Switch } from "@/components/ui/switch";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import { toast } from "@/components/ui/toast-store";
import { Tooltip } from "@/components/ui/tooltip";
import { pipelineStatus } from "@/features/pipelines/model";
import { formatDateTime, formatRelative } from "@/features/runs/format";
import type { ScheduleView } from "@/lib/ipc";
import { describeShape, formatUntil, nextRun } from "./format";
import { useDeleteSchedule, useRunScheduleNow, useSetScheduleEnabled } from "./queries";

/** Schedules with their next and last runs, an on/off switch and actions. */
export function ScheduleTable({
  schedules,
  showTool = false,
  onEdit,
}: {
  schedules: ScheduleView[];
  showTool?: boolean;
  /** Not given for a schedule whose tool is gone. */
  onEdit: (view: ScheduleView) => void;
}) {
  const enable = useSetScheduleEnabled();
  const runNow = useRunScheduleNow();
  const [deleting, setDeleting] = useState<ScheduleView | null>(null);
  const now = new Date();

  return (
    <>
      <Table aria-label="Schedules">
        <TableHeader>
          <TableRow className="hover:bg-transparent">
            <TableHead>When</TableHead>
            {showTool && <TableHead>Tool</TableHead>}
            <TableHead className="w-36">Next run</TableHead>
            <TableHead className="w-36">Last run</TableHead>
            <TableHead className="w-16">On</TableHead>
            <TableHead className="w-10" />
          </TableRow>
        </TableHeader>
        <TableBody>
          {schedules.map((view) => {
            const s = view.schedule;
            const when = describeShape(s.shape);
            const next = s.enabled ? nextRun(s.shape, now) : null;
            const pipeline = s.pipeline ?? null;
            const gone = pipeline ? view.pipelineName == null : view.toolName == null;
            return (
              <TableRow key={s.id} className="hover:bg-transparent">
                <TableCell>
                  <div className="flex flex-col gap-0.5">
                    <span className="flex items-center gap-2 font-medium text-fg">
                      {when}
                      {s.enabled && view.agent === "needsRepair" && (
                        <Tooltip content="Its LaunchAgent is missing or out of date, so it may not fire. DevSpace repairs it when it starts, or save the schedule again.">
                          <Badge variant="warning">Not loaded</Badge>
                        </Tooltip>
                      )}
                    </span>
                    {(s.name || s.lastSkippedAt) && (
                      <span className="text-xs text-fg-subtle">
                        {s.name}
                        {s.name && s.lastSkippedAt && " · "}
                        {s.lastSkippedAt && (
                          <span title={formatDateTime(s.lastSkippedAt)}>
                            skipped {formatRelative(s.lastSkippedAt)}, the last run was still going
                          </span>
                        )}
                      </span>
                    )}
                  </div>
                </TableCell>
                {showTool && (
                  <TableCell>
                    {pipeline ? (
                      gone ? (
                        <span className="text-sm text-error">
                          Pipeline <span className="font-mono">{pipeline.id}</span> is gone
                        </span>
                      ) : (
                        <Link
                          to={`/pipelines/${encodeURIComponent(pipeline.id)}`}
                          className="focus-ring rounded-sm hover:underline"
                        >
                          <span className="font-medium">{view.pipelineName}</span>
                          <span className="ml-2 text-xs text-fg-subtle">Pipeline</span>
                        </Link>
                      )
                    ) : gone ? (
                      <span className="text-sm text-error">
                        <span className="font-mono">{s.toolId}</span> isn't in a manifest now
                      </span>
                    ) : (
                      <Link
                        to={`/tools/${encodeURIComponent(s.projectId)}/${encodeURIComponent(s.toolId)}?tab=schedules`}
                        className="focus-ring rounded-sm hover:underline"
                      >
                        <span className="font-medium">{view.toolName}</span>
                        <span className="ml-2 text-xs text-fg-subtle">{view.projectName}</span>
                      </Link>
                    )}
                  </TableCell>
                )}
                <TableCell className="text-fg-muted">
                  {!s.enabled ? (
                    <span className="text-fg-subtle">Off</span>
                  ) : next ? (
                    <span title={formatDateTime(next.toISOString())}>{formatUntil(next, now)}</span>
                  ) : (
                    <span className="text-fg-subtle">{when.toLowerCase()}</span>
                  )}
                </TableCell>
                <TableCell>
                  {pipeline ? (
                    view.lastPipelineRun ? (
                      <Link
                        to={`/pipelines/runs/${view.lastPipelineRun.id}`}
                        className="focus-ring inline-flex items-center gap-2 rounded-sm hover:underline"
                        title={
                          view.lastPipelineRun.reason ??
                          formatDateTime(view.lastPipelineRun.createdAt)
                        }
                      >
                        <StatusDot
                          status={pipelineStatus(view.lastPipelineRun.status).status}
                          showLabel={false}
                        />
                        <span className="text-fg-muted">
                          {formatRelative(view.lastPipelineRun.createdAt)}
                        </span>
                      </Link>
                    ) : (
                      <span className="text-fg-subtle">Not yet</span>
                    )
                  ) : view.lastRun ? (
                    <Link
                      to={`/runs/${view.lastRun.id}`}
                      className="focus-ring inline-flex items-center gap-2 rounded-sm hover:underline"
                      title={formatDateTime(view.lastRun.createdAt)}
                    >
                      <StatusDot status={view.lastRun.status} showLabel={false} />
                      <span className="text-fg-muted">
                        {formatRelative(view.lastRun.createdAt)}
                      </span>
                    </Link>
                  ) : (
                    <span className="text-fg-subtle">Not yet</span>
                  )}
                </TableCell>
                <TableCell>
                  <Switch
                    checked={s.enabled}
                    disabled={enable.isPending || (gone && !s.enabled)}
                    aria-label={`${when}: ${s.enabled ? "on" : "off"}`}
                    onCheckedChange={(on) =>
                      enable.mutate(
                        { id: s.id, enabled: on },
                        {
                          onError: (err) =>
                            toast(`Couldn't turn it ${on ? "on" : "off"}`, {
                              description: err.message,
                              variant: "error",
                            }),
                        },
                      )
                    }
                  />
                </TableCell>
                <TableCell>
                  <DropdownMenu>
                    <DropdownMenuTrigger asChild>
                      <Button variant="ghost" size="icon-sm" aria-label={`Actions for ${when}`}>
                        <MoreHorizontal strokeWidth={1.5} />
                      </Button>
                    </DropdownMenuTrigger>
                    <DropdownMenuContent align="end">
                      <DropdownMenuItem
                        disabled={!s.enabled}
                        onSelect={() =>
                          runNow.mutate(s.id, {
                            onSuccess: () =>
                              toast("Started", {
                                description: "Its run shows up in Runs in a moment.",
                                variant: "success",
                              }),
                            onError: (err) =>
                              toast("Couldn't run it", {
                                description: err.message,
                                variant: "error",
                              }),
                          })
                        }
                      >
                        <Play strokeWidth={1.5} />
                        Run now
                      </DropdownMenuItem>
                      <DropdownMenuItem disabled={gone} onSelect={() => onEdit(view)}>
                        <Pencil strokeWidth={1.5} />
                        Edit
                      </DropdownMenuItem>
                      <DropdownMenuSeparator />
                      <DropdownMenuItem
                        className="text-error data-[highlighted]:text-error"
                        onSelect={() => setDeleting(view)}
                      >
                        <Trash2 strokeWidth={1.5} />
                        Delete
                      </DropdownMenuItem>
                    </DropdownMenuContent>
                  </DropdownMenu>
                </TableCell>
              </TableRow>
            );
          })}
        </TableBody>
      </Table>
      {deleting && <DeleteDialog view={deleting} onClose={() => setDeleting(null)} />}
    </>
  );
}

function DeleteDialog({ view, onClose }: { view: ScheduleView; onClose: () => void }) {
  const remove = useDeleteSchedule();
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Delete this schedule?</DialogTitle>
          <DialogDescription>
            {describeShape(view.schedule.shape)}
            {(view.toolName ?? view.pipelineName) &&
              ` for ${view.toolName ?? view.pipelineName}`}{" "}
            stops, and its LaunchAgent is removed. Its runs stay in history.
          </DialogDescription>
        </DialogHeader>
        <DialogFooter>
          <Button onClick={onClose}>Cancel</Button>
          <Button
            variant="destructive"
            disabled={remove.isPending}
            onClick={() =>
              remove.mutate(view.schedule.id, {
                onSuccess: () => {
                  toast("Schedule deleted");
                  onClose();
                },
                onError: (err) =>
                  toast("Couldn't delete it", { description: err.message, variant: "error" }),
              })
            }
          >
            Delete schedule
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
