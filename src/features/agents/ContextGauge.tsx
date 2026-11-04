import type { CallView } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { formatTokens } from "./format";
import { parts, PART_BG, PART_LABEL } from "./model";

/**
 * A model call's context as a stacked bar against the context window:
 * estimated parts, then what the estimate couldn't place.
 */
export function ContextGauge({
  call,
  window,
  className,
}: {
  call: CallView | null;
  window: number;
  className?: string;
}) {
  const title = call
    ? parts(call)
        .filter((p) => p.tokens >= 1)
        .map(
          (p) =>
            `${p.part === "unattributed" ? "Unattributed" : PART_LABEL[p.part]}: ~${formatTokens(Math.round(p.tokens))}`,
        )
        .join("\n")
    : "No model call yet";
  return (
    <div
      role="img"
      aria-label={
        call ? `Context ${formatTokens(call.context)} of ${formatTokens(window)}` : "No context yet"
      }
      title={title}
      className={cn("flex h-1.5 w-full overflow-hidden rounded-full bg-bg-hover", className)}
    >
      {call &&
        parts(call).map((p) => (
          <span
            key={p.part}
            className={cn("h-full", PART_BG[p.part])}
            style={{ width: `${(p.tokens / window) * 100}%` }}
          />
        ))}
    </div>
  );
}
