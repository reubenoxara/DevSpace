import { Check, Lock, ShieldAlert } from "lucide-react";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";
import { toast } from "@/components/ui/toast-store";
import type { Refused, RunRefusals } from "@/lib/ipc";
import { useAllowTool } from "./queries";

/** A finished agent run's refused calls, each with Allow or its padlock. */
export function RefusalsView({ runId, refusals }: { runId: string; refusals: RunRefusals }) {
  if (refusals.refused.length === 0) {
    return (
      <EmptyState
        icon={ShieldAlert}
        title="Nothing was refused"
        description="Every call this run made was allowed."
      />
    );
  }
  return (
    <section aria-label="Refused calls" className="flex max-w-[860px] flex-col gap-4">
      <p className="text-sm text-fg-muted">
        Allow adds the rule to {refusals.agentName}'s extra tools, so the next run can use it. The
        sandbox still applies, and secret files stay unreadable whatever is allowed.
      </p>
      <ul className="divide-y divide-border rounded-md border border-border bg-bg-subtle">
        {refusals.refused.map((r, i) => (
          <RefusedCall key={i} runId={runId} refusals={refusals} refused={r} />
        ))}
      </ul>
    </section>
  );
}

function RefusedCall({
  runId,
  refusals,
  refused,
}: {
  runId: string;
  refusals: RunRefusals;
  refused: Refused;
}) {
  const allow = useAllowTool(refusals.projectId, refusals.agentId, runId);
  return (
    <li className="flex flex-col gap-2 px-4 py-3">
      <div className="flex items-baseline gap-3">
        <span className="shrink-0 text-sm font-medium text-fg">{refused.tool}</span>
        {refused.detail && (
          <code className="min-w-0 truncate font-mono text-xs text-fg-muted" title={refused.detail}>
            {refused.detail}
          </code>
        )}
      </div>
      {refused.locked ? (
        <p className="flex items-center gap-1.5 text-xs text-fg-subtle">
          <Lock className="size-3" strokeWidth={1.5} />
          {refused.locked}
        </p>
      ) : (
        <div className="flex flex-col gap-1.5">
          {refused.offers.map((o) => (
            <div key={o.rule} className="flex flex-wrap items-center gap-3">
              <code className="font-mono text-xs text-fg">{o.rule}</code>
              {o.allowed ? (
                <span className="flex items-center gap-1 text-xs text-success">
                  <Check className="size-3.5" strokeWidth={1.5} />
                  Allowed
                </span>
              ) : (
                <Button
                  size="sm"
                  aria-label={`Allow ${o.rule}`}
                  disabled={allow.isPending}
                  onClick={() =>
                    allow.mutate(o.rule, {
                      onSuccess: () =>
                        toast(`Allowed ${o.rule}`, {
                          description: `${refusals.agentName}'s next run can use it.`,
                          variant: "success",
                        }),
                      onError: (err) =>
                        toast("Couldn't allow it", { description: err.message, variant: "error" }),
                    })
                  }
                >
                  Allow
                </Button>
              )}
              {o.caution && <span className="text-xs text-warning">{o.caution}</span>}
            </div>
          ))}
        </div>
      )}
    </li>
  );
}
