import { useMemo, useRef, useState, type PointerEvent } from "react";
import { GitFork, Hand, ListOrdered, Lock, Repeat, TriangleAlert, UserCheck } from "lucide-react";
import { StatusDot } from "@/components/ui/status-dot";
import type { ForEachBox, PipelineStep, StepStatus } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { BOX_H, BOX_W, FRAME_HEAD, layoutCanvas, linkPath, stepStatus, type Rect } from "./model";

const NO_BOXES: ForEachBox[] = [];

/**
 * A pipeline's steps left to right: each step is right of the steps it
 * waits for, so steps in one column run together. A for-each box is a frame
 * holding the steps it runs for each item. Shared by the editor and a
 * pipeline run's page (which adds each step's and box's status).
 */
export function PipelineCanvas({
  steps,
  boxes = NO_BOXES,
  toolName,
  publishes,
  selected,
  onSelect,
  statuses,
  problems,
  onWire,
}: {
  steps: PipelineStep[];
  boxes?: ForEachBox[];
  toolName: (step: PipelineStep) => string;
  publishes: (step: PipelineStep) => boolean;
  selected?: string | null;
  onSelect?: (id: string) => void;
  statuses?: Record<string, StepStatus>;
  problems?: (id: string) => number;
  /** Drag from a step's (or box's) port onto another to make it come after the first. */
  onWire?: (from: string, to: string) => void;
}) {
  const layout = useMemo(() => layoutCanvas(steps, boxes), [steps, boxes]);
  // Every step and box has a port to drag from.
  const ports = useMemo(
    () => [
      ...layout.steps.map((p) => ({ id: p.step.id, x: p.x, y: p.y, w: BOX_W, h: BOX_H })),
      ...layout.boxes.map((b) => ({ id: b.box.id, x: b.x, y: b.y, w: b.w, h: b.h })),
    ],
    [layout],
  );
  const byId = new Map<string, Rect>([
    ...layout.steps.map((p) => [p.step.id, { x: p.x, y: p.y, w: BOX_W, h: BOX_H }] as const),
    ...layout.boxes.map((b) => [b.box.id, b] as const),
  ]);
  const area = useRef<HTMLDivElement>(null);
  const [drag, setDrag] = useState<{ from: string; x: number; y: number } | null>(null);
  const point = (e: PointerEvent) => {
    const r = area.current?.getBoundingClientRect();
    return { x: e.clientX - (r?.left ?? 0), y: e.clientY - (r?.top ?? 0) };
  };
  // A step under the pointer, else the box it's over.
  const stepAt = (x: number, y: number) =>
    layout.steps.find((p) => x >= p.x && x <= p.x + BOX_W && y >= p.y && y <= p.y + BOX_H)?.step
      .id ??
    layout.boxes.find((b) => x >= b.x && x <= b.x + b.w && y >= b.y && y <= b.y + b.h)?.box.id;
  const dragFrom = drag ? byId.get(drag.from) : undefined;
  if (!steps.length && !boxes.length) {
    return (
      <div className="flex h-40 items-center justify-center rounded-md border border-dashed border-border text-sm text-fg-muted">
        Add a step to start the pipeline.
      </div>
    );
  }
  return (
    <div className="overflow-auto rounded-md border border-border bg-bg p-6">
      <div
        ref={area}
        role="group"
        aria-label="Pipeline canvas"
        className="relative"
        style={{ width: layout.width, height: layout.height }}
        onPointerMove={(e) => drag && setDrag({ ...drag, ...point(e) })}
        onPointerUp={(e) => {
          if (!drag) return;
          const { x, y } = point(e);
          const to = stepAt(x, y);
          if (to && to !== drag.from) onWire?.(drag.from, to);
          setDrag(null);
        }}
        onPointerLeave={() => setDrag(null)}
      >
        <svg width={layout.width} height={layout.height} className="absolute inset-0" aria-hidden>
          {[
            ...layout.steps.map((p) => ({ id: p.step.id, after: p.step.after })),
            ...layout.boxes.map((b) => ({ id: b.box.id, after: b.box.after })),
          ].flatMap((n) =>
            n.after.map((a) => {
              const from = byId.get(a);
              const to = byId.get(n.id);
              if (!from || !to) return null;
              return (
                <path
                  key={`${a}-${n.id}`}
                  d={linkPath(from, to)}
                  fill="none"
                  stroke="var(--border-strong)"
                  strokeWidth={1}
                />
              );
            }),
          )}
          {drag && dragFrom && (
            <path
              d={`M ${dragFrom.x + dragFrom.w} ${dragFrom.y + dragFrom.h / 2} L ${drag.x} ${drag.y}`}
              fill="none"
              stroke="var(--accent)"
              strokeWidth={1.5}
              strokeDasharray="4 3"
            />
          )}
        </svg>
        {layout.boxes.map(({ box, x, y, w, h }) => {
          const status = statuses?.[box.id];
          const issues = problems?.(box.id) ?? 0;
          return (
            <div
              key={box.id}
              role="group"
              aria-label={`For each box ${box.id}`}
              className={cn(
                "absolute rounded-lg border border-dashed border-border-strong bg-bg-subtle/40",
                selected === box.id && "border-fg",
                issues > 0 && "border-error/60",
              )}
              style={{ left: x, top: y, width: w, height: h }}
            >
              <button
                type="button"
                onClick={() => onSelect?.(box.id)}
                aria-pressed={selected === box.id}
                aria-label={`Box ${box.id}: for each of ${box.items || "…"}${status ? ` (${stepStatus(status).label})` : ""}`}
                className="focus-ring flex w-full items-center gap-1.5 rounded-t-lg px-3 text-left text-xs text-fg-muted hover:text-fg"
                style={{ height: FRAME_HEAD - 8 }}
              >
                <Repeat className="size-3.5 shrink-0" strokeWidth={1.5} aria-hidden />
                <span className="truncate">
                  For each of{" "}
                  <span className="font-mono text-fg">{box.items || "…"}</span>
                </span>
                <span className="ml-auto flex shrink-0 items-center gap-1">
                  {box.oneAtATime && (
                    <ListOrdered
                      className="size-3.5"
                      strokeWidth={1.5}
                      aria-label="One at a time"
                    />
                  )}
                  {issues > 0 && (
                    <TriangleAlert
                      className="size-3.5 text-error"
                      strokeWidth={1.5}
                      aria-label={`${issues} problem${issues === 1 ? "" : "s"}`}
                    />
                  )}
                  {status && (
                    <StatusDot
                      status={stepStatus(status).status}
                      label={stepStatus(status).label}
                    />
                  )}
                </span>
              </button>
              {!layout.steps.some((p) => p.step.in === box.id) && (
                <p className="px-3 text-xs text-fg-subtle">
                  Add a step to the box, or move one in from its inspector.
                </p>
              )}
            </div>
          );
        })}
        {layout.steps.map(({ step, x, y }) => {
          const status = statuses?.[step.id];
          const locked = publishes(step);
          const gated = locked || step.gate.manual;
          const issues = problems?.(step.id) ?? 0;
          return (
            <button
              key={step.id}
              type="button"
              onClick={() => onSelect?.(step.id)}
              aria-pressed={selected === step.id}
              aria-label={`Step ${step.id}: ${toolName(step)}${status ? ` (${stepStatus(status).label})` : ""}`}
              className={cn(
                "focus-ring absolute flex flex-col justify-center gap-1 rounded-md border border-border bg-bg-subtle px-3 text-left transition-colors hover:bg-bg-hover",
                selected === step.id && "border-fg",
                issues > 0 && "border-error/60",
                status === "waiting" && "border-warning/60",
              )}
              style={{ left: x, top: y, width: BOX_W, height: BOX_H }}
            >
              <span className="flex items-center gap-1.5">
                <span className="truncate font-mono text-[13px]">{step.id}</span>
                <span className="ml-auto flex shrink-0 items-center gap-1 text-fg-muted">
                  {step.gate.review && (
                    <UserCheck
                      className="size-3.5"
                      strokeWidth={1.5}
                      aria-label="Waits for your review"
                    />
                  )}
                  {step.gate.condition && (
                    <GitFork className="size-3.5" strokeWidth={1.5} aria-label="Has a condition" />
                  )}
                  {gated &&
                    (locked ? (
                      <Lock
                        className="size-3.5 text-warning"
                        strokeWidth={1.5}
                        aria-label="Publishes: always waits for Continue"
                      />
                    ) : (
                      <Hand
                        className="size-3.5"
                        strokeWidth={1.5}
                        aria-label="Waits for Continue"
                      />
                    ))}
                  {issues > 0 && (
                    <TriangleAlert
                      className="size-3.5 text-error"
                      strokeWidth={1.5}
                      aria-label={`${issues} problem${issues === 1 ? "" : "s"}`}
                    />
                  )}
                </span>
              </span>
              <span className="flex items-center gap-2 text-xs text-fg-muted">
                <span className="truncate">{toolName(step)}</span>
                {status && (
                  <StatusDot
                    className="ml-auto shrink-0"
                    status={stepStatus(status).status}
                    label={stepStatus(status).label}
                  />
                )}
              </span>
            </button>
          );
        })}
        {onWire &&
          ports.map(({ id, x, y, w, h }) => (
            <span
              key={`port-${id}`}
              role="button"
              tabIndex={-1}
              aria-label={`Drag from ${id} to a step that comes after it`}
              title="Drag onto a step to make it come after this one"
              onPointerDown={(e) => {
                e.preventDefault();
                e.stopPropagation();
                setDrag({ from: id, ...point(e) });
              }}
              className="absolute size-3 cursor-crosshair rounded-full border border-border-strong bg-bg transition-colors hover:border-accent hover:bg-accent"
              style={{ left: x + w - 6, top: y + h / 2 - 6 }}
            />
          ))}
      </div>
    </div>
  );
}
