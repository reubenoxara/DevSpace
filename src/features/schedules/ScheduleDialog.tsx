import { useState, type FormEvent } from "react";
import { ToggleGroup } from "radix-ui";
import { TriangleAlert } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import {
  Dialog,
  DialogBody,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input, Label } from "@/components/ui/input";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Skeleton } from "@/components/ui/skeleton";
import { Switch } from "@/components/ui/switch";
import { toast } from "@/components/ui/toast-store";
import { defaultInputs, formatArgv } from "@/features/runs/format";
import { CommandBox, InputFields } from "@/features/runs/InputFields";
import { useCommandPreview, useLastInputs } from "@/features/runs/queries";
import {
  IpcError,
  type InputValue,
  type Project,
  type RunInputs,
  type Schedule,
  type Shape,
  type Tool,
} from "@/lib/ipc";
import { copyName, describeShape, formatUntil, nextRun } from "./format";
import { useSaveSchedule } from "./queries";

type Kind = Shape["kind"];

const KINDS: { value: Kind; label: string }[] = [
  { value: "weekdays", label: "Weekdays" },
  { value: "daily", label: "Every day" },
  { value: "days", label: "On chosen days" },
  { value: "hourly", label: "Every hour" },
  { value: "everyMinutes", label: "Every few minutes" },
];

// Monday first, as a week reads; values are launchd's (0 is Sunday).
const DAYS = [
  { value: 1, label: "Mon" },
  { value: 2, label: "Tue" },
  { value: 3, label: "Wed" },
  { value: 4, label: "Thu" },
  { value: 5, label: "Fri" },
  { value: 6, label: "Sat" },
  { value: 0, label: "Sun" },
];

/** A shape of another kind, keeping the time where it has one. */
function reshape(kind: Kind, from: Shape): Shape {
  const hour = "hour" in from ? from.hour : 8;
  const minute = "minute" in from ? from.minute : 30;
  switch (kind) {
    case "everyMinutes":
      return { kind, minutes: from.kind === "everyMinutes" ? from.minutes : 30 };
    case "hourly":
      return { kind, minute };
    case "daily":
    case "weekdays":
      return { kind, hour, minute };
    case "days":
      return { kind, days: from.kind === "days" ? from.days : [1, 3, 5], hour, minute };
  }
}

/** Creates a schedule for `tool`, edits `schedule`, or with `copy` adds a new one from it. */
export function ScheduleDialog({
  project,
  tool,
  schedule,
  copy = false,
  onOpenChange,
}: {
  project: Project;
  tool: Tool;
  schedule?: Schedule;
  copy?: boolean;
  onOpenChange: (open: boolean) => void;
}) {
  const last = useLastInputs(project.id, tool.id);
  return (
    <Dialog open onOpenChange={onOpenChange}>
      <DialogContent className="flex max-h-[88vh] max-w-2xl flex-col">
        <DialogHeader>
          <DialogTitle>
            {!schedule ? "New schedule" : copy ? "Duplicate schedule" : "Edit schedule"}
          </DialogTitle>
          <DialogDescription>
            {tool.name} runs on its own at these times, even with DevSpace closed, and its runs show
            up in Runs.
          </DialogDescription>
        </DialogHeader>
        {!schedule && last.isPending ? (
          <DialogBody>
            <Skeleton className="h-40 w-full" />
          </DialogBody>
        ) : (
          <ScheduleForm
            project={project}
            tool={tool}
            schedule={schedule}
            copy={copy}
            initial={schedule?.inputs ?? last.data ?? defaultInputs(tool.params, tool.env)}
            onDone={() => onOpenChange(false)}
          />
        )}
      </DialogContent>
    </Dialog>
  );
}

function ScheduleForm({
  project,
  tool,
  schedule,
  copy,
  initial,
  onDone,
}: {
  project: Project;
  tool: Tool;
  schedule?: Schedule;
  copy: boolean;
  initial: RunInputs;
  onDone: () => void;
}) {
  const save = useSaveSchedule();
  const editing = !!schedule && !copy;
  const [name, setName] = useState(
    copy ? copyName(schedule?.name ?? null) : (schedule?.name ?? ""),
  );
  const [shape, setShape] = useState<Shape>(
    schedule?.shape ?? { kind: "weekdays", hour: 8, minute: 30 },
  );
  const [inputs, setInputs] = useState<RunInputs>(initial);
  const [skip, setSkip] = useState(schedule?.skipIfRunning ?? true);
  const [confirmed, setConfirmed] = useState(schedule?.confirmed ?? false);
  const [showErrors, setShowErrors] = useState(false);
  const [serverErrors, setServerErrors] = useState<Record<string, string>>({});
  const preview = useCommandPreview(project.id, tool.id, inputs);

  const errors = showErrors ? { ...(preview.data?.errors ?? {}), ...serverErrors } : {};
  const set = (section: "params" | "env", key: string, value: InputValue) => {
    setServerErrors({});
    setInputs((prev) => ({ ...prev, [section]: { ...prev[section], [key]: value } }));
  };
  const shapeError =
    shape.kind === "days" && shape.days.length === 0
      ? "Pick at least one day."
      : shape.kind === "everyMinutes" && !(shape.minutes >= 1 && shape.minutes <= 1440)
        ? "Every 1 to 1440 minutes."
        : null;
  const next = nextRun(shape);
  const command = preview.data?.argv ? formatArgv(preview.data.argv, preview.data.env) : undefined;
  const needsConfirm = !!tool.confirm && !confirmed;

  const submit = (e: FormEvent) => {
    e.preventDefault();
    setShowErrors(true);
    if (shapeError || needsConfirm || (preview.data && !preview.data.argv)) return;
    save.mutate(
      {
        id: editing ? schedule.id : null,
        projectId: project.id,
        toolId: tool.id,
        name: name.trim() || null,
        shape,
        inputs,
        enabled: schedule?.enabled ?? true,
        skipIfRunning: skip,
        confirmed: !!tool.confirm && confirmed,
      },
      {
        onSuccess: (v) => {
          toast(editing ? "Schedule saved" : "Schedule added", {
            description: describeShape(v.schedule.shape),
            variant: "success",
          });
          onDone();
        },
        onError: (err) => {
          if (err instanceof IpcError && err.error.kind === "invalidInputs") {
            setServerErrors(err.error.message as Record<string, string>);
          } else {
            toast("Couldn't save the schedule", { description: err.message, variant: "error" });
          }
        },
      },
    );
  };

  return (
    <form onSubmit={submit} noValidate className="flex min-h-0 flex-1 flex-col">
      <DialogBody className="flex min-h-0 flex-1 flex-col gap-8 overflow-y-auto">
        <fieldset className="flex flex-col gap-4">
          <legend className="mb-4 text-base font-semibold tracking-tight">When</legend>
          <ShapePicker shape={shape} onChange={setShape} />
          <p className="text-xs text-fg-muted" aria-live="polite">
            {shapeError ? (
              <span className="text-error">{shapeError}</span>
            ) : next ? (
              <>
                {describeShape(shape)}. Next: {formatUntil(next)}.
              </>
            ) : (
              <>{describeShape(shape)}, counted from when it's saved or your Mac starts.</>
            )}
          </p>
        </fieldset>

        <div className="flex flex-col gap-1.5">
          <Label htmlFor="schedule-name">Name</Label>
          <Input
            id="schedule-name"
            placeholder="Optional, e.g. Morning pickup"
            value={name}
            onChange={(e) => setName(e.target.value)}
            className="max-w-md"
          />
        </div>

        <InputFields project={project} tool={tool} inputs={inputs} errors={errors} onChange={set} />
        <CommandBox command={command} label="Each time, it runs" />

        <label className="flex items-start gap-3">
          <Switch checked={skip} onCheckedChange={setSkip} className="mt-0.5" />
          <span className="flex flex-col gap-0.5">
            <span className="text-sm font-medium text-fg">
              Skip a run while the last one is going
            </span>
            <span className="text-xs text-fg-muted">
              So a slow run never has a second copy started on top of it.
            </span>
          </span>
        </label>

        {tool.confirm && (
          <div className="flex flex-col gap-3 rounded-md border border-warning/40 bg-warning/5 px-4 py-3">
            <div className="flex gap-2 text-sm text-warning">
              <TriangleAlert className="mt-0.5 size-4 shrink-0" strokeWidth={1.5} />
              {tool.confirm}
            </div>
            <label className="flex items-center gap-2 text-sm text-fg">
              <Checkbox checked={confirmed} onCheckedChange={(on) => setConfirmed(on === true)} />
              Run it on this schedule without asking each time
            </label>
            {showErrors && needsConfirm && (
              <span className="text-xs text-error">
                Tick this to schedule a tool that asks first.
              </span>
            )}
          </div>
        )}
      </DialogBody>
      <DialogFooter>
        <Button type="button" onClick={onDone}>
          Cancel
        </Button>
        <Button type="submit" variant="primary" disabled={save.isPending}>
          {editing ? "Save" : "Add schedule"}
        </Button>
      </DialogFooter>
    </form>
  );
}

export function ShapePicker({
  shape,
  onChange,
}: {
  shape: Shape;
  onChange: (shape: Shape) => void;
}) {
  const time =
    "hour" in shape
      ? `${String(shape.hour).padStart(2, "0")}:${String(shape.minute).padStart(2, "0")}`
      : "";
  const setTime = (value: string) => {
    const [h, m] = value.split(":").map(Number);
    if (Number.isInteger(h) && Number.isInteger(m) && "hour" in shape) {
      onChange({ ...shape, hour: h, minute: m });
    }
  };

  return (
    <div className="flex flex-wrap items-end gap-3">
      <div className="flex flex-col gap-1.5">
        <Label htmlFor="schedule-kind">Repeat</Label>
        <Select value={shape.kind} onValueChange={(k) => onChange(reshape(k as Kind, shape))}>
          <SelectTrigger id="schedule-kind" className="w-48">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {KINDS.map((k) => (
              <SelectItem key={k.value} value={k.value}>
                {k.label}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
      </div>

      {shape.kind === "everyMinutes" && (
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="schedule-minutes">Every</Label>
          <div className="flex items-center gap-2">
            <Input
              id="schedule-minutes"
              inputMode="numeric"
              value={Number.isNaN(shape.minutes) ? "" : String(shape.minutes)}
              onChange={(e) => onChange({ ...shape, minutes: Number.parseInt(e.target.value, 10) })}
              className="w-20 font-mono"
            />
            <span className="text-sm text-fg-muted">minutes</span>
          </div>
        </div>
      )}

      {shape.kind === "hourly" && (
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="schedule-minute">At minute</Label>
          <Select
            value={String(shape.minute)}
            onValueChange={(m) => onChange({ ...shape, minute: Number(m) })}
          >
            <SelectTrigger id="schedule-minute" className="w-24 font-mono">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {Array.from({ length: 12 }, (_, i) => i * 5).map((m) => (
                <SelectItem key={m} value={String(m)}>
                  :{String(m).padStart(2, "0")}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </div>
      )}

      {"hour" in shape && (
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="schedule-time">At</Label>
          <Input
            id="schedule-time"
            type="time"
            value={time}
            onChange={(e) => setTime(e.target.value)}
            className="w-28 font-mono"
          />
        </div>
      )}

      {shape.kind === "days" && (
        <ToggleGroup.Root
          type="multiple"
          aria-label="Days"
          value={shape.days.map(String)}
          onValueChange={(v) => onChange({ ...shape, days: v.map(Number) })}
          className="flex h-8 items-center gap-1"
        >
          {DAYS.map((d) => (
            <ToggleGroup.Item
              key={d.value}
              value={String(d.value)}
              className="focus-ring h-8 w-11 rounded-sm border border-border text-sm text-fg-muted transition-colors hover:text-fg data-[state=on]:border-fg data-[state=on]:bg-fg data-[state=on]:text-bg"
            >
              {d.label}
            </ToggleGroup.Item>
          ))}
        </ToggleGroup.Root>
      )}
    </div>
  );
}
