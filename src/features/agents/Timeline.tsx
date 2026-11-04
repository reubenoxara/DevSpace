import { useEffect, useRef, useState, type PointerEvent as ReactPointerEvent } from "react";
import { Maximize2, Minus, Plus } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Tooltip } from "@/components/ui/tooltip";
import type { AgentView, SessionView } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { formatDuration } from "@/features/runs/format";
import { agentEnd, agentStart, clampRange, MIN_SPAN, ms, type Range } from "./model";
import type { Selection } from "./selection";

const LABEL_W = 200;
/** How far a drag must go before it's a zoom rather than a click. */
const DRAG_PX = 4;
/** An offset into the session for the axis: tenths of a second when zoomed in close. */
function formatOffset(offset: number, span: number): string {
  return span < 20_000 ? `${(offset / 1000).toFixed(1)}s` : formatDuration(offset);
}

/**
 * One lane per agent across the session: its model calls as short ticks
 * along the top, and below them its life as a band with its tool calls as
 * bars on it (refused or failed in red), and the moments it was given its
 * task and handed its result back. What hasn't happened by `t` is faded.
 *
 * Clicking a lane moves the playhead there. Dragging across the lanes zooms
 * into that stretch; ⌘-scroll or a pinch zooms around the pointer, and
 * scrolling sideways moves along while zoomed in.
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
  const [zoom, setZoom] = useState<Range | null>(null);
  const [brush, setBrush] = useState<Range | null>(null);
  const win = zoom ? clampRange(zoom, start, end) : { from: start, to: Math.max(end, start + 1) };
  const span = win.to - win.from;
  const zoomed = zoom !== null && span < end - start;
  const pct = (at: number) => `${((at - win.from) / span) * 100}%`;

  const zoomTo = (r: Range) => {
    const next = clampRange(r, start, end);
    setZoom(next.to - next.from >= end - start ? null : next);
  };
  const zoomBy = (factor: number, center = (win.from + win.to) / 2) =>
    zoomTo({
      from: center - (center - win.from) * factor,
      to: center + (win.to - center) * factor,
    });

  // Wheel and pinch need a listener that can stop the page scrolling or
  // zooming, which React's passive wheel handler can't.
  const root = useRef<HTMLDivElement>(null);
  const latest = useRef({ win, zoomed, zoomTo });
  useEffect(() => {
    latest.current = { win, zoomed, zoomTo };
  });
  useEffect(() => {
    const el = root.current;
    if (!el) return;
    const onWheel = (e: WheelEvent) => {
      const track = el.querySelector<HTMLElement>("[data-track]");
      if (!track) return;
      const box = track.getBoundingClientRect();
      const { win, zoomed, zoomTo } = latest.current;
      const span = win.to - win.from;
      if (e.ctrlKey || e.metaKey) {
        e.preventDefault();
        const f = Math.min(Math.max((e.clientX - box.left) / box.width, 0), 1);
        const center = win.from + f * span;
        const factor = Math.exp(e.deltaY * 0.01);
        zoomTo({
          from: center - (center - win.from) * factor,
          to: center + (win.to - center) * factor,
        });
      } else if (zoomed && Math.abs(e.deltaX) > Math.abs(e.deltaY)) {
        e.preventDefault();
        const shift = (e.deltaX / box.width) * span;
        zoomTo({ from: win.from + shift, to: win.to + shift });
      }
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    return () => el.removeEventListener("wheel", onWheel);
  }, []);

  // A press on a lane: a click seeks, a drag zooms into the stretch it covers.
  const press = useRef<{ x: number; at: number } | null>(null);
  const timeAt = (e: ReactPointerEvent<HTMLDivElement>) => {
    const box = e.currentTarget.getBoundingClientRect();
    return win.from + ((e.clientX - box.left) / box.width) * span;
  };
  const track = {
    onPointerDown: (e: ReactPointerEvent<HTMLDivElement>) => {
      if (e.button !== 0 || (e.target as HTMLElement).closest("button")) return;
      e.currentTarget.setPointerCapture?.(e.pointerId);
      press.current = { x: e.clientX, at: timeAt(e) };
    },
    onPointerMove: (e: ReactPointerEvent<HTMLDivElement>) => {
      const p = press.current;
      if (!p || Math.abs(e.clientX - p.x) < DRAG_PX) return;
      const at = timeAt(e);
      setBrush({ from: Math.min(p.at, at), to: Math.max(p.at, at) });
    },
    onPointerUp: (e: ReactPointerEvent<HTMLDivElement>) => {
      const p = press.current;
      press.current = null;
      if (!p) return;
      if (brush) zoomTo(brush);
      else onSeek(timeAt(e));
      setBrush(null);
    },
    onPointerCancel: () => {
      press.current = null;
      setBrush(null);
    },
  };

  return (
    <div ref={root} className="flex flex-col">
      <div className="flex h-10 items-center justify-between gap-4 border-b border-border px-4">
        <p className="truncate text-xs text-fg-subtle">
          {zoomed
            ? `Showing ${formatOffset(win.from - start, span)}–${formatOffset(win.to - start, span)} of ${formatDuration(end - start)}. Scroll sideways to move along.`
            : "Drag across the lanes to zoom in, or ⌘-scroll or pinch."}
        </p>
        <div className="flex shrink-0 items-center gap-1">
          <Tooltip content="Zoom out">
            <Button
              variant="ghost"
              size="icon-sm"
              aria-label="Zoom out"
              disabled={!zoomed}
              onClick={() => zoomBy(2)}
            >
              <Minus strokeWidth={1.5} />
            </Button>
          </Tooltip>
          <Tooltip content="Zoom in">
            <Button
              variant="ghost"
              size="icon-sm"
              aria-label="Zoom in"
              disabled={span <= MIN_SPAN}
              onClick={() => zoomBy(0.5, t >= win.from && t <= win.to ? t : undefined)}
            >
              <Plus strokeWidth={1.5} />
            </Button>
          </Tooltip>
          <Button variant="ghost" size="sm" disabled={!zoomed} onClick={() => setZoom(null)}>
            <Maximize2 strokeWidth={1.5} />
            Fit
          </Button>
        </div>
      </div>
      <div className="flex flex-col" role="list" aria-label="Timeline">
        <div className="flex h-7 items-center border-b border-border text-xs text-fg-subtle">
          <div style={{ width: LABEL_W }} className="shrink-0 px-4">
            Agent
          </div>
          <div className="relative h-full flex-1">
            {[0, 0.25, 0.5, 0.75, 1].map((f) => (
              <span
                key={f}
                className="absolute top-1.5 font-mono whitespace-nowrap"
                style={{
                  left: `${f * 100}%`,
                  transform: `translateX(${f === 0 ? "0" : f === 1 ? "-100%" : "-50%"})`,
                }}
              >
                {formatOffset(win.from - start + f * span, span)}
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
            brush={brush}
            selection={selection}
            onSelect={onSelect}
            track={track}
          />
        ))}
      </div>
    </div>
  );
}

type TrackHandlers = {
  onPointerDown: (e: ReactPointerEvent<HTMLDivElement>) => void;
  onPointerMove: (e: ReactPointerEvent<HTMLDivElement>) => void;
  onPointerUp: (e: ReactPointerEvent<HTMLDivElement>) => void;
  onPointerCancel: () => void;
};

function Lane({
  agent: a,
  view,
  live,
  t,
  start,
  pct,
  brush,
  selection,
  onSelect,
  track,
}: {
  agent: AgentView;
  view: SessionView;
  live: boolean;
  t: number;
  start: number;
  pct: (at: number) => string;
  brush: Range | null;
  selection: Selection | null;
  onSelect: (s: Selection) => void;
  track: TrackHandlers;
}) {
  const from = agentStart(a, start);
  const to = agentEnd(a, view, live) ?? t;
  const handed = ms(a.resultAt);
  const selected = selection?.kind === "agent" && selection.index === a.index;
  const faded = (at: number) => (at > t ? "opacity-25" : "");
  const width = (a1: number, a2: number) => `max(2px, calc(${pct(a2)} - ${pct(a1)}))`;
  // One label per lane for the tool call under the pointer, rather than a
  // tooltip per bar: a long session has hundreds of them.
  const [hovered, setHovered] = useState<number | null>(null);
  const hover = hovered === null ? null : a.tools[hovered];

  return (
    <div role="listitem" className="flex h-11 items-center border-b border-border/60">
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
      <div
        data-track
        className="relative h-full flex-1 cursor-crosshair touch-none select-none"
        {...track}
      >
        {/* Marks outside the zoomed stretch are clipped, not squeezed in. */}
        <div className="absolute inset-0 overflow-hidden">
          {/* Its life, from being spawned to handing back. */}
          <span
            className={cn("absolute top-[22px] h-1 rounded-full bg-border", faded(from))}
            style={{ left: pct(from), width: width(from, Math.min(to, t)) }}
          />
          {a.tools.map((tool, n) => {
            const s = ms(tool.startedAt);
            if (s === null) return null;
            const e = ms(tool.endedAt) ?? (live ? t : s);
            const picked =
              selection?.kind === "tool" && selection.agent === a.index && selection.n === n;
            const show = () => setHovered(n);
            const hide = () => setHovered((h) => (h === n ? null : h));
            return (
              <button
                key={`t${n}`}
                type="button"
                aria-label={`${tool.name} ${tool.summary}`}
                onClick={(ev) => {
                  ev.stopPropagation();
                  onSelect({ kind: "tool", agent: a.index, n });
                }}
                onMouseEnter={show}
                onMouseLeave={hide}
                onFocus={show}
                onBlur={hide}
                className={cn(
                  "absolute top-4 h-4 rounded-[2px] transition-colors",
                  tool.refused || tool.isError
                    ? "bg-error hover:bg-error/80"
                    : "bg-fg-muted hover:bg-fg",
                  picked && "ring-2 ring-accent ring-inset",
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
                title={`Model call ${n + 1}`}
                className={cn(
                  "absolute top-1 h-2 w-[3px] -translate-x-1/2 rounded-full bg-accent",
                  picked && "ring-2 ring-fg",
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
                "absolute top-5 size-2 -translate-x-1/2 rounded-full bg-strand-task ring-2 ring-bg",
                faded(from),
              )}
              style={{ left: pct(from) }}
            />
          )}
          {handed !== null && (
            <span
              title="Handed its result back"
              className={cn(
                "absolute top-5 size-2 -translate-x-1/2 rounded-full bg-strand-result ring-2 ring-bg",
                faded(handed),
              )}
              style={{ left: pct(handed) }}
            />
          )}
          {brush && (
            <span
              aria-hidden
              className="pointer-events-none absolute inset-y-0 border-x border-accent bg-accent/15"
              style={{ left: pct(brush.from), width: width(brush.from, brush.to) }}
            />
          )}
          {/* The playhead. */}
          <span
            className="pointer-events-none absolute inset-y-0 w-px bg-fg"
            style={{ left: pct(t) }}
          />
        </div>
        {hover && <ToolLabel tool={hover} live={live} pct={pct} />}
      </div>
      <div className="w-4 shrink-0" />
    </div>
  );
}

/** What the hovered tool call was: its tool, how long it took, and what it ran on. */
function ToolLabel({
  tool,
  live,
  pct,
}: {
  tool: AgentView["tools"][number];
  live: boolean;
  pct: (at: number) => string;
}) {
  const s = ms(tool.startedAt);
  if (s === null) return null;
  const e = ms(tool.endedAt);
  const took = e === null ? (live ? "still going" : "no result") : formatDuration(e - s);
  const outcome = tool.refused ? " · refused" : tool.isError ? " · failed" : "";
  const at = Math.min(Math.max(parseFloat(pct(s)), 0), 100);
  const shift = at < 15 ? "0" : at > 85 ? "-100%" : "-50%";
  return (
    <span
      role="tooltip"
      className="pointer-events-none absolute top-9 z-20 flex max-w-80 flex-col rounded-sm bg-fg px-2 py-1 text-xs font-medium whitespace-nowrap text-bg shadow-popover"
      style={{ left: `${at}%`, transform: `translateX(${shift})` }}
    >
      <span>
        {tool.name} · {took}
        {outcome}
      </span>
      {tool.summary && <span className="truncate font-mono font-normal">{tool.summary}</span>}
    </span>
  );
}
