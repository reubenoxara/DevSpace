import type { Status } from "@/components/ui/status-dot";
import type {
  Orchestrates,
  PipelineDef,
  PipelineStatus,
  PipelineStep,
  Project,
  StepCaps,
  StepStatus,
} from "@/lib/ipc";

export const BOX_W = 200;
export const BOX_H = 64;
const GAP_X = 72;
const GAP_Y = 24;

export type PlacedStep = { step: PipelineStep; x: number; y: number };

/**
 * Steps in columns by how many steps come before them, so a step is always
 * right of the steps it waits for, and steps that run together share a column.
 */
export function layoutSteps(steps: PipelineStep[]): {
  placed: PlacedStep[];
  width: number;
  height: number;
} {
  const depth = new Map<string, number>();
  const ids = new Set(steps.map((s) => s.id));
  const depthOf = (id: string, seen: Set<string>): number => {
    const known = depth.get(id);
    if (known !== undefined) return known;
    if (seen.has(id)) return 0; // a cycle: validation reports it
    seen.add(id);
    const step = steps.find((s) => s.id === id);
    const d = Math.max(
      0,
      ...(step?.after ?? []).filter((a) => ids.has(a)).map((a) => depthOf(a, seen) + 1),
    );
    depth.set(id, d);
    return d;
  };
  const columns: PipelineStep[][] = [];
  for (const s of steps) {
    const d = depthOf(s.id, new Set());
    (columns[d] ??= []).push(s);
  }
  const placed: PlacedStep[] = [];
  columns.forEach((col, c) =>
    (col ?? []).forEach((step, r) =>
      placed.push({ step, x: c * (BOX_W + GAP_X), y: r * (BOX_H + GAP_Y) }),
    ),
  );
  const rows = Math.max(1, ...columns.map((c) => c?.length ?? 0));
  return {
    placed,
    width: Math.max(1, columns.length) * (BOX_W + GAP_X) - GAP_X,
    height: rows * (BOX_H + GAP_Y) - GAP_Y,
  };
}

/** A curve from the right of one box to the left of another. */
export function linkPath(a: PlacedStep, b: PlacedStep): string {
  const x1 = a.x + BOX_W;
  const y1 = a.y + BOX_H / 2;
  const x2 = b.x;
  const y2 = b.y + BOX_H / 2;
  const mid = (x1 + x2) / 2;
  return `M ${x1} ${y1} C ${mid} ${y1}, ${mid} ${y2}, ${x2} ${y2}`;
}

/** The next free step id from a tool's id: `triage`, `triage-2`… */
export function nextStepId(steps: PipelineStep[], base: string): string {
  const clean =
    base
      .toLowerCase()
      .replace(/[^a-z0-9-]+/g, "-")
      .replace(/^[^a-z]+/, "")
      .replace(/-+$/, "")
      .slice(0, 36) || "step";
  if (!steps.some((s) => s.id === clean)) return clean;
  let n = 2;
  while (steps.some((s) => s.id === `${clean}-${n}`)) n += 1;
  return `${clean}-${n}`;
}

/** Renames a step and every reference to it. */
export function renameStep(def: PipelineDef, from: string, to: string): PipelineDef {
  const swap = (text: string) => text.split(`{${from}.`).join(`{${to}.`);
  return {
    ...def,
    steps: def.steps.map((s) => ({
      ...s,
      id: s.id === from ? to : s.id,
      after: s.after.map((a) => (a === from ? to : a)),
      inputs: Object.fromEntries(Object.entries(s.inputs).map(([k, v]) => [k, swap(v)])),
      gate: {
        ...s.gate,
        condition:
          s.gate.condition?.step === from ? { ...s.gate.condition, step: to } : s.gate.condition,
      },
    })),
  };
}

/** Removes a step and what pointed at it. */
export function removeStep(def: PipelineDef, id: string): PipelineDef {
  return {
    ...def,
    steps: def.steps
      .filter((s) => s.id !== id)
      .map((s) => ({
        ...s,
        after: s.after.filter((a) => a !== id),
        gate: {
          ...s.gate,
          condition: s.gate.condition?.step === id ? null : s.gate.condition,
        },
      })),
  };
}

/** Every step `id` waits for, directly or not. */
export function stepsBefore(steps: PipelineStep[], id: string): string[] {
  const out = new Set<string>();
  const todo = [...(steps.find((s) => s.id === id)?.after ?? [])];
  while (todo.length) {
    const next = todo.pop()!;
    if (out.has(next)) continue;
    out.add(next);
    todo.push(...(steps.find((s) => s.id === next)?.after ?? []));
  }
  return steps.map((s) => s.id).filter((s) => out.has(s));
}

const STEP_STATUS: Record<StepStatus, { status: Status; label: string }> = {
  pending: { status: "idle", label: "Pending" },
  waiting: { status: "queued", label: "Waiting for you" },
  running: { status: "running", label: "Running" },
  succeeded: { status: "succeeded", label: "Succeeded" },
  failed: { status: "failed", label: "Failed" },
  skipped: { status: "cancelled", label: "Skipped" },
  notRun: { status: "cancelled", label: "Not run" },
  review: { status: "queued", label: "Waiting for your review" },
  revise: { status: "running", label: "Making changes" },
  asking: { status: "queued", label: "Waiting for you" },
};

/** Whether a step's tool is a runner agent, whose session can be resumed with changes. */
export function canResume(tool: { env: { name: string }[] }): boolean {
  return tool.env.some((p) => p.name === "DEVSPACE_RESUME_SESSION");
}

/** Whether a tool is an orchestrator: a runner agent with `orchestrates`. */
export function isOrchestrator(tool: { env: { name: string }[] }): boolean {
  return tool.env.some((p) => p.name === "DEVSPACE_ORCHESTRATION");
}

/** An orchestrator step's caps: its agent's, lowered by the step's. */
export function stepCaps(o: Orchestrates, caps?: StepCaps | null) {
  return {
    runs: Math.min(o.maxSpawns, caps?.maxSpawns ?? Infinity),
    spend: Math.min(o.maxCostUsd ?? 5, caps?.maxCostUsd ?? Infinity),
  };
}

/** What an orchestrator step may ask for, and its caps, in a sentence. */
export function orchestratorSummary(o: Orchestrates, caps?: StepCaps | null): string {
  const c = stepCaps(o, caps);
  const tools = o.tools.join(", ") || "nothing";
  return `May ask for ${tools}; at most ${c.runs} runs and $${c.spend.toFixed(2)} before it waits for you.`;
}

export function stepStatus(s: StepStatus) {
  return STEP_STATUS[s];
}

/**
 * The clients each pipeline input can be, for inputs that are the whole value
 * of a step's client param (`"client": "{inputs.client}"`): the clients every
 * such step's project has, matched ignoring case. Inputs used no other way
 * aren't listed; steps whose project or tool isn't found don't narrow it.
 */
export function clientChoices(def: PipelineDef, projects: Project[]): Record<string, string[]> {
  const choices: Record<string, string[]> = {};
  for (const step of def.steps) {
    const project = projects.find((p) => p.id === step.projectId);
    const tool = project?.manifest?.tools.find((t) => t.id === step.toolId);
    if (!project || !tool) continue;
    for (const param of [...tool.params, ...tool.env]) {
      if (param.type !== "client") continue;
      const name = /^\{inputs\.([a-z0-9_]+)\}$/.exec(step.inputs[param.name]?.trim() ?? "")?.[1];
      if (!name) continue;
      const known = choices[name];
      choices[name] = known
        ? known.filter((c) => project.clients.some((x) => x.toLowerCase() === c.toLowerCase()))
        : [...project.clients];
    }
  }
  return choices;
}

/** The problems that belong to one step. */
export function problemsFor(problems: string[], stepId: string): string[] {
  return problems.filter(
    (p) => p.startsWith(`steps.${stepId}:`) || p.startsWith(`steps.${stepId}.`),
  );
}

const PIPELINE_STATUS: Record<PipelineStatus, { status: Status; label: string }> = {
  running: { status: "running", label: "Running" },
  waiting: { status: "queued", label: "Waiting for you" },
  finished: { status: "succeeded", label: "Finished" },
  failed: { status: "failed", label: "Failed" },
  stopped: { status: "stopped", label: "Stopped" },
};

export function pipelineStatus(s: PipelineStatus) {
  return PIPELINE_STATUS[s];
}
