import { StatusDot } from "@/components/ui/status-dot";
import type { AgentConnector, ConnectorServiceId, RunReads } from "@/lib/ipc";
import { CONNECTOR_GROUPS } from "@/features/agent-editor/model";

const serviceName = (id: ConnectorServiceId) =>
  CONNECTOR_GROUPS.find((g) => g.id === id)?.service ?? id;

function readLabel(id: AgentConnector): string {
  for (const g of CONNECTOR_GROUPS) {
    const r = g.reads.find((r) => r.id === id);
    if (r) return `${g.service} ${r.label.toLowerCase()}`;
  }
  return id;
}

/**
 * What a runner agent's connectors did in this run: services skipped for
 * the repo, what was fetched before the run (or failed), and the calls it
 * made during it. Names and counts only, never what a read returned.
 */
export function RunReadsView({ reads }: { reads: RunReads }) {
  return (
    <div className="flex max-w-[78ch] flex-col gap-6 text-sm">
      {reads.skipped.length > 0 && (
        <section aria-label="Skipped" className="flex flex-col gap-2">
          <h3 className="text-xs text-fg-muted">Skipped</h3>
          <ul className="flex flex-col gap-1.5">
            {reads.skipped.map((s) => (
              <li key={s.service} className="flex items-baseline gap-3">
                <StatusDot status="idle" showLabel={false} />
                <span className="w-24 shrink-0 font-medium">{serviceName(s.service)}</span>
                <span className="text-fg-muted">{s.reason}</span>
              </li>
            ))}
          </ul>
        </section>
      )}
      <section aria-label="Before the run" className="flex flex-col gap-2">
        <h3 className="text-xs text-fg-muted">Before the run</h3>
        {reads.before.length === 0 ? (
          <p className="text-fg-muted">Nothing was fetched before the run.</p>
        ) : (
          <ul className="flex flex-col gap-1.5">
            {reads.before.map((b, i) => (
              <li key={`${b.what}-${i}`} className="flex items-baseline gap-3">
                <StatusDot
                  status={b.status === "read" ? "succeeded" : "failed"}
                  showLabel={false}
                />
                <span>{b.what}</span>
                {b.reason && <span className="text-error">{b.reason}</span>}
              </li>
            ))}
          </ul>
        )}
      </section>
      {reads.during.length > 0 && (
        <section aria-label="During the run" className="flex flex-col gap-2">
          <h3 className="text-xs text-fg-muted">During the run</h3>
          <ul className="flex flex-col gap-1.5">
            {reads.during.map((d) => (
              <li key={d.read} className="flex items-baseline gap-3">
                <span className="w-10 shrink-0 text-right font-mono text-fg">{d.calls}</span>
                <span className={d.calls ? "text-fg" : "text-fg-muted"}>
                  {readLabel(d.read)}
                  {d.calls === 1 ? " call" : " calls"}
                </span>
              </li>
            ))}
          </ul>
        </section>
      )}
    </div>
  );
}
