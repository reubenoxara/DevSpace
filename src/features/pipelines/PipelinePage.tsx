import { useMemo, useState } from "react";
import { Link, useNavigate, useParams } from "react-router";
import { Lock, Plus, Repeat, Trash2 } from "lucide-react";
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
  type ForEachBox,
  type PipelineDef,
  type PipelineStep,
  type PipelineView,
  type Project,
  type Tool,
} from "@/lib/ipc";
import { useProjects } from "@/lib/queries";
import { cn } from "@/lib/utils";
import { ClientScopeField } from "@/features/client-scope/ClientScope";
import { PipelineCanvas } from "./PipelineCanvas";
import {
  addBox,
  boxesOf,
  canResume,
  clientChoices,
  inputHints,
  onlyChoices,
  moveStep,
  nextStepId,
  pipelineStatus,
  problemsFor,
  removeBox,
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
  return useMemo(() => {
    const list: { project: Project; tool: Tool }[] = [];
    for (const project of projects.data ?? []) {
      if (project.errors.length || !project.manifest) continue;
      for (const tool of project.manifest.tools) list.push({ project, tool });
    }
    const find = (s: PipelineStep) =>
      list.find((t) => t.project.id === s.projectId && t.tool.id === s.toolId);
    return { list, find, loaded: !projects.isPending };
  }, [projects.data, projects.isPending]);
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
  const boxes = boxesOf(def);
  const step = def.steps.find((s) => s.id === selected) ?? null;
  const box = boxes.find((b) => b.id === selected) ?? null;
  const taken = [...def.steps, ...boxes];

  const setStep = (id: string, patch: Partial<PipelineStep>) =>
    setDef((d) => ({ ...d, steps: d.steps.map((s) => (s.id === id ? { ...s, ...patch } : s)) }));
  const setBox = (id: string, patch: Partial<ForEachBox>) =>
    setDef((d) => ({
      ...d,
      forEach: boxesOf(d).map((b) => (b.id === id ? { ...b, ...patch } : b)),
    }));

  // A new step goes after the one picked, in its box; with a box picked, into it.
  const addStep = () => {
    const id = nextStepId(taken, "step");
    const into = box?.id ?? step?.in ?? null;
    const after = box ? [] : selected ? [selected] : [];
    setDef((d) => ({
      ...d,
      steps: [
        ...d.steps,
        {
          id,
          projectId: "",
          toolId: "",
          after,
          inputs: {},
          gate: { manual: false, review: false, condition: null },
          ...(into ? { in: into } : {}),
        },
      ],
    }));
    setSelected(id);
  };
  // A new box goes after the step or box picked, when it's outside a box.
  const addForEach = () => {
    const after = selected && !step?.in ? [selected] : [];
    const added = addBox(def, after);
    setDef(added.def);
    setSelected(added.id);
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

        <div className="max-w-[640px]">
          <ClientScopeField
            value={def.for}
            onChange={(scope) => setDef({ ...def, for: scope ?? undefined })}
            what="pipeline"
          />
        </div>

        <PipelineInputs def={def} onChange={setDef} />

        <section aria-label="Steps" className="flex flex-col gap-3">
          <div className="flex items-center justify-between">
            <h2 className="text-sm font-medium">Steps</h2>
            <div className="flex items-center gap-2">
              <Button size="sm" variant="ghost" onClick={addForEach}>
                <Repeat className="size-4" strokeWidth={1.5} />
                Add for each
              </Button>
              <Button size="sm" onClick={addStep}>
                <Plus className="size-4" strokeWidth={1.5} />
                {box ? "Add step to box" : "Add step"}
              </Button>
            </div>
          </div>
          <div className="grid grid-cols-[minmax(0,1fr)_340px] gap-4">
            <PipelineCanvas
              steps={def.steps}
              boxes={boxes}
              toolName={(s) => tools.find(s)?.tool.name ?? (s.toolId || "Choose a tool")}
              publishes={(s) => !!tools.find(s)?.tool.publishes}
              selected={selected}
              onSelect={setSelected}
              problems={(id) => (dirty ? 0 : problemsFor(problems, id).length)}
              onWire={(from, to) => {
                const source = def.steps.find((s) => s.id === from);
                const step = def.steps.find((s) => s.id === to);
                const target = step ?? boxes.find((b) => b.id === to);
                // Never a loop: nothing comes after what comes after it.
                if (!target || target.after.includes(from)) return;
                if (stepsBefore(def, from).includes(to)) return;
                // Only within one box, or between things outside boxes.
                if ((source?.in ?? null) !== (step?.in ?? null)) return;
                if (step) setStep(to, { after: [...step.after, from] });
                else setBox(to, { after: [...target.after, from] });
                setSelected(to);
              }}
            />
            {box ? (
              <BoxInspector
                key={box.id}
                def={def}
                box={box}
                problems={dirty ? [] : problemsFor(problems, box.id)}
                onChange={(patch) => setBox(box.id, patch)}
                onRename={(to) => {
                  setDef((d) => renameStep(d, box.id, to));
                  setSelected(to);
                }}
                onRemove={() => {
                  setDef((d) => removeBox(d, box.id));
                  setSelected(null);
                }}
              />
            ) : step ? (
              <StepInspector
                key={step.id}
                def={def}
                step={step}
                tools={tools}
                problems={dirty ? [] : problemsFor(problems, step.id)}
                onChange={(patch) => setStep(step.id, patch)}
                onMove={(into) => setDef((d) => moveStep(d, step.id, into))}
                onRename={(to) => {
                  setDef((d) => renameStep(d, step.id, to));
                  setSelected(to);
                }}
                onRemove={() => {
                  setDef((d) => removeStep(d, step.id));
                  setSelected(null);
                }}
                onRunOnly={
                  dirty || problems.length > 0 || step.in
                    ? undefined
                    : () => setRunningStep(step.id)
                }
              />
            ) : (
              <p className="text-sm text-fg-muted">Pick a step or a box to edit it.</p>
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
  onMove,
  onRename,
  onRemove,
  onRunOnly,
}: {
  def: PipelineDef;
  step: PipelineStep;
  tools: ReturnType<typeof useStepTools>;
  problems: string[];
  onChange: (patch: Partial<PipelineStep>) => void;
  /** Puts it in a for-each box, or takes it out (`null`). */
  onMove: (box: string | null) => void;
  onRename: (to: string) => void;
  onRemove: () => void;
  /** Runs this step alone; missing while it can't (unsaved, or problems). */
  onRunOnly?: () => void;
}) {
  // The inspector is keyed by the step's id, so a rename starts it afresh.
  const [name, setName] = useState(step.id);
  const chosen = tools.find(step);
  const boxes = boxesOf(def);
  const before = stepsBefore(def, step.id);
  // It comes after steps in its own box, or outside boxes after steps and boxes outside.
  const others = [
    ...def.steps.filter((s) => s.id !== step.id && (s.in ?? null) === (step.in ?? null)),
    ...(step.in ? [] : boxes),
  ];
  const fields = chosen ? [...chosen.tool.params, ...chosen.tool.env] : [];
  const projects = [...new Set(tools.list.map((t) => t.project.id))];
  const isBox = (id: string) => boxes.some((b) => b.id === id);
  const placeholders = [
    ...(step.in ? [`{${step.in}.item}`] : []),
    ...def.inputs.filter((i) => i.name).map((i) => `{inputs.${i.name}}`),
    ...before.map((b) => (isBox(b) ? `{${b}.count}` : `{${b}.status}`)),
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
            if (to && to !== step.id && !def.steps.some((s) => s.id === to) && !isBox(to)) {
              onRename(to);
            } else setName(step.id);
          }}
        />
      </div>
      {boxes.length > 0 && (
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="step-box">In box</Label>
          <Select value={step.in ?? NONE} onValueChange={(v) => onMove(v === NONE ? null : v)}>
            <SelectTrigger id="step-box" aria-label="In box">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value={NONE}>Not in a box</SelectItem>
              {boxes.map((b) => (
                <SelectItem key={b.id} value={b.id}>
                  <span className="font-mono">{b.id}</span>
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
          {step.in && (
            <p className="text-xs text-fg-muted">
              Runs once for each item; <code className="font-mono">{`{${step.in}.item}`}</code> is
              the item.
            </p>
          )}
        </div>
      )}
      <div className="flex flex-col gap-1.5">
        <Label htmlFor="step-tool">Tool</Label>
        <Select
          value={chosen ? `${step.projectId}/${step.toolId}` : ""}
          onValueChange={(v) => {
            const [projectId, toolId] = v.split("/");
            onChange({ projectId, toolId, inputs: {} });
            if (/^step(-\d+)?$/.test(step.id)) {
              onRename(nextStepId([...def.steps, ...boxes].filter((s) => s.id !== step.id), toolId));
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
            report field such as <code className="font-mono">{"{triage.size}"}</code>. A box after
            it gives count, succeeded, failed, skipped and items, and{" "}
            <code className="font-mono">{"{folder.agents}"}</code> is a project&apos;s folder.
          </p>
        </fieldset>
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
        title={
          onRunOnly
            ? undefined
            : step.in
              ? "A step in a box runs only for the box's items."
              : "Save the pipeline and fix its problems first."
        }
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

/** A for-each box: its list, how its items run, and what it comes after. */
function BoxInspector({
  def,
  box,
  problems,
  onChange,
  onRename,
  onRemove,
}: {
  def: PipelineDef;
  box: ForEachBox;
  problems: string[];
  onChange: (patch: Partial<ForEachBox>) => void;
  onRename: (to: string) => void;
  onRemove: () => void;
}) {
  // Keyed by the box's id, so a rename starts it afresh.
  const [name, setName] = useState(box.id);
  const boxes = boxesOf(def);
  const others = [...def.steps.filter((s) => !s.in), ...boxes.filter((b) => b.id !== box.id)];
  const inside = def.steps.filter((s) => s.in === box.id);
  return (
    <aside
      aria-label={`Box ${box.id}`}
      className="flex flex-col gap-4 rounded-md border border-border bg-bg-subtle p-4"
    >
      <div className="flex flex-col gap-1.5">
        <Label htmlFor="box-name">Box name</Label>
        <Input
          id="box-name"
          value={name}
          className="font-mono"
          onChange={(e) => setName(e.target.value)}
          onBlur={() => {
            const to = name.trim();
            const taken = [...def.steps, ...boxes].some((s) => s.id === to);
            if (to && to !== box.id && !taken) onRename(to);
            else setName(box.id);
          }}
        />
      </div>
      <div className="flex flex-col gap-1.5">
        <Label htmlFor="box-items">For each of</Label>
        <Input
          id="box-items"
          value={box.items}
          placeholder="{find.prs}"
          className="font-mono"
          onChange={(e) => onChange({ items: e.target.value })}
        />
        <p className="text-xs text-fg-muted">
          An earlier step&apos;s report field or an input, split at commas, spaces and new lines.
          Inside the box, <code className="font-mono">{`{${box.id}.item}`}</code> is the item.
        </p>
      </div>
      {others.length > 0 && (
        <fieldset className="flex flex-col gap-1.5">
          <legend className="mb-1.5 text-sm text-fg-muted">Comes after</legend>
          {others.map((o) => (
            <label key={o.id} className="flex items-center gap-2 font-mono text-[13px]">
              <Checkbox
                checked={box.after.includes(o.id)}
                onCheckedChange={(v) =>
                  onChange({
                    after: v === true ? [...box.after, o.id] : box.after.filter((a) => a !== o.id),
                  })
                }
              />
              {o.id}
            </label>
          ))}
        </fieldset>
      )}
      <fieldset className="flex flex-col gap-2">
        <legend className="mb-1.5 text-sm text-fg-muted">Items</legend>
        <label className="flex items-start gap-2 text-sm">
          <Checkbox
            className="mt-0.5"
            checked={box.oneAtATime}
            onCheckedChange={(v) =>
              onChange({ oneAtATime: v === true, ...(v === true ? {} : { carryOn: false }) })
            }
          />
          <span className="flex flex-col gap-0.5">
            One at a time
            <span className="text-xs text-fg-muted">
              The next item starts once the last is done, for work on the same files. Otherwise
              they all start at once, within your limits on agent runs.
            </span>
          </span>
        </label>
        {box.oneAtATime && (
          <label className="flex items-center gap-2 text-sm">
            <Checkbox
              checked={box.carryOn}
              onCheckedChange={(v) => onChange({ carryOn: v === true })}
            />
            Carry on after an item fails
          </label>
        )}
        <div className="flex items-center gap-2">
          <Label htmlFor="box-max" className="text-sm">
            At most
          </Label>
          <Input
            id="box-max"
            type="number"
            min={1}
            max={20}
            value={box.max}
            className="w-20 font-mono"
            onChange={(e) => onChange({ max: Number(e.target.value) || 1 })}
          />
          <span className="text-sm text-fg-muted">items</span>
        </div>
      </fieldset>
      <p className="text-xs text-fg-muted">
        {inside.length
          ? `Runs ${inside.map((s) => s.id).join(", ")} for each item. Steps after the box wait for every item.`
          : "Add a step to the box to run it for each item."}
      </p>
      {problems.length > 0 && (
        <ul className="flex flex-col gap-1 text-xs text-error">
          {problems.map((p) => (
            <li key={p}>{p.replace(/^forEach\.[^.:]+[.:]\s?/, "")}</li>
          ))}
        </ul>
      )}
      <Button variant="destructive-ghost" size="sm" className="self-start" onClick={onRemove}>
        Remove box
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
  const [typed, setTyped] = useState<Record<string, string>>({});
  const [lanes, setLanes] = useState<string>("none");
  const projects = useProjects();
  const clients = useMemo(
    () => clientChoices(pipeline.def, projects.data ?? []),
    [pipeline.def, projects.data],
  );
  const hints = useMemo(
    () => inputHints(pipeline.def, projects.data ?? []),
    [pipeline.def, projects.data],
  );
  // A client input with one repo to choose starts on it.
  const values = useMemo(() => ({ ...onlyChoices(clients), ...typed }), [clients, typed]);
  const set = (name: string, value: string) => setTyped({ ...typed, [name]: value });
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
          {!stepOnly && pipeline.def.description && (
            <p className="text-xs text-fg-muted">{pipeline.def.description}</p>
          )}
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
              ) : hints[i.name]?.options.length && lanes !== i.name ? (
                <Select
                  value={values[i.name] || NONE}
                  onValueChange={(v) => set(i.name, v === NONE ? "" : v)}
                >
                  <SelectTrigger id={`run-${i.name}`}>
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem value={NONE} disabled={i.required}>
                      {i.required
                        ? "Choose…"
                        : hints[i.name].fallback
                          ? `Default (${hints[i.name].fallback})`
                          : "None"}
                    </SelectItem>
                    {hints[i.name].options.map((o) => (
                      <SelectItem key={o} value={o}>
                        {o}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              ) : (
                <Input
                  id={`run-${i.name}`}
                  value={values[i.name] ?? ""}
                  placeholder={
                    hints[i.name]?.fallback ?? hints[i.name]?.placeholder ?? undefined
                  }
                  onChange={(e) => set(i.name, e.target.value)}
                />
              )}
              {hints[i.name]?.description && (
                <p className="text-xs text-fg-muted">{hints[i.name].description}</p>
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
