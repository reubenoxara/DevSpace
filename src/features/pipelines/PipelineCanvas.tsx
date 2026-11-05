import { useMemo } from "react";
import { GitFork, Hand, Lock, TriangleAlert } from "lucide-react";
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
  selected,
  onSelect,
  statuses,
  problems,
}: {
  steps: PipelineStep[];
  toolName: (step: PipelineStep) => string;
  publishes: (step: PipelineStep) => boolean;
  selected?: string | null;
  onSelect?: (id: string) => void;
  statuses?: Record<string, StepStatus>;
  problems?: (id: string) => number;
}) {
  const layout = useMemo(() => layoutSteps(steps), [steps]);
  const byId = new Map(layout.placed.map((p) => [p.step.id, p]));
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
        role="group"
        aria-label="Pipeline canvas"
        className="relative"
        style={{ width: layout.width, height: layout.height }}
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
        </svg>
        {layout.placed.map(({ step, x, y }) => {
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
      </div>
    </div>
  );
}
