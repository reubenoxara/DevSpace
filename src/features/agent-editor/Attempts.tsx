import { Link } from "react-router";
import { DiffView } from "@/features/outputs/DiffView";
import { formatRelative } from "@/features/runs/format";
import type { AttemptComparison } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { unifiedDiff } from "./model";

const money = (n: number | null) => (n == null ? "–" : `$${n.toFixed(2)}`);

/** Compare with last attempt: this run against the one before it on the same ticket. */
export function AttemptCompare({ comparison }: { comparison: AttemptComparison }) {
  const { previous, this: now } = comparison;
  const rows: [string, string, string, boolean][] = [
    ["Version", previous.version ?? "–", now.version ?? "–", previous.version !== now.version],
    ["Cost", money(previous.costUsd), money(now.costUsd), false],
    ["Turns", String(previous.turns ?? "–"), String(now.turns ?? "–"), false],
    [
      "Refused",
      String(previous.refusals),
      String(now.refusals),
      previous.refusals !== now.refusals,
    ],
  ];
  const diff = unifiedDiff("report.md", previous.report, now.report);
  return (
    <section aria-label="Compare with last attempt" className="flex max-w-[960px] flex-col gap-6">
      <p className="text-sm text-fg-muted">
        This run against the <Link to={`/runs/${previous.runId}`}>previous attempt</Link> on the
        same ticket, {formatRelative(previous.createdAt)}.
      </p>
      <table className="w-full max-w-md text-[13px]">
        <thead className="text-left text-xs text-fg-muted">
          <tr className="border-b border-border">
            <th className="py-1.5 font-normal" />
            <th className="font-normal">Previous</th>
            <th className="font-normal">This run</th>
          </tr>
        </thead>
        <tbody>
          {rows.map(([label, before, after, changed]) => (
            <tr key={label} className="border-b border-border">
              <td className="py-1.5 text-fg-muted">{label}</td>
              <td className="font-mono">{before}</td>
              <td className={cn("font-mono", changed && "text-warning")}>{after}</td>
            </tr>
          ))}
        </tbody>
      </table>
      {previous.report == null && now.report == null ? (
        <p className="text-sm text-fg-muted">Neither run kept a report.</p>
      ) : diff.includes("@@") ? (
        <DiffView diff={diff} />
      ) : (
        <p className="text-sm text-fg-muted">The reports are the same.</p>
      )}
    </section>
  );
}
