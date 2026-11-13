import type { Status } from "@/components/ui/status-dot";
import type {
  ForEachBox,
  PipelineDef,
  PipelineStatus,
  PipelineStep,
  Project,
  StepStatus,
} from "@/lib/ipc";
import { isScoped, scopeAllows, scopedProject } from "@/features/client-scope/scope";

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

/** Where something sits on the canvas. */
export type Rect = { x: number; y: number; w: number; h: number };

/** A curve from the right of one box to the left of another. */
export function linkPath(a: Rect | PlacedStep, b: Rect | PlacedStep): string {
  const aw = "w" in a ? a.w : BOX_W;
  const ah = "h" in a ? a.h : BOX_H;
  const bh = "h" in b ? b.h : BOX_H;
  const x1 = a.x + aw;
  const y1 = a.y + ah / 2;
  const x2 = b.x;
  const y2 = b.y + bh / 2;
  const mid = (x1 + x2) / 2;
  return `M ${x1} ${y1} C ${mid} ${y1}, ${mid} ${y2}, ${x2} ${y2}`;
}

/** Room around a for-each box's steps: its header above them, padding round. */
export const FRAME_PAD = 16;
export const FRAME_HEAD = 40;

export type PlacedBox = Rect & { box: ForEachBox };

/** A pipeline's boxes. Older files have none. */
export function boxesOf(def: { forEach?: ForEachBox[] }): ForEachBox[] {
  return def.forEach ?? [];
}

/**
 * The canvas: steps outside boxes and for-each boxes in columns by how many
 * come before them (as `layoutSteps`), each box a frame holding its own steps
 * laid out the same way. Copies of a box's steps (a run's) aren't drawn.
 */
export function layoutCanvas(
  steps: PipelineStep[],
  boxes: ForEachBox[],
): { steps: PlacedStep[]; boxes: PlacedBox[]; width: number; height: number } {
  const shown = steps.filter((s) => !s.copy);
  const outer = shown.filter((s) => !s.in);
  type N = { id: string; after: string[]; w: number; h: number; box?: ForEachBox };
  const inner = new Map(
    boxes.map((b) => [b.id, layoutSteps(shown.filter((s) => s.in === b.id))] as const),
  );
  const nodes: N[] = [
    ...outer.map((s) => ({ id: s.id, after: s.after, w: BOX_W, h: BOX_H })),
    ...boxes.map((b) => {
      const l = inner.get(b.id)!;
      return {
        id: b.id,
        after: b.after,
        w: Math.max(BOX_W, l.width) + FRAME_PAD * 2,
        h: l.height + FRAME_HEAD + FRAME_PAD,
        box: b,
      };
    }),
  ];
  const ids = new Set(nodes.map((n) => n.id));
  const depth = new Map<string, number>();
  const depthOf = (id: string, seen: Set<string>): number => {
    const known = depth.get(id);
    if (known !== undefined) return known;
    if (seen.has(id)) return 0;
    seen.add(id);
    const n = nodes.find((x) => x.id === id);
    const d = Math.max(
      0,
      ...(n?.after ?? []).filter((a) => ids.has(a)).map((a) => depthOf(a, seen) + 1),
    );
    depth.set(id, d);
    return d;
  };
  const columns: N[][] = [];
  for (const n of nodes) (columns[depthOf(n.id, new Set())] ??= []).push(n);
  const placedSteps: PlacedStep[] = [];
  const placedBoxes: PlacedBox[] = [];
  let x = 0;
  let height = 0;
  for (const col of columns) {
    if (!col) continue;
    let y = 0;
    for (const n of col) {
      if (n.box) {
        placedBoxes.push({ box: n.box, x, y, w: n.w, h: n.h });
        for (const p of inner.get(n.id)!.placed) {
          placedSteps.push({ step: p.step, x: x + FRAME_PAD + p.x, y: y + FRAME_HEAD + p.y });
        }
      } else {
        const step = outer.find((s) => s.id === n.id)!;
        placedSteps.push({ step, x, y });
      }
      y += n.h + GAP_Y;
    }
    height = Math.max(height, y - GAP_Y);
    x += Math.max(...col.map((n) => n.w)) + GAP_X;
  }
  return {
    steps: placedSteps,
    boxes: placedBoxes,
    width: Math.max(BOX_W, x - GAP_X),
    height: Math.max(BOX_H, height),
  };
}

/** The next free step id from a tool's id: `triage`, `triage-2`… */
export function nextStepId(steps: { id: string }[], base: string): string {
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

/** Renames a step or a for-each box and every reference to it. */
export function renameStep(def: PipelineDef, from: string, to: string): PipelineDef {
  const swap = (text: string) => text.split(`{${from}.`).join(`{${to}.`);
  const boxes = boxesOf(def);
  return {
    ...def,
    ...(boxes.length
      ? {
          forEach: boxes.map((b) => ({
            ...b,
            id: b.id === from ? to : b.id,
            after: b.after.map((a) => (a === from ? to : a)),
            items: swap(b.items),
          })),
        }
      : {}),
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
      ...(s.in === from ? { in: to } : {}),
    })),
  };
}

/** Removes a step and what pointed at it. */
export function removeStep(def: PipelineDef, id: string): PipelineDef {
  const boxes = boxesOf(def);
  return {
    ...def,
    ...(boxes.length
      ? { forEach: boxes.map((b) => ({ ...b, after: b.after.filter((a) => a !== id) })) }
      : {}),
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

/** A new for-each box, after `after` when given. */
export function addBox(def: PipelineDef, after: string[]): { def: PipelineDef; id: string } {
  const id = nextStepId([...def.steps, ...boxesOf(def)], "for-each");
  const box: ForEachBox = { id, after, items: "", oneAtATime: false, carryOn: false, max: 20 };
  return { def: { ...def, forEach: [...boxesOf(def), box] }, id };
}

/**
 * Removes a for-each box. Its steps stay, outside any box, still after each
 * other; what came after the box now comes after nothing in its place.
 */
export function removeBox(def: PipelineDef, id: string): PipelineDef {
  const rest = boxesOf(def)
    .filter((b) => b.id !== id)
    .map((b) => ({ ...b, after: b.after.filter((a) => a !== id) }));
  return {
    ...def,
    forEach: rest,
    steps: def.steps.map((s) => {
      const after = s.after.filter((a) => a !== id);
      return s.in === id ? { ...outOfBox(s), after } : { ...s, after };
    }),
  };
}

/** A step with no box. */
function outOfBox(s: PipelineStep): PipelineStep {
  const out = { ...s };
  delete out.in;
  return out;
}

/** Puts a step in a box, or takes it out (`null`): what it came after no longer fits, so it's cleared. */
export function moveStep(def: PipelineDef, id: string, box: string | null): PipelineDef {
  return {
    ...def,
    steps: def.steps.map((s) => {
      if (s.id === id) {
        return box ? { ...s, in: box, after: [] } : { ...outOfBox(s), after: [] };
      }
      // Steps that came after it across the box's edge no longer can.
      return s.after.includes(id) && (s.in ?? null) !== box
        ? { ...s, after: s.after.filter((a) => a !== id) }
        : s;
    }),
    ...(boxesOf(def).length
      ? {
          forEach: boxesOf(def).map((b) =>
            box ? { ...b, after: b.after.filter((a) => a !== id) } : b,
          ),
        }
      : {}),
  };
}

/** What a step or box waits for directly. */
function afterOf(def: PipelineDef, id: string): string[] {
  return (
    def.steps.find((s) => s.id === id)?.after ?? boxesOf(def).find((b) => b.id === id)?.after ?? []
  );
}

/**
 * Every step or box `id` waits for, directly or not, in the pipeline's order.
 * Inside a box, that's the box's own steps it comes after and everything the
 * box comes after.
 */
export function stepsBefore(def: PipelineDef, id: string): string[] {
  const out = new Set<string>();
  const box = def.steps.find((s) => s.id === id)?.in;
  const todo = [...afterOf(def, id), ...(box ? afterOf(def, box) : [])];
  while (todo.length) {
    const next = todo.pop()!;
    if (out.has(next)) continue;
    out.add(next);
    todo.push(...afterOf(def, next));
  }
  return [...def.steps.map((s) => s.id), ...boxesOf(def).map((b) => b.id)].filter((s) =>
    out.has(s),
  );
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
};

/** Whether a step's tool is a runner agent, whose session can be resumed with changes. */
export function canResume(tool: { env: { name: string }[] }): boolean {
  return tool.env.some((p) => p.name === "DEVSPACE_RESUME_SESSION");
}

export function stepStatus(s: StepStatus) {
  return STEP_STATUS[s];
}

/**
 * The clients each pipeline input can be, for inputs that are the whole value
 * of a step's client param (`"client": "{inputs.client}"`): the clients every
 * such step's project has, matched ignoring case. Inputs used no other way
 * aren't listed; steps whose project or tool isn't found don't narrow it.
 * A step's tool and the pipeline marked `for` some clients narrow it to those.
 */
export function clientChoices(def: PipelineDef, projects: Project[]): Record<string, string[]> {
  const choices: Record<string, string[]> = {};
  for (const step of def.steps) {
    const found = projects.find((p) => p.id === step.projectId);
    const tool = found?.manifest?.tools.find((t) => t.id === step.toolId);
    if (!found || !tool) continue;
    // Only the repos both the step's tool and the pipeline are for.
    const narrowed = scopedProject(found, tool);
    const project = isScoped(def.for)
      ? {
          ...narrowed,
          clients: narrowed.clientOptions
            .filter((o) => scopeAllows(def.for, o.name, o.group ?? null))
            .map((o) => o.name),
        }
      : narrowed;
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

/** What the start form says about an input, from the step param it's the whole value of. */
export interface InputHint {
  /** The param's description. */
  description: string | null;
  /** Its options, for a choice. */
  options: string[];
  /** What it is when left empty. */
  fallback: string | null;
  placeholder: string | null;
}

/**
 * A hint for each pipeline input that is the whole value of a step's param
 * (`"in_cover": "{inputs.cover}"`), from the first such param that isn't a
 * client: what it's for, its choices and what leaving it empty gives. So a
 * pipeline's start form explains its inputs as the tool's Run form does.
 */
export function inputHints(def: PipelineDef, projects: Project[]): Record<string, InputHint> {
  const hints: Record<string, InputHint> = {};
  for (const step of def.steps) {
    const found = projects.find((p) => p.id === step.projectId);
    const tool = found?.manifest?.tools.find((t) => t.id === step.toolId);
    if (!tool) continue;
    for (const param of [...tool.params, ...tool.env]) {
      if (param.type === "client") continue;
      const name = /^\{inputs\.([a-z0-9_]+)\}$/.exec(step.inputs[param.name]?.trim() ?? "")?.[1];
      if (!name || hints[name]) continue;
      const fallback = Array.isArray(param.default) ? null : (param.default ?? null);
      hints[name] = {
        description: param.description ?? null,
        options:
          param.type === "enum"
            ? (param.options ?? []).map((o) => (typeof o === "string" ? o : o.value))
            : [],
        fallback: fallback === null || fallback === "" ? null : String(fallback),
        placeholder: param.placeholder ?? null,
      };
    }
  }
  return hints;
}

/** The inputs with just one client to choose, set to it: the start form's starting values. */
export function onlyChoices(choices: Record<string, string[]>): Record<string, string> {
  return Object.fromEntries(
    Object.entries(choices).flatMap(([name, list]) => (list.length === 1 ? [[name, list[0]]] : [])),
  );
}

/** The problems that belong to one step or for-each box. */
export function problemsFor(problems: string[], stepId: string): string[] {
  return problems.filter((p) =>
    ["steps", "forEach"].some(
      (k) => p.startsWith(`${k}.${stepId}:`) || p.startsWith(`${k}.${stepId}.`),
    ),
  );
}

/**
 * How each item of a running box is getting on: its value, its copies of
 * the box's steps in order, and how the item went (`null` while it's going).
 */
export function boxItems(
  steps: PipelineStep[],
  states: Record<string, { status: StepStatus } | undefined>,
  box: string,
): {
  item: number;
  value: string;
  copies: { id: string; of: string; status: StepStatus }[];
  outcome: StepStatus | null;
}[] {
  const items = new Map<number, { value: string; copies: { id: string; of: string; status: StepStatus }[] }>();
  for (const s of steps) {
    if (!s.copy || s.in !== box) continue;
    const entry = items.get(s.copy.item) ?? { value: s.copy.value, copies: [] };
    entry.copies.push({ id: s.id, of: s.copy.of, status: states[s.id]?.status ?? "pending" });
    items.set(s.copy.item, entry);
  }
  const active: StepStatus[] = ["pending", "waiting", "running", "review", "revise"];
  return [...items.entries()]
    .sort(([a], [b]) => a - b)
    .map(([item, { value, copies }]) => {
      const statuses = copies.map((c) => c.status);
      const outcome: StepStatus | null = statuses.some((x) => active.includes(x))
        ? null
        : statuses.includes("failed")
          ? "failed"
          : statuses.some((x) => x === "skipped" || x === "notRun")
            ? "skipped"
            : "succeeded";
      return { item, value, copies, outcome };
    });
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
