import { cn } from "@/lib/utils";

export type Status =
  | "queued"
  | "running"
  | "succeeded"
  | "failed"
  | "cancelled"
  | "lost"
  | "scheduled"
  | "idle"
  | "starting"
  | "stopped";

const STATUS: Record<Status, { label: string; dot: string }> = {
  queued: { label: "Queued", dot: "bg-warning" },
  running: { label: "Running", dot: "bg-accent animate-pulse" },
  succeeded: { label: "Succeeded", dot: "bg-success" },
  failed: { label: "Failed", dot: "bg-error" },
  cancelled: { label: "Cancelled", dot: "bg-fg-subtle" },
  lost: { label: "Lost", dot: "bg-fg-subtle" },
  scheduled: { label: "Scheduled", dot: "bg-warning" },
  idle: { label: "Not running", dot: "bg-fg-subtle" },
  starting: { label: "Starting", dot: "bg-warning animate-pulse" },
  stopped: { label: "Stopped", dot: "bg-fg-subtle" },
};

/** Coloured dot plus label, like a Vercel deployment status. */
export function StatusDot({
  status,
  label: labelOverride,
  showLabel = true,
  className,
}: {
  status: Status;
  /** Replaces the status's own label, keeping its colour. */
  label?: string;
  showLabel?: boolean;
  className?: string;
}) {
  const dot = STATUS[status].dot;
  const label = labelOverride ?? STATUS[status].label;
  return (
    <span
      className={cn("inline-flex items-center gap-2 text-sm text-fg", className)}
      aria-label={showLabel ? undefined : label}
      data-status={status}
    >
      <span className={cn("size-2 shrink-0 rounded-full", dot)} aria-hidden />
      {showLabel && label}
    </span>
  );
}
