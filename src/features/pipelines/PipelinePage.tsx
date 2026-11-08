import { useMemo, useState } from "react";
import { Link, useNavigate, useParams } from "react-router";
import { useQuery } from "@tanstack/react-query";
import { Lock, Plus, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import {
  Dialog,
  DialogBody,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input, Label } from "@/components/ui/input";
import { Page } from "@/components/ui/page";
import {
  Select,
  SelectContent,
  SelectGroup,
  SelectItem,
  SelectLabel,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Skeleton } from "@/components/ui/skeleton";
import { StatusDot } from "@/components/ui/status-dot";
import { formatRelative } from "@/features/runs/format";
import {
  ipc,
  type ConditionOp,
  type Orchestrates,
  type PipelineDef,
  type PipelineStep,
  type PipelineView,
  type Project,
  type Tool,
} from "@/lib/ipc";
import { useProjects } from "@/lib/queries";
import { cn } from "@/lib/utils";
import { PipelineCanvas } from "./PipelineCanvas";
import {
  canResume,
  clientChoices,
  isOrchestrator,
  orchestratorSummary,
  nextStepId,
  pipelineStatus,
  problemsFor,
  removeStep,
  renameStep,
  stepsBefore,
} from "./model";
import { PipelineSchedules } from "./PipelineSchedules";
import { StepSubagents } from "./StepSubagents";
import { usePipeline, usePipelineRuns, useSavePipeline } from "./queries";

export function PipelineCrumb() {
  const { id = "" } = useParams();
  const p = usePipeline(id);
  return (
    <span data-tauri-drag-region className="font-medium text-fg">
      {p.data?.def.name ?? "Pipeline"}
    </span>
  );
}

/** The tools a step can run: every non-interactive tool of a project without errors. */
function useStepTools() {
  const projects = useProjects();
  const orchestrators = useQuery({
    queryKey: ["orchestrators"],
    queryFn: ipc.listOrchestrators,
  }).data;
  return useMemo(() => {
    const list: { project: Project; tool: Tool }[] = [];
    for (const project of projects.data ?? []) {
      if (project.errors.length || !project.manifest) continue;
      for (const tool of project.manifest.tools) list.push({ project, tool });
    }
    const find = (s: PipelineStep) =>
      list.find((t) => t.project.id === s.projectId && t.tool.id === s.toolId);
    /** An orchestrator step's list and caps, from its agent. */
    const orchestrates = (s: PipelineStep): Orchestrates | undefined =>
      orchestrators?.find((o) => o.projectId === s.projectId && o.agentId === s.toolId)
        ?.orchestrates;
    return { list, find, orchestrates, loaded: !projects.isPending };
  }, [projects.data, projects.isPending, orchestrators]);
}

export function PipelinePage() {
  const { id = "" } = useParams();
  const pipeline = usePipeline(id);
  if (pipeline.isPending) {
    return (
      <Page title="Pipeline">
        <Skeleton className="h-64 w-full" />
      </Page>
    );
  }
  if (pipeline.error) {
    return (
      <Page title="Pipeline">
        <p className="text-sm text-error">Couldn't read it: {pipeline.error.message}</p>
      </Page>
    );
  }
  return <PipelineEditor key={pipeline.data.id} saved={pipeline.data} />;
}

function PipelineEditor({ saved }: { saved: PipelineView }) {
  const navigate = useNavigate();
  const [def, setDef] = useState<PipelineDef>(saved.def);
  const [selected, setSelected] = useState<string | null>(saved.def.steps[0]?.id ?? null);
  const [running, setRunning] = useState(false);
  const [runningStep, setRunningStep] = useState<string | null>(null);
  const [deleting, setDeleting] = useState(false);
  const save = useSavePipeline();
  const tools = useStepTools();
  const dirty = JSON.stringify(def) !== JSON.stringify(saved.def);
  const problems = saved.problems;
  const step = def.steps.find((s) => s.id === selected) ?? null;

  const setStep = (id: string, patch: Partial<PipelineStep>) =>
    setDef((d) => ({ ...d, steps: d.steps.map((s) => (s.id === id ? { ...s, ...patch } : s)) }));

  const addStep = () => {
    const id = nextStepId(def.steps, "step");
    setDef((d) => ({
      ...d,
      steps: [
        ...d.steps,
        {
          id,
          projectId: "",
          toolId: "",
          after: selected ? [selected] : [],
          inputs: {},
          gate: { manual: false, review: false, condition: null },
        },
      ],
    }));
    setSelected(id);
  };

  return (
    <Page
      title={def.name || "Untitled pipeline"}
      description={
        <span>
          <span className="font-mono text-xs">{saved.file}</span>
          {dirty ? " · Unsaved changes" : ` · Saved ${formatRelative(saved.updatedAt)}`}
        </span>
      }
      actions={
        <>
          <Button variant="ghost" size="sm" onClick={() => setDeleting(true)}>
            <Trash2 className="size-4" strokeWidth={1.5} />
            Delete
          </Button>
          <Button
            disabled={!dirty || save.isPending}
            onClick={() => save.mutate({ id: saved.id, def, version: saved.version })}
          >
            Save
          </Button>
          <Button
            variant="primary"
            disabled={dirty || problems.length > 0}
            title={
              dirty
                ? "Save it first."
                : problems.length
                  ? "Fix the problems below first."
                  : undefined
            }
            onClick={() => setRunning(true)}
          >
            Run…
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-8">
        <div className="grid grid-cols-2 gap-4">
          <div className="flex flex-col gap-1.5">
            <Label htmlFor="pipeline-name">Name</Label>
            <Input
              id="pipeline-name"
              value={def.name}
              onChange={(e) => setDef({ ...def, name: e.target.value })}
            />
          </div>
          <div className="flex flex-col gap-1.5">
            <Label htmlFor="pipeline-description">Description</Label>
            <Input
              id="pipeline-description"
              value={def.description ?? ""}
              onChange={(e) => setDef({ ...def, description: e.target.value || null })}
            />
          </div>
        </div>

        <PipelineInputs def={def} onChange={setDef} />

        <section aria-label="Steps" className="flex flex-col gap-3">
          <div className="flex items-center justify-between">
            <h2 className="text-sm font-medium">Steps</h2>
            <Button size="sm" onClick={addStep}>
              <Plus className="size-4" strokeWidth={1.5} />
              Add step
            </Button>
          </div>
          <div className="grid grid-cols-[minmax(0,1fr)_340px] gap-4">
            <PipelineCanvas
              steps={def.steps}
              toolName={(s) => tools.find(s)?.tool.name ?? (s.toolId || "Choose a tool")}
              publishes={(s) => !!tools.find(s)?.tool.publishes}
              orchestrates={(s) => {
                const o = tools.orchestrates(s);
                return o && orchestratorSummary(o, s.caps);
              }}
              selected={selected}
              onSelect={setSelected}
              problems={(id) => (dirty ? 0 : problemsFor(problems, id).length)}
              onWire={(from, to) => {
                const target = def.steps.find((s) => s.id === to);
                // Never a loop: a step can't come after one that comes after it.
                if (!target || target.after.includes(from)) return;
                if (stepsBefore(def.steps, from).includes(to)) return;
                setStep(to, { after: [...target.after, from] });
                setSelected(to);
              }}
            />
            {step ? (
              <StepInspector
                key={step.id}
                def={def}
                step={step}
                tools={tools}
                problems={dirty ? [] : problemsFor(problems, step.id)}
                onChange={(patch) => setStep(step.id, patch)}
                onRename={(to) => {
                  setDef((d) => renameStep(d, step.id, to));
                  setSelected(to);
                }}
                onRemove={() => {
                  setDef((d) => removeStep(d, step.id));
                  setSelected(null);
                }}
                onRunOnly={
                  dirty || problems.length > 0 ? undefined : () => setRunningStep(step.id)
                }
              />
            ) : (
              <p className="text-sm text-fg-muted">Pick a step to edit it.</p>
            )}
          </div>
        </section>

        {problems.length > 0 && (
          <section aria-label="Problems" className="flex flex-col gap-2">
            <h2 className="text-sm font-medium">
              {dirty ? "Problems when last saved" : "Problems"}
            </h2>
            <ul className="flex flex-col gap-1 font-mono text-[13px] text-error">
              {problems.map((p) => (
                <li key={p}>{p}</li>
              ))}
            </ul>
          </section>
        )}
        {save.error && <p className="text-sm text-error">{save.error.message}</p>}

        <PipelineSchedules pipeline={saved} />

        <PipelineRuns pipelineId={saved.id} />
      </div>

      <RunPipelineDialog
        open={running}
        onOpenChange={setRunning}
        pipeline={saved}
        onStarted={(runId) => navigate(`/pipelines/runs/${runId}`)}
      />
      {runningStep && (
        <RunPipelineDialog
          open
          onOpenChange={(o) => !o && setRunningStep(null)}
          pipeline={saved}
          stepOnly={{
            id: runningStep,
            publishes: !!tools.find(saved.def.steps.find((s) => s.id === runningStep)!)?.tool
              .publishes,
          }}
          onStarted={(runId) => navigate(`/pipelines/runs/${runId}`)}
        />
      )}
      <Dialog open={deleting} onOpenChange={setDeleting}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Delete {saved.def.name}?</DialogTitle>
          </DialogHeader>
          <DialogBody>
            <p className="text-sm text-fg-muted">
              Moves {saved.file} to the Trash. Its past runs stay in history with the steps they
              ran.
            </p>
          </DialogBody>
          <DialogFooter>
            <Button onClick={() => setDeleting(false)}>Cancel</Button>
            <Button
              variant="destructive"
              onClick={() => void ipc.deletePipeline(saved.id).then(() => navigate("/pipelines"))}
            >
              Delete
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </Page>
  );
}

/** What the pipeline asks for when it starts. */
function PipelineInputs({
  def,
  onChange,
}: {
  def: PipelineDef;
  onChange: (d: PipelineDef) => void;
}) {
  const set = (i: number, patch: Partial<PipelineDef["inputs"][number]>) =>
    onChange({ ...def, inputs: def.inputs.map((x, j) => (j === i ? { ...x, ...patch } : x)) });
  return (
    <section aria-label="Pipeline inputs" className="flex flex-col gap-2">
      <div className="flex items-center justify-between">
        <h2 className="text-sm font-medium">Inputs</h2>
        <Button
          size="sm"
          variant="ghost"
          onClick={() =>
            onChange({
              ...def,
              inputs: [...def.inputs, { name: "", label: "", required: false }],
            })
          }
        >
          <Plus className="size-4" strokeWidth={1.5} />
          Add input
        </Button>
      </div>
      <p className="text-xs text-fg-muted">
        Asked when the pipeline starts. Steps use them as{" "}
        <code className="font-mono">{"{inputs.name}"}</code>.
      </p>
      <ul className="flex flex-col gap-2">
        {def.inputs.map((input, i) => (
          <li
            key={i}
            className="flex items-center gap-2"
            aria-label={`Input ${input.name || i + 1}`}
          >
            <Input
              aria-label="Input name"
              placeholder="ticket"
              value={input.name}
              onChange={(e) => set(i, { name: e.target.value })}
              className="w-40 font-mono"
            />
            <Input
              aria-label="Input label"
              placeholder="Ticket"
              value={input.label}
              onChange={(e) => set(i, { label: e.target.value })}
              className="w-56"
            />
            <label className="flex items-center gap-2 text-sm text-fg-muted">
              <Checkbox
                checked={input.required}
                onCheckedChange={(v) => set(i, { required: v === true })}
              />
              Required
            </label>
            <Button
              size="icon"
              variant="ghost"
              aria-label={`Remove input ${input.name}`}
              onClick={() => onChange({ ...def, inputs: def.inputs.filter((_, j) => j !== i) })}
            >
              <Trash2 className="size-4" strokeWidth={1.5} />
            </Button>
          </li>
        ))}
      </ul>
    </section>
  );
}

/**
 * An orchestrator step: what it may ask for, and its caps for this pipeline,
 * which can only be lower than its agent's.
 */
function OrchestratorCaps({
  orchestrates,
  step,
  onChange,
}: {
  orchestrates: Orchestrates;
  step: PipelineStep;
  onChange: (caps: PipelineStep["caps"]) => void;
}) {
  const caps = step.caps ?? {};
  const set = (patch: { maxSpawns?: number | null; maxCostUsd?: number | null }) => {
    const next = { ...caps, ...patch };
    const clean: NonNullable<PipelineStep["caps"]> = {};
    if (next.maxSpawns != null) clean.maxSpawns = next.maxSpawns;
    if (next.maxCostUsd != null) clean.maxCostUsd = next.maxCostUsd;
    onChange(Object.keys(clean).length ? clean : undefined);
  };
  const number = (v: string) => (v.trim() === "" ? null : Number(v));
  return (
    <fieldset className="flex flex-col gap-2">
      <legend className="mb-1.5 text-sm text-fg-muted">Orchestrator</legend>
      <p className="text-xs text-fg-muted">{orchestratorSummary(orchestrates, step.caps)}</p>
      <div className="grid grid-cols-2 gap-2">
        <div className="flex flex-col gap-1">
          <Label htmlFor="cap-runs" className="text-xs">
            Most runs
          </Label>
          <Input
            id="cap-runs"
            type="number"
            min={1}
            max={orchestrates.maxSpawns}
            placeholder={String(orchestrates.maxSpawns)}
            value={caps.maxSpawns ?? ""}
            onChange={(e) => set({ maxSpawns: number(e.target.value) })}
          />
        </div>
        <div className="flex flex-col gap-1">
          <Label htmlFor="cap-spend" className="text-xs">
            Most spend ($)
          </Label>
          <Input
            id="cap-spend"
            type="number"
            min={0}
            step={0.5}
            max={orchestrates.maxCostUsd ?? undefined}
            placeholder={(orchestrates.maxCostUsd ?? 5).toFixed(2)}
            value={caps.maxCostUsd ?? ""}
            onChange={(e) => set({ maxCostUsd: number(e.target.value) })}
          />
        </div>
      </div>
      <p className="text-xs text-fg-muted">
        Leave empty for the agent&apos;s own caps. A step can only lower them; past them it waits
        for Allow more on the pipeline run&apos;s page.
      </p>
    </fieldset>
  );
}

const OPS: { value: ConditionOp; label: string }[] = [
  { value: "is", label: "is" },
  { value: "isNot", label: "is not" },
  { value: "contains", label: "contains" },
];

function StepInspector({
  def,
  step,
  tools,
  problems,
  onChange,
  onRename,
  onRemove,
  onRunOnly,
}: {
  def: PipelineDef;
  step: PipelineStep;
  tools: ReturnType<typeof useStepTools>;
  problems: string[];
  onChange: (patch: Partial<PipelineStep>) => void;
  onRename: (to: string) => void;
  onRemove: () => void;
  /** Runs this step alone; missing while it can't (unsaved, or problems). */
  onRunOnly?: () => void;
}) {
  // The inspector is keyed by the step's id, so a rename starts it afresh.
  const [name, setName] = useState(step.id);
  const chosen = tools.find(step);
  const before = stepsBefore(def.steps, step.id);
  const others = def.steps.filter((s) => s.id !== step.id);
  // DevSpace sets its own `DEVSPACE_` inputs (sessions, orchestrations).
  const fields = chosen
    ? [...chosen.tool.params, ...chosen.tool.env].filter((p) => !p.name.startsWith("DEVSPACE_"))
    : [];
  const orchestrates = chosen && isOrchestrator(chosen.tool) ? tools.orchestrates(step) : undefined;
  const projects = [...new Set(tools.list.map((t) => t.project.id))];
  const placeholders = [
    ...def.inputs.filter((i) => i.name).map((i) => `{inputs.${i.name}}`),
    ...before.map((b) => `{${b}.status}`),
  ];
  const condition = step.gate.condition;

  return (
    <aside
      aria-label={`Step ${step.id}`}
      className="flex flex-col gap-4 rounded-md border border-border bg-bg-subtle p-4"
    >
      <div className="flex flex-col gap-1.5">
        <Label htmlFor="step-name">Step name</Label>
        <Input
          id="step-name"
          value={name}
          className="font-mono"
          onChange={(e) => setName(e.target.value)}
          onBlur={() => {
            const to = name.trim();
            if (to && to !== step.id && !def.steps.some((s) => s.id === to)) onRename(to);
            else setName(step.id);
          }}
        />
      </div>
      <div className="flex flex-col gap-1.5">
        <Label htmlFor="step-tool">Tool</Label>
        <Select
          value={chosen ? `${step.projectId}/${step.toolId}` : ""}
          onValueChange={(v) => {
            const [projectId, toolId] = v.split("/");
            onChange({ projectId, toolId, inputs: {} });
            if (/^step(-\d+)?$/.test(step.id)) {
              onRename(nextStepId(others, toolId));
            }
          }}
        >
          <SelectTrigger id="step-tool" aria-label="Tool">
            <SelectValue placeholder="Choose a tool" />
          </SelectTrigger>
          <SelectContent>
            {projects.map((pid) => {
              const group = tools.list.filter((t) => t.project.id === pid);
              return (
                <SelectGroup key={pid}>
                  <SelectLabel>{group[0].project.name}</SelectLabel>
                  {group.map(({ project, tool }) => (
                    <SelectItem
                      key={tool.id}
                      value={`${project.id}/${tool.id}`}
                      disabled={tool.interactive}
                    >
                      {tool.name}
                      {tool.interactive ? " (asks questions)" : ""}
                    </SelectItem>
                  ))}
                </SelectGroup>
              );
            })}
          </SelectContent>
        </Select>
      </div>

      {others.length > 0 && (
        <fieldset className="flex flex-col gap-1.5">
          <legend className="mb-1.5 text-sm text-fg-muted">Comes after</legend>
          {others.map((o) => (
            <label key={o.id} className="flex items-center gap-2 font-mono text-[13px]">
              <Checkbox
                checked={step.after.includes(o.id)}
                onCheckedChange={(v) =>
                  onChange({
                    after:
                      v === true ? [...step.after, o.id] : step.after.filter((a) => a !== o.id),
                  })
                }
              />
              {o.id}
            </label>
          ))}
        </fieldset>
      )}

      {chosen && (
        <fieldset className="flex flex-col gap-2">
          <legend className="mb-1.5 text-sm text-fg-muted">Inputs</legend>
          {fields.map((p) => (
            <div key={p.name} className="flex flex-col gap-1">
              <Label htmlFor={`in-${p.name}`} className="text-xs">
                {p.label ?? p.name}
                {p.required && p.default == null ? " *" : ""}
              </Label>
              <Input
                id={`in-${p.name}`}
                value={step.inputs[p.name] ?? ""}
                placeholder={placeholders[0] ?? ""}
                className="font-mono"
                onChange={(e) => {
                  const inputs = { ...step.inputs };
                  if (e.target.value) inputs[p.name] = e.target.value;
                  else delete inputs[p.name];
                  onChange({ inputs });
                }}
              />
            </div>
          ))}
          {fields.length === 0 && <p className="text-xs text-fg-muted">It takes no inputs.</p>}
          <p className="text-xs text-fg-muted">
            Use {placeholders.slice(0, 3).join(", ") || "{inputs.name}"}, or an earlier step&apos;s
            report field such as <code className="font-mono">{"{triage.size}"}</code>.
          </p>
        </fieldset>
      )}

      {orchestrates && (
        <OrchestratorCaps
          orchestrates={orchestrates}
          step={step}
          onChange={(caps) => onChange({ caps })}
        />
      )}

      <fieldset className="flex flex-col gap-2">
        <legend className="mb-1.5 text-sm text-fg-muted">Gate</legend>
        {chosen?.tool.publishes ? (
          <p className="flex items-start gap-2 text-xs text-warning">
            <Lock className="mt-0.5 size-3.5 shrink-0" strokeWidth={1.5} />
            {chosen.tool.name} publishes, so it always waits for Continue on the pipeline run&apos;s
            page.
          </p>
        ) : (
          <label className="flex items-center gap-2 text-sm">
            <Checkbox
              checked={step.gate.manual}
              onCheckedChange={(v) => onChange({ gate: { ...step.gate, manual: v === true } })}
            />
            Wait for Continue
          </label>
        )}
        <label className="flex items-center gap-2 text-sm">
          <Checkbox
            checked={!!condition}
            disabled={before.length === 0}
            onCheckedChange={(v) =>
              onChange({
                gate: {
                  ...step.gate,
                  condition:
                    v === true ? { step: before[0], field: "", op: "is", value: "" } : null,
                },
              })
            }
          />
          Only when an earlier step&apos;s field matches
        </label>
        {chosen && canResume(chosen.tool) ? (
          <label className="flex items-start gap-2 text-sm">
            <Checkbox
              className="mt-0.5"
              checked={step.gate.review}
              onCheckedChange={(v) => onChange({ gate: { ...step.gate, review: v === true } })}
            />
            <span className="flex flex-col gap-0.5">
              Ask me to review what it did
              <span className="text-xs text-fg-muted">
                When it finishes, Approve lets the next steps go; Request changes resumes its
                session with your feedback.
              </span>
            </span>
          </label>
        ) : (
          step.gate.review && (
            <label className="flex items-center gap-2 text-sm text-error">
              <Checkbox
                checked
                onCheckedChange={() => onChange({ gate: { ...step.gate, review: false } })}
              />
              Review is only for runner agents
            </label>
          )
        )}
        {condition && (
          <div className="grid grid-cols-2 gap-2">
            <Select
              value={condition.step}
              onValueChange={(s) =>
                onChange({ gate: { ...step.gate, condition: { ...condition, step: s } } })
              }
            >
              <SelectTrigger aria-label="Condition step">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {before.map((b) => (
                  <SelectItem key={b} value={b}>
                    {b}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
            <Input
              aria-label="Condition field"
              placeholder="size"
              value={condition.field}
              className="font-mono"
              onChange={(e) =>
                onChange({
                  gate: { ...step.gate, condition: { ...condition, field: e.target.value } },
                })
              }
            />
            <Select
              value={condition.op}
              onValueChange={(op) =>
                onChange({
                  gate: { ...step.gate, condition: { ...condition, op: op as ConditionOp } },
                })
              }
            >
              <SelectTrigger aria-label="Condition">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {OPS.map((o) => (
                  <SelectItem key={o.value} value={o.value}>
                    {o.label}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
            <Input
              aria-label="Condition value"
              placeholder="S"
              value={condition.value}
              onChange={(e) =>
                onChange({
                  gate: { ...step.gate, condition: { ...condition, value: e.target.value } },
                })
              }
            />
          </div>
        )}
      </fieldset>

      {problems.length > 0 && (
        <ul className="flex flex-col gap-1 text-xs text-error">
          {problems.map((p) => (
            <li key={p}>{p.replace(/^steps\.[^.:]+[.:]\s?/, "")}</li>
          ))}
        </ul>
      )}
      {chosen && canResume(chosen.tool) && (
        <StepSubagents projectId={chosen.project.id} agentId={chosen.tool.id} />
      )}
      <Button
        size="sm"
        className="self-start"
        disabled={!onRunOnly}
        title={onRunOnly ? undefined : "Save the pipeline and fix its problems first."}
        onClick={onRunOnly}
      >
        Run this step only
      </Button>
      <Button variant="destructive-ghost" size="sm" className="self-start" onClick={onRemove}>
        Remove step
      </Button>
    </aside>
  );
}

const NONE = "__none__";

function RunPipelineDialog({
  open,
  onOpenChange,
  pipeline,
  stepOnly,
  onStarted,
}: {
  open: boolean;
  onOpenChange: (o: boolean) => void;
  pipeline: PipelineView;
  /** Run only this step, with its earlier steps' last outputs. */
  stepOnly?: { id: string; publishes: boolean };
  onStarted: (runId: string) => void;
}) {
  const [values, setValues] = useState<Record<string, string>>({});
  const [lanes, setLanes] = useState<string>("none");
  const projects = useProjects();
  const clients = useMemo(
    () => clientChoices(pipeline.def, projects.data ?? []),
    [pipeline.def, projects.data],
  );
  const set = (name: string, value: string) => setValues({ ...values, [name]: value });
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const start = async () => {
    setBusy(true);
    setError(null);
    try {
      const run = stepOnly
        ? await ipc.startPipelineStep(pipeline.id, stepOnly.id, values)
        : await ipc.startPipeline(pipeline.id, values, lanes === "none" ? null : lanes);
      onStarted(run.id);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>
            {stepOnly ? `Run ${stepOnly.id} only` : `Run ${pipeline.def.name}`}
          </DialogTitle>
        </DialogHeader>
        <DialogBody className="flex flex-col gap-3">
          {pipeline.def.inputs.map((i) => (
            <div key={i.name} className="flex flex-col gap-1.5">
              <Label htmlFor={`run-${i.name}`}>
                {i.label || i.name}
                {i.required ? " *" : ""}
              </Label>
              {clients[i.name]?.length && lanes !== i.name ? (
                <Select
                  value={values[i.name] || NONE}
                  onValueChange={(v) => set(i.name, v === NONE ? "" : v)}
                >
                  <SelectTrigger id={`run-${i.name}`}>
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
                  id={`run-${i.name}`}
                  value={values[i.name] ?? ""}
                  onChange={(e) => set(i.name, e.target.value)}
                />
              )}
            </div>
          ))}
          {stepOnly && (
            <p className="text-xs text-fg-muted">
              Earlier steps don&apos;t run: their fields come from their last successful runs in
              this pipeline.
            </p>
          )}
          {stepOnly?.publishes && (
            <p className="flex items-start gap-2 text-xs text-warning">
              <Lock className="mt-0.5 size-3.5 shrink-0" strokeWidth={1.5} />
              This step publishes. It still waits for Continue on the pipeline run&apos;s page.
            </p>
          )}
          {!stepOnly && pipeline.def.inputs.length > 0 && (
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="run-lanes">Lanes</Label>
              <Select
                value={lanes}
                onValueChange={(v) => {
                  // Leaving a client's lanes: its list of clients won't fit the dropdown.
                  if (clients[lanes]?.length) set(lanes, "");
                  setLanes(v);
                }}
              >
                <SelectTrigger id="run-lanes" aria-label="Lanes">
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
                  Separate the values with commas or spaces. Each lane runs on its own, with its own
                  gates.
                </p>
              )}
            </div>
          )}
          <p className="text-xs text-fg-muted">
            Each step is a normal run in history. Steps that publish wait for you on the pipeline
            run&apos;s page.
          </p>
          {error && <p className="text-sm text-error">{error}</p>}
        </DialogBody>
        <DialogFooter>
          <Button onClick={() => onOpenChange(false)}>Cancel</Button>
          <Button variant="primary" disabled={busy} onClick={() => void start()}>
            Start
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

/** A pipeline's past runs. */
export function PipelineRuns({ pipelineId }: { pipelineId: string | null }) {
  const runs = usePipelineRuns(pipelineId);
  if (!runs.data?.length) return null;
  return (
    <section aria-label="Pipeline runs" className="flex flex-col gap-2">
      <h2 className="text-sm font-medium">Runs</h2>
      <table className="w-full text-[13px]">
        <thead className="text-left text-xs text-fg-muted">
          <tr className="border-b border-border">
            <th className="py-2 font-normal">Status</th>
            {pipelineId == null && <th className="font-normal">Pipeline</th>}
            <th className="font-normal">Inputs</th>
            <th className="font-normal">Started</th>
          </tr>
        </thead>
        <tbody>
          {runs.data.map((r) => {
            const s = pipelineStatus(r.status);
            return (
              <tr key={r.id} className="border-b border-border hover:bg-bg-hover">
                <td className="py-2">
                  <Link to={`/pipelines/runs/${r.id}`} className="block">
                    <StatusDot status={s.status} label={s.label} />
                  </Link>
                </td>
                {pipelineId == null && <td>{r.def.name}</td>}
                <td className={cn("font-mono text-fg-muted")}>
                  {Object.values(r.inputs).join(" · ") || "–"}
                </td>
                <td className="text-fg-muted" title={r.createdAt}>
                  {formatRelative(r.createdAt)}
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </section>
  );
}
