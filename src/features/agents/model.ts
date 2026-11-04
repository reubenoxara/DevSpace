// What the Agent view draws at a moment `t` (milliseconds since the epoch):
// which agents are going, the latest model call each had made, the handoffs
// that had happened, and the graph's layout. Everything here is a pure
// function of the session and `t`, so the graph and the timeline draw the
// same state for the same playhead.
import type { AgentView, BreakdownView, CallView, SessionView } from "@/lib/ipc";

export const ms = (iso: string | null | undefined): number | null => (iso ? Date.parse(iso) : null);

/** The parts of a context, in the order the gauge stacks them. */
export const CONTEXT_PARTS = ["sys", "task", "data", "tool", "own"] as const;
export type ContextPart = (typeof CONTEXT_PARTS)[number];

export const PART_LABEL: Record<ContextPart, string> = {
  sys: "Instructions",
  task: "Task",
  data: "Handed back",
  tool: "Tool output",
  own: "Its own work",
};

/** The token colour of each part, as a Tailwind background. */
export const PART_BG: Record<ContextPart | "unattributed", string> = {
  sys: "bg-ctx-sys",
  task: "bg-ctx-task",
  data: "bg-ctx-data",
  tool: "bg-ctx-tool",
  own: "bg-ctx-own",
  unattributed: "bg-border-strong",
};

export const PART_HINT: Record<ContextPart, string> = {
  sys: "System prompt, skill, agent instructions and tools",
  task: "The ticket or brief it was given",
  data: "Results sub-agents handed back, and messages passed in",
  tool: "Raw tool output: reads, searches, test runs",
  own: "Its own text and tool calls",
};

/** The first and last moments the view can show. */
export function span(view: SessionView, live: boolean, now: number) {
  const first = [ms(view.summary.startedAt), ...view.agents.map((a) => ms(a.spawnedAt))].filter(
    (t): t is number => t !== null,
  );
  const start = first.length ? Math.min(...first) : now;
  const last = ms(view.summary.endedAt) ?? start;
  return { start, end: live ? Math.max(now, last) : last };
}

/** When an agent started: its spawn, or the session's start for the main agent. */
export function agentStart(a: AgentView, start: number): number {
  return ms(a.spawnedAt) ?? ms(a.calls[0]?.at) ?? ms(a.tools[0]?.startedAt) ?? start;
}

/**
 * When an agent was done, or `null` while it's going: when it handed its
 * result back; for the main agent, the session's end once it has its result;
 * otherwise its last line, once the session is over.
 */
export function agentEnd(a: AgentView, view: SessionView, live: boolean): number | null {
  const handed = ms(a.resultAt);
  if (handed !== null) return handed;
  if (a.index === 0) return view.summary.finished ? ms(view.summary.endedAt) : null;
  return live ? null : (ms(a.lastAt) ?? ms(view.summary.endedAt));
}

export type AgentState = "waiting" | "active" | "done" | "failed";

export function agentState(
  a: AgentView,
  view: SessionView,
  live: boolean,
  t: number,
  start: number,
): AgentState {
  if (t < agentStart(a, start)) return "waiting";
  const end = agentEnd(a, view, live);
  if (end === null || t < end) return "active";
  const failed =
    (a.index === 0 && view.summary.isError) || (a.outcome !== null && a.outcome !== "completed");
  return failed ? "failed" : "done";
}

/** The index of the agent's latest model call made by `t`, or -1. */
export function callIndexAt(a: AgentView, t: number): number {
  let found = -1;
  a.calls.forEach((c, i) => {
    const at = ms(c.at);
    if (at !== null && at <= t) found = i;
  });
  return found;
}

export function callAt(a: AgentView, t: number): CallView | null {
  const i = callIndexAt(a, t);
  return i < 0 ? null : a.calls[i];
}

/** The largest context the agent ever had. */
export function peakContext(a: AgentView): number {
  return a.calls.reduce((m, c) => Math.max(m, c.context), 0);
}

/** Context held ÷ tokens handed back: how much an agent compressed its work. */
export function compression(a: AgentView): number | null {
  if (!a.resultTokens) return null;
  const held = peakContext(a);
  return held ? held / a.resultTokens : null;
}

/**
 * A call's breakdown scaled to its exact context: estimated parts as they
 * are, plus what the estimate couldn't place; when the estimate is over, the
 * parts are scaled down so they add up to the real context.
 */
export function parts(call: CallView): { part: ContextPart | "unattributed"; tokens: number }[] {
  const b: BreakdownView | null = call.breakdown;
  if (!b) return [{ part: "unattributed", tokens: call.context }];
  const est = CONTEXT_PARTS.map((p) => ({ part: p, tokens: Math.max(0, b[p] ?? 0) }));
  const sum = est.reduce((s, p) => s + p.tokens, 0);
  const rest = call.context - sum;
  if (rest >= 0) return [...est, { part: "unattributed", tokens: rest }];
  const scale = sum ? call.context / sum : 0;
  return est.map((p) => ({ ...p, tokens: p.tokens * scale }));
}

/** The context window the gauges are drawn against. */
export function windowFor(view: SessionView): number {
  return view.summary.peakContext > 200_000 ? 1_000_000 : 200_000;
}

// ── The graph ───────────────────────────────────────────────────────────────

export type GraphMode = "aggregated" | "expanded";

/** A box on the graph: one agent, or (aggregated) every instance of a role under one parent. */
export type GraphNode = {
  key: string;
  parentKey: string | null;
  label: string;
  /** Under the label: the role when it's labelled by its task, else the instance count. */
  detail: string | null;
  members: AgentView[];
  depth: number;
  x: number;
  y: number;
};

export const NODE_W = 220;
export const NODE_H = 76;
export const COL_GAP = 120;
export const ROW_GAP = 28;

function label(a: AgentView): string {
  if (a.index === 0) return "Orchestrator";
  return a.description ?? a.role;
}

/**
 * Nodes for the graph, laid out left to right as a tree: columns by depth,
 * leaves in rows, each parent centred on its children. The layout depends
 * only on the agents, never on `t`, so nothing moves while scrubbing.
 */
export function layout(view: SessionView, mode: GraphMode): GraphNode[] {
  const keyOf = new Map<number, string>();
  const nodes = new Map<string, GraphNode>();
  for (const a of view.agents) {
    const parentKey = a.parent === null ? null : (keyOf.get(a.parent) ?? "0");
    const key = mode === "expanded" || a.index === 0 ? String(a.index) : `${parentKey}/${a.role}`;
    keyOf.set(a.index, key);
    const node = nodes.get(key);
    if (node) {
      node.members.push(a);
    } else {
      nodes.set(key, {
        key,
        parentKey,
        label: "",
        detail: null,
        members: [a],
        depth: a.depth,
        x: 0,
        y: 0,
      });
    }
  }
  for (const node of nodes.values()) {
    const first = node.members[0];
    if (node.members.length > 1) {
      node.label = first.role;
      node.detail = `×${node.members.length}`;
    } else {
      node.label = label(first);
      node.detail = first.index === 0 ? null : first.description ? first.role : null;
    }
  }

  const children = (key: string | null) => [...nodes.values()].filter((n) => n.parentKey === key);
  let row = 0;
  const place = (node: GraphNode): number => {
    node.x = node.depth * (NODE_W + COL_GAP);
    const kids = children(node.key);
    if (kids.length === 0) {
      node.y = row * (NODE_H + ROW_GAP);
      row++;
    } else {
      const ys = kids.map(place);
      node.y = (Math.min(...ys) + Math.max(...ys)) / 2;
    }
    return node.y;
  };
  // An agent whose spawning call isn't in the log is drawn as a root of its own.
  for (const root of children(null)) place(root);
  return [...nodes.values()];
}

/** A point along an edge's curve, from the parent's right side to the child's left. */
export function curve(from: GraphNode, to: GraphNode, offset: number) {
  const x1 = from.x + NODE_W;
  const y1 = from.y + NODE_H / 2 + offset;
  const x2 = to.x;
  const y2 = to.y + NODE_H / 2 + offset;
  const mid = (x1 + x2) / 2;
  const path = `M ${x1} ${y1} C ${mid} ${y1}, ${mid} ${y2}, ${x2} ${y2}`;
  const at = (p: number) => {
    const q = 1 - p;
    return {
      x: q ** 3 * x1 + 3 * q * q * p * mid + 3 * q * p * p * mid + p ** 3 * x2,
      y: q ** 3 * y1 + 3 * q * q * p * y1 + 3 * q * p * p * y2 + p ** 3 * y2,
    };
  };
  return { path, at };
}

/** A strand's width for the tokens it carried: by their square root. */
export function strandWidth(tokens: number): number {
  return Math.min(10, Math.max(1.5, Math.sqrt(tokens) / 8));
}

/** One handoff along an edge: a task down to a child or a result back up. */
export type Handoff = {
  agent: AgentView;
  direction: "task" | "result";
  at: number;
  tokens: number;
  text: string | null;
};

export function handoffs(members: AgentView[], start: number): Handoff[] {
  return members.flatMap((a) => {
    const list: Handoff[] = [
      {
        agent: a,
        direction: "task",
        at: agentStart(a, start),
        tokens: a.taskTokens,
        text: a.task,
      },
    ];
    const back = ms(a.resultAt);
    if (back !== null) {
      list.push({
        agent: a,
        direction: "result",
        at: back,
        tokens: a.resultTokens ?? 0,
        text: a.result,
      });
    }
    return list;
  });
}

// ── The timeline's zoom ─────────────────────────────────────────────────────

/** The narrowest stretch the timeline zooms to. */
export const MIN_SPAN = 2000;

export type Range = { from: number; to: number };

/** `r` kept inside the session and at least `MIN_SPAN` wide. */
export function clampRange(r: Range, start: number, end: number): Range {
  const full = Math.max(1, end - start);
  const span = Math.min(full, Math.max(MIN_SPAN, r.to - r.from));
  const from = Math.min(Math.max(r.from, start), end - span);
  return { from, to: from + span };
}
