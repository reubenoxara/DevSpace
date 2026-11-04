import type { MouseEvent } from "react";
import type { AgentView, SessionView } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { formatDuration } from "@/features/runs/format";
import { agentEnd, agentStart, ms } from "./model";
import type { Selection } from "./selection";

const LABEL_W = 200;

/**
 * One lane per agent across the session: its life as a band, its tool calls
 * as bars (refused in red), its model calls as ticks, and the moments it was
 * given its task and handed its result back. What hasn't happened by `t` is
 * faded; clicking a lane's empty space moves the playhead there.
 */
export function Timeline({
  view,
  live,
  t,
  start,
  end,
  selection,
  onSelect,
  onSeek,
}: {
  view: SessionView;
  live: boolean;
  t: number;
  start: number;
  end: number;
  selection: Selection | null;
  onSelect: (s: Selection) => void;
  onSeek: (t: number) => void;
}) {
  const length = Math.max(1, end - start);
  const pct = (at: number) => `${((Math.min(Math.max(at, start), end) - start) / length) * 100}%`;
  const seek = (e: MouseEvent<HTMLDivElement>) => {
    const box = e.currentTarget.getBoundingClientRect();
    onSeek(start + ((e.clientX - box.left) / box.width) * length);
  };

  return (
    <div className="flex flex-col" role="list" aria-label="Timeline">
      <div className="flex h-7 items-center border-b border-border text-xs text-fg-subtle">
        <div style={{ width: LABEL_W }} className="shrink-0 px-4">
          Agent
        </div>
        <div className="relative h-full flex-1">
          {[0, 0.25, 0.5, 0.75, 1].map((f) => (
            <span
              key={f}
              className="absolute top-1.5 font-mono"
              style={{
                left: `${f * 100}%`,
                transform: `translateX(${f === 0 ? "0" : f === 1 ? "-100%" : "-50%"})`,
              }}
            >
              {formatDuration(f * length)}
            </span>
          ))}
        </div>
        <div className="w-4 shrink-0" />
      </div>
      {view.agents.map((a) => (
        <Lane
          key={a.index}
          agent={a}
          view={view}
          live={live}
          t={t}
          start={start}
          pct={pct}
          selection={selection}
          onSelect={onSelect}
          onSeek={seek}
        />
      ))}
    </div>
  );
}

function Lane({
  agent: a,
  view,
  live,
  t,
  start,
  pct,
  selection,
  onSelect,
  onSeek,
}: {
  agent: AgentView;
  view: SessionView;
  live: boolean;
  t: number;
  start: number;
  pct: (at: number) => string;
  selection: Selection | null;
  onSelect: (s: Selection) => void;
  onSeek: (e: MouseEvent<HTMLDivElement>) => void;
}) {
  const from = agentStart(a, start);
  const to = agentEnd(a, view, live) ?? t;
  const handed = ms(a.resultAt);
  const selected = selection?.kind === "agent" && selection.index === a.index;
  const faded = (at: number) => (at > t ? "opacity-25" : "");
  const width = (a1: number, a2: number) => `max(2px, calc(${pct(a2)} - ${pct(a1)}))`;

  return (
    <div role="listitem" className="flex h-9 items-center border-b border-border/60">
      <button
        type="button"
        onClick={() => onSelect({ kind: "agent", index: a.index })}
        aria-pressed={selected}
        style={{ width: LABEL_W, paddingLeft: 16 + a.depth * 14 }}
        className={cn(
          "focus-ring flex h-full shrink-0 items-center truncate pr-3 text-left text-sm transition-colors hover:bg-bg-hover",
          selected ? "text-fg" : "text-fg-muted",
        )}
        title={a.description ?? a.role}
      >
        <span className="truncate">
          {a.index === 0 ? "Orchestrator" : (a.description ?? a.role)}
        </span>
      </button>
      <div className="relative h-full flex-1 cursor-crosshair" onClick={onSeek}>
        {/* Its life, from being spawned to handing back. */}
        <span
          className={cn("absolute top-3.5 h-2 rounded-sm bg-bg-hover", faded(from))}
          style={{ left: pct(from), width: width(from, Math.min(to, t)) }}
        />
        {a.tools.map((tool, n) => {
          const s = ms(tool.startedAt);
          if (s === null) return null;
          const e = ms(tool.endedAt) ?? (live ? t : s);
          const picked =
            selection?.kind === "tool" && selection.agent === a.index && selection.n === n;
          return (
            <button
              key={`t${n}`}
              type="button"
              aria-label={`${tool.name} ${tool.summary}`}
              title={`${tool.name}: ${tool.summary}`}
              onClick={(ev) => {
                ev.stopPropagation();
                onSelect({ kind: "tool", agent: a.index, n });
              }}
              className={cn(
                "absolute top-3 h-3 rounded-[2px]",
                tool.refused || tool.isError ? "bg-error" : "bg-fg-subtle hover:bg-fg-muted",
                picked && "ring-1 ring-fg",
                faded(s),
              )}
              style={{ left: pct(s), width: width(s, Math.min(e, Math.max(t, s))) }}
            />
          );
        })}
        {a.calls.map((call, n) => {
          const at = ms(call.at);
          if (at === null) return null;
          const picked =
            selection?.kind === "call" && selection.agent === a.index && selection.n === n;
          return (
            <button
              key={`c${n}`}
              type="button"
              aria-label={`Model call ${n + 1}`}
              onClick={(ev) => {
                ev.stopPropagation();
                onSelect({ kind: "call", agent: a.index, n });
              }}
              className={cn(
                "absolute top-1.5 h-6 w-[3px] -translate-x-1/2 rounded-full bg-accent",
                picked && "ring-1 ring-fg",
                faded(at),
              )}
              style={{ left: pct(at) }}
            />
          );
        })}
        {a.index !== 0 && (
          <span
            title="Given its task"
            className={cn(
              "absolute top-1 size-2 -translate-x-1/2 rounded-full bg-strand-task",
              faded(from),
            )}
            style={{ left: pct(from) }}
          />
        )}
        {handed !== null && (
          <span
            title="Handed its result back"
            className={cn(
              "absolute bottom-1 size-2 -translate-x-1/2 rounded-full bg-strand-result",
              faded(handed),
            )}
            style={{ left: pct(handed) }}
          />
        )}
        {/* The playhead. */}
        <span
          className="pointer-events-none absolute inset-y-0 w-px bg-fg"
          style={{ left: pct(t) }}
        />
      </div>
      <div className="w-4 shrink-0" />
    </div>
  );
}
