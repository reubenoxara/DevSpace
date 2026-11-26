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
import { Input, Label } from "@/components/ui/input";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Checkbox } from "@/components/ui/checkbox";
import { Switch } from "@/components/ui/switch";
import { Textarea } from "@/components/ui/textarea";
import { toast } from "@/components/ui/toast-store";
import { clientChoices, onlyChoices } from "@/features/pipelines/model";
import { IpcError, type PipelineView, type Schedule, type Shape } from "@/lib/ipc";
import { useProjects } from "@/lib/queries";
import { copyName, describeShape, formatUntil, nextRun } from "./format";
import { ShapePicker } from "./ScheduleDialog";
import { useSaveSchedule } from "./queries";

const NONE = "__none__";

/** Creates a schedule that starts `pipeline`, edits `schedule`, or with `copy` adds a new one from it. */
export function PipelineScheduleDialog({
  pipeline,
  schedule,
  copy = false,
  onOpenChange,
}: {
  pipeline: PipelineView;
  schedule?: Schedule;
  copy?: boolean;
  onOpenChange: (open: boolean) => void;
}) {
  const save = useSaveSchedule();
  const editing = !!schedule && !copy;
  const projects = useProjects();
  const clients = useMemo(
    () => clientChoices(pipeline.def, projects.data ?? []),
    [pipeline.def, projects.data],
  );
  const [name, setName] = useState(
    copy ? copyName(schedule?.name ?? null) : (schedule?.name ?? ""),
  );
  const [shape, setShape] = useState<Shape>(
    schedule?.shape ?? { kind: "weekdays", hour: 8, minute: 30 },
  );
  const [typed, setValues] = useState<Record<string, string>>(
    () => (schedule?.pipeline?.inputs as Record<string, string> | undefined) ?? {},
  );
  // A client input with one repo to choose starts on it.
  const values = useMemo(() => ({ ...onlyChoices(clients), ...typed }), [clients, typed]);
  const [lanes, setLanes] = useState<string>(schedule?.pipeline?.lanes ?? "none");
  const [skip, setSkip] = useState(schedule?.skipIfRunning ?? true);
  // Tickets from a Jira query, each in a lane of its own.
  const ticketInputs = pipeline.def.inputs.filter((i) => i.name !== "client");
  const savedQuery = schedule?.pipeline?.query ?? null;
  const [fromQuery, setFromQuery] = useState(!!savedQuery);
  const [queryInput, setQueryInput] = useState(
    savedQuery?.input ??
      ticketInputs.find((i) => /ticket/i.test(i.name))?.name ??
      ticketInputs[0]?.name ??
      "",
  );
  const [jql, setJql] = useState(savedQuery?.jql ?? "");
  const [max, setMax] = useState(savedQuery?.max ?? 2);
  const canQuery = ticketInputs.length > 0 && pipeline.def.inputs.some((i) => i.name === "client");
  const [errors, setErrors] = useState<Record<string, string>>({});
  const set = (key: string, value: string) => {
    setErrors({});
    setValues((v) => ({ ...v, [key]: value }));
  };

  const shapeError =
    shape.kind === "days" && shape.days.length === 0
      ? "Pick at least one day."
      : shape.kind === "everyMinutes" && !(shape.minutes >= 1 && shape.minutes <= 1440)
        ? "Every 1 to 1440 minutes."
        : null;
  const next = nextRun(shape);

  const submit = (e: FormEvent) => {
    e.preventDefault();
    const missing: Record<string, string> = {};
    for (const i of pipeline.def.inputs) {
      if (fromQuery && i.name === queryInput) continue;
      if (i.required && !(values[i.name] ?? "").trim()) {
        missing[i.name] = `${i.label || i.name} is needed.`;
      }
    }
    setErrors(missing);
    if (shapeError || Object.keys(missing).length) return;
    save.mutate(
      {
        id: editing ? schedule.id : null,
        projectId: "",
        toolId: "",
        name: name.trim() || null,
        shape,
        inputs: { params: {}, env: {} },
        enabled: schedule?.enabled ?? true,
        skipIfRunning: skip,
        confirmed: false,
        pipeline: {
          id: pipeline.id,
          inputs: fromQuery
            ? Object.fromEntries(Object.entries(values).filter(([k]) => k !== queryInput))
            : values,
          lanes: fromQuery ? queryInput : lanes === "none" ? null : lanes,
          query: fromQuery
            ? { input: queryInput, jql: jql.trim() || null, max: Math.min(10, Math.max(1, max)) }
            : null,
        },
      },
      {
        onSuccess: (v) => {
          toast(editing ? "Schedule saved" : "Schedule added", {
            description: describeShape(v.schedule.shape),
            variant: "success",
          });
          onOpenChange(false);
        },
        onError: (err) => {
          if (err instanceof IpcError && err.error.kind === "invalidInputs") {
            setErrors(err.error.message as Record<string, string>);
          } else {
            toast("Couldn't save the schedule", { description: err.message, variant: "error" });
          }
        },
      },
    );
  };

  return (
    <Dialog open onOpenChange={onOpenChange}>
      <DialogContent className="flex max-h-[88vh] max-w-2xl flex-col">
        <DialogHeader>
          <DialogTitle>
            {!schedule ? "New schedule" : copy ? "Duplicate schedule" : "Edit schedule"}
          </DialogTitle>
          <DialogDescription>
            {pipeline.def.name} starts on its own at these times, even with DevSpace closed. Steps
            that publish still wait for you on the pipeline run&apos;s page.
          </DialogDescription>
        </DialogHeader>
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
              <Label htmlFor="pipeline-schedule-name">Name</Label>
              <Input
                id="pipeline-schedule-name"
                placeholder="Optional, e.g. Morning reviews"
                value={name}
                onChange={(e) => setName(e.target.value)}
                className="max-w-md"
              />
            </div>

            {pipeline.def.inputs.length > 0 && (
              <fieldset className="flex flex-col gap-3">
                <legend className="mb-3 text-base font-semibold tracking-tight">Inputs</legend>
                {canQuery && (
                  <label className="flex items-start gap-2 text-sm">
                    <Checkbox
                      className="mt-0.5"
                      checked={fromQuery}
                      onCheckedChange={(v) => setFromQuery(v === true)}
                    />
                    <span className="flex flex-col gap-0.5">
                      Tickets from a Jira query
                      <span className="text-xs text-fg-muted">
                        Each time it fires, it reads the client&apos;s Jira and starts a lane for
                        each ticket this pipeline hasn&apos;t run on that has no open PR.
                      </span>
                    </span>
                  </label>
                )}
                {fromQuery && (
                  <div className="flex flex-col gap-3 rounded-md border border-border p-3">
                    {ticketInputs.length > 1 && (
                      <div className="flex flex-col gap-1.5">
                        <Label htmlFor="schedule-query-input">Tickets go in</Label>
                        <Select value={queryInput} onValueChange={setQueryInput}>
                          <SelectTrigger id="schedule-query-input" className="max-w-md">
                            <SelectValue />
                          </SelectTrigger>
                          <SelectContent>
                            {ticketInputs.map((i) => (
                              <SelectItem key={i.name} value={i.name}>
                                {i.label || i.name}
                              </SelectItem>
                            ))}
                          </SelectContent>
                        </Select>
                      </div>
                    )}
                    <div className="flex flex-col gap-1.5">
                      <Label htmlFor="schedule-jql">JQL</Label>
                      <Textarea
                        id="schedule-jql"
                        rows={2}
                        className="font-mono text-xs"
                        value={jql}
                        placeholder="Empty: your To Do tickets in the repo's Jira project, highest priority first"
                        onChange={(e) => setJql(e.target.value)}
                      />
                    </div>
                    <div className="flex flex-col gap-1.5">
                      <Label htmlFor="schedule-max">At most</Label>
                      <div className="flex items-center gap-2">
                        <Input
                          id="schedule-max"
                          inputMode="numeric"
                          className="w-20 font-mono"
                          value={Number.isNaN(max) ? "" : String(max)}
                          onChange={(e) => setMax(Number.parseInt(e.target.value, 10))}
                        />
                        <span className="text-sm text-fg-muted">tickets each time</span>
                      </div>
                    </div>
                  </div>
                )}
                {pipeline.def.inputs
                  .filter((i) => !(fromQuery && i.name === queryInput))
                  .map((i) => (
                    <div key={i.name} className="flex flex-col gap-1.5">
                      <Label htmlFor={`schedule-input-${i.name}`}>
                        {i.label || i.name}
                        {i.required ? " *" : ""}
                      </Label>
                      {clients[i.name]?.length && lanes !== i.name ? (
                        <Select
                          value={values[i.name] || NONE}
                          onValueChange={(v) => set(i.name, v === NONE ? "" : v)}
                        >
                          <SelectTrigger id={`schedule-input-${i.name}`}>
                            <SelectValue />
                          </SelectTrigger>
                          <SelectContent>
                            <SelectItem value={NONE} disabled={i.required}>
                              {i.required ? "Choose…" : "None"}
                            </SelectItem>
                            {clients[i.name].map((c) => (
                              <SelectItem key={c} value={c}>
                                <span className="font-mono">{c}</span>
                              </SelectItem>
                            ))}
                          </SelectContent>
                        </Select>
                      ) : (
                        <Input
                          id={`schedule-input-${i.name}`}
                          value={values[i.name] ?? ""}
                          onChange={(e) => set(i.name, e.target.value)}
                        />
                      )}
                      {errors[i.name] && (
                        <span className="text-xs text-error">{errors[i.name]}</span>
                      )}
                    </div>
                  ))}
                {!fromQuery && (
                  <div className="flex flex-col gap-1.5">
                    <Label htmlFor="schedule-lanes">Lanes</Label>
                    <Select
                      value={lanes}
                      onValueChange={(v) => {
                        if (clients[lanes]?.length) set(lanes, "");
                        setLanes(v);
                      }}
                    >
                      <SelectTrigger id="schedule-lanes" aria-label="Lanes" className="max-w-md">
                        <SelectValue />
                      </SelectTrigger>
                      <SelectContent>
                        <SelectItem value="none">One run</SelectItem>
                        {pipeline.def.inputs.map((i) => (
                          <SelectItem key={i.name} value={i.name}>
                            One lane per {(i.label || i.name).toLowerCase()}
                          </SelectItem>
                        ))}
                      </SelectContent>
                    </Select>
                    {lanes !== "none" && (
                      <p className="text-xs text-fg-muted">
                        Separate the values with commas or spaces. Each lane runs on its own, with
                        its own gates.
                      </p>
                    )}
                  </div>
                )}
              </fieldset>
            )}

            <label className="flex items-start gap-3">
              <Switch checked={skip} onCheckedChange={setSkip} className="mt-0.5" />
              <span className="flex flex-col gap-0.5">
                <span className="text-sm font-medium text-fg">
                  Skip while the last pipeline run is going
                </span>
                <span className="text-xs text-fg-muted">
                  Including one waiting for you, so unanswered gates don't pile up.
                </span>
              </span>
            </label>
          </DialogBody>
          <DialogFooter>
            <Button type="button" onClick={() => onOpenChange(false)}>
              Cancel
            </Button>
            <Button type="submit" variant="primary" disabled={save.isPending}>
              {editing ? "Save" : "Add schedule"}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
