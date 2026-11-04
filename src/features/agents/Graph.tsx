import { useMemo, useSyncExternalStore } from "react";
import type { SessionView } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { ContextGauge } from "./ContextGauge";
import { formatTokens } from "./format";
import {
  agentState,
  callAt,
  curve,
  handoffs,
  layout,
  NODE_H,
  NODE_W,
  strandWidth,
  windowFor,
  type AgentState,
  type GraphMode,
  type GraphNode,
} from "./model";
import type { Selection } from "./selection";

/** How long a packet takes to travel an edge, as a share of the session. */
const PACKET_SHARE = 1 / 40;

function subscribeReducedMotion(onChange: () => void) {
  const query = window.matchMedia?.("(prefers-reduced-motion: reduce)");
  query?.addEventListener("change", onChange);
  return () => query?.removeEventListener("change", onChange);
}

function useReducedMotion() {
  return useSyncExternalStore(
    subscribeReducedMotion,
    () => window.matchMedia?.("(prefers-reduced-motion: reduce)").matches ?? false,
    () => false,
  );
}

/**
 * The agents as a left-to-right tree at moment `t`: one box per agent (or
 * per role), and per parent–child pair two strands, tasks down in one colour
 * and results up in another, as wide as the tokens they carried.
 */
export function Graph({
  view,
  mode,
  live,
  t,
  start,
  end,
  selection,
  onSelect,
}: {
  view: SessionView;
  mode: GraphMode;
  live: boolean;
  t: number;
  start: number;
  end: number;
  selection: Selection | null;
  onSelect: (s: Selection) => void;
}) {
  const nodes = useMemo(() => layout(view, mode), [view, mode]);
  const byKey = useMemo(() => new Map(nodes.map((n) => [n.key, n])), [nodes]);
  const reduced = useReducedMotion();
  const contextWindow = windowFor(view);
  const packetMs = Math.max(1000, (end - start) * PACKET_SHARE);
  const width = Math.max(...nodes.map((n) => n.x + NODE_W)) + 2;
  const height = Math.max(...nodes.map((n) => n.y + NODE_H)) + 2;

  return (
    <div className="overflow-auto p-6">
      <div className="relative" style={{ width, height }}>
        <svg width={width} height={height} className="absolute inset-0" aria-hidden>
          {nodes.map((node) => {
            const parent = node.parentKey === null ? undefined : byKey.get(node.parentKey);
            if (!parent) return null;
            return (
              <Edge
                key={node.key}
                parent={parent}
                child={node}
                t={t}
                start={start}
                packetMs={packetMs}
                packets={!reduced}
                selected={selection?.kind === "edge" && selection.key === node.key}
              />
            );
          })}
        </svg>
        {nodes.map((node) => (
          <Node
            key={node.key}
            node={node}
            view={view}
            live={live}
            t={t}
            start={start}
            window={contextWindow}
            selected={
              (selection?.kind === "node" && selection.key === node.key) ||
              (selection?.kind === "agent" &&
                node.members.length === 1 &&
                node.members[0].index === selection.index)
            }
            onSelect={() =>
              onSelect(
                node.members.length === 1
                  ? { kind: "agent", index: node.members[0].index }
                  : { kind: "node", key: node.key },
              )
            }
          />
        ))}
        {/* Edges are picked by a strip over their middle, above the SVG. */}
        {nodes.map((node) => {
          const parent = node.parentKey === null ? undefined : byKey.get(node.parentKey);
          if (!parent) return null;
          const mid = curve(parent, node, 0).at(0.5);
          return (
            <button
              key={`edge-${node.key}`}
              type="button"
              aria-label={`Handoffs to ${node.label}`}
              onClick={() => onSelect({ kind: "edge", key: node.key })}
              className="focus-ring absolute size-5 -translate-x-1/2 -translate-y-1/2 rounded-full"
              style={{ left: mid.x, top: mid.y }}
            />
          );
        })}
      </div>
    </div>
  );
}

const STATE_DOT: Record<AgentState, string> = {
  waiting: "border border-dashed border-fg-subtle",
  active: "bg-accent animate-pulse",
  done: "bg-success",
  failed: "bg-error",
};

function Node({
  node,
  view,
  live,
  t,
  start,
  window,
  selected,
  onSelect,
}: {
  node: GraphNode;
  view: SessionView;
  live: boolean;
  t: number;
  start: number;
  window: number;
  selected: boolean;
  onSelect: () => void;
}) {
  const states = node.members.map((a) => agentState(a, view, live, t, start));
  const active = states.filter((s) => s === "active").length;
  const spawned = states.filter((s) => s !== "waiting").length;
  const failed = states.filter((s) => s === "failed").length;
  const state: AgentState =
    active > 0 ? "active" : spawned === 0 ? "waiting" : failed > 0 ? "failed" : "done";
  const n = node.members.length;
  const status =
    state === "waiting"
      ? "Not spawned yet"
      : n === 1
        ? { active: "Active", done: "Done", failed: "Failed", waiting: "" }[state]
        : active > 0
          ? `${active}/${n} active`
          : spawned < n
            ? `${spawned}/${n} spawned`
            : `${n} done`;
  // The busiest instance's context at t.
  const calls = node.members.map((a) => callAt(a, t));
  const busiest = calls.reduce(
    (best, c) => (c && (!best || c.context > best.context) ? c : best),
    null as (typeof calls)[number],
  );

  return (
    <button
      type="button"
      onClick={onSelect}
      aria-pressed={selected}
      className={cn(
        "focus-ring absolute flex flex-col gap-1.5 rounded-md border bg-bg-subtle px-3 py-2 text-left transition-colors hover:bg-bg-hover",
        state === "waiting" ? "border-dashed border-border opacity-60" : "border-border",
        selected && "border-fg",
      )}
      style={{ left: node.x, top: node.y, width: NODE_W, height: NODE_H }}
    >
      <span className="flex w-full items-center gap-2">
        <span className={cn("size-2 shrink-0 rounded-full", STATE_DOT[state])} aria-hidden />
        <span className="truncate text-sm font-medium" title={node.label}>
          {node.label}
        </span>
        {node.detail && (
          <span className="ml-auto shrink-0 font-mono text-xs text-fg-subtle">{node.detail}</span>
        )}
      </span>
      <span className="flex w-full items-center justify-between text-xs text-fg-muted">
        <span>{status}</span>
        <span className="font-mono">
          {busiest ? `${formatTokens(busiest.context)} / ${formatTokens(window)}` : "—"}
        </span>
      </span>
      <ContextGauge call={busiest} window={window} />
    </button>
  );
}

function Edge({
  parent,
  child,
  t,
  start,
  packetMs,
  packets,
  selected,
}: {
  parent: GraphNode;
  child: GraphNode;
  t: number;
  start: number;
  packetMs: number;
  packets: boolean;
  selected: boolean;
}) {
  const list = handoffs(child.members, start).filter((h) => h.at <= t);
  const down = list.filter((h) => h.direction === "task");
  const up = list.filter((h) => h.direction === "result");
  const total = (hs: typeof list) => hs.reduce((s, h) => s + h.tokens, 0);
  const task = curve(parent, child, -3);
  const result = curve(parent, child, 3);
  const travelling = packets ? list.filter((h) => t - h.at < packetMs) : [];

  return (
    <g opacity={selected ? 1 : 0.85}>
      {/* The edge's outline, drawn before anything was handed over. */}
      <path
        d={curve(parent, child, 0).path}
        fill="none"
        stroke="var(--border)"
        strokeWidth={1}
        strokeDasharray={list.length ? undefined : "4 4"}
      />
      {down.length > 0 && (
        <path
          d={task.path}
          fill="none"
          stroke="var(--strand-task)"
          strokeWidth={strandWidth(total(down))}
          strokeLinecap="round"
        />
      )}
      {up.length > 0 && (
        <path
          d={result.path}
          fill="none"
          stroke="var(--strand-result)"
          strokeWidth={strandWidth(total(up))}
          strokeLinecap="round"
        />
      )}
      {travelling.map((h) => {
        const p = (t - h.at) / packetMs;
        // Tasks travel down to the child; results back up to the parent.
        const point = h.direction === "task" ? task.at(p) : result.at(1 - p);
        return (
          <circle
            key={`${h.agent.index}-${h.direction}`}
            cx={point.x}
            cy={point.y}
            r={Math.min(9, 3 + Math.sqrt(h.tokens) / 12)}
            fill={h.direction === "task" ? "var(--strand-task)" : "var(--strand-result)"}
            stroke="var(--bg)"
            strokeWidth={1.5}
          />
        );
      })}
    </g>
  );
}
