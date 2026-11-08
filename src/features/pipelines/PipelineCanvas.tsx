import { useMemo, useRef, useState, type PointerEvent } from "react";
import { GitFork, Hand, Lock, Network, TriangleAlert, UserCheck } from "lucide-react";
import { StatusDot } from "@/components/ui/status-dot";
import type { PipelineStep, StepStatus } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { BOX_H, BOX_W, layoutSteps, linkPath, stepStatus } from "./model";

/**
 * A pipeline's steps left to right: each step is right of the steps it
 * waits for, so steps in one column run together. Shared by the editor and
 * a pipeline run's page (which adds each step's status).
 */
export function PipelineCanvas({
  steps,
  toolName,
  publishes,
  orchestrates,
  selected,
  onSelect,
  statuses,
  problems,
  onWire,
}: {
  steps: PipelineStep[];
  toolName: (step: PipelineStep) => string;
  publishes: (step: PipelineStep) => boolean;
  /** For an orchestrator step: what it may ask for and its caps. */
  orchestrates?: (step: PipelineStep) => string | undefined;
  selected?: string | null;
  onSelect?: (id: string) => void;
  statuses?: Record<string, StepStatus>;
  problems?: (id: string) => number;
  /** Drag from a step's port onto another to make it come after the first. */
  onWire?: (from: string, to: string) => void;
}) {
  const layout = useMemo(() => layoutSteps(steps), [steps]);
  const byId = new Map(layout.placed.map((p) => [p.step.id, p]));
  const area = useRef<HTMLDivElement>(null);
  const [drag, setDrag] = useState<{ from: string; x: number; y: number } | null>(null);
  const point = (e: PointerEvent) => {
    const r = area.current?.getBoundingClientRect();
    return { x: e.clientX - (r?.left ?? 0), y: e.clientY - (r?.top ?? 0) };
  };
  const stepAt = (x: number, y: number) =>
    layout.placed.find((p) => x >= p.x && x <= p.x + BOX_W && y >= p.y && y <= p.y + BOX_H)?.step
      .id;
  const dragFrom = drag ? byId.get(drag.from) : undefined;
  if (!steps.length) {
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
          {layout.placed.flatMap((b) =>
            b.step.after.map((a) => {
              const from = byId.get(a);
              if (!from) return null;
              return (
                <path
                  key={`${a}-${b.step.id}`}
                  d={linkPath(from, b)}
                  fill="none"
                  stroke="var(--border-strong)"
                  strokeWidth={1}
                />
              );
            }),
          )}
          {drag && dragFrom && (
            <path
              d={`M ${dragFrom.x + BOX_W} ${dragFrom.y + BOX_H / 2} L ${drag.x} ${drag.y}`}
              fill="none"
              stroke="var(--accent)"
              strokeWidth={1.5}
              strokeDasharray="4 3"
            />
          )}
        </svg>
        {layout.placed.map(({ step, x, y }) => {
          const status = statuses?.[step.id];
          const locked = publishes(step);
          const gated = locked || step.gate.manual;
          const issues = problems?.(step.id) ?? 0;
          const orchestrator = orchestrates?.(step);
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
                (status === "waiting" || status === "asking") && "border-warning/60",
              )}
              style={{ left: x, top: y, width: BOX_W, height: BOX_H }}
            >
              <span className="flex items-center gap-1.5">
                <span className="truncate font-mono text-[13px]">{step.id}</span>
                <span className="ml-auto flex shrink-0 items-center gap-1 text-fg-muted">
                  {orchestrator && (
                    <span title={orchestrator} className="flex">
                      <Network
                        className="size-3.5"
                        strokeWidth={1.5}
                        aria-label={`Orchestrator: ${orchestrator}`}
                      />
                    </span>
                  )}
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
          layout.placed.map(({ step, x, y }) => (
            <span
              key={`port-${step.id}`}
              role="button"
              tabIndex={-1}
              aria-label={`Drag from ${step.id} to a step that comes after it`}
              title="Drag onto a step to make it come after this one"
              onPointerDown={(e) => {
                e.preventDefault();
                e.stopPropagation();
                setDrag({ from: step.id, ...point(e) });
              }}
              className="absolute size-3 cursor-crosshair rounded-full border border-border-strong bg-bg transition-colors hover:border-accent hover:bg-accent"
              style={{ left: x + BOX_W - 6, top: y + BOX_H / 2 - 6 }}
            />
          ))}
      </div>
    </div>
  );
}
