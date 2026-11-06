import { Check, Lock, ShieldAlert } from "lucide-react";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";
import { toast } from "@/components/ui/toast-store";
import type { Refused, RunRefusals } from "@/lib/ipc";
import { refusedCount } from "./model";
import { useAllowTool, useTickPluginScript } from "./queries";

/** `main agent`, or a sub-agent's role without its plugin: `research`. */
function agentName(agent: string): string {
  return agent === "main" ? "main agent" : agent.replace(/^.*:/, "");
}

/**
 * A finished agent run's refused calls, one entry per command with how often
 * it was refused and by which agents (sub-agents' too), each with Allow,
 * Tick (a plugin's script) or its padlock.
 */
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
  const total = refusedCount(refusals);
  return (
    <section aria-label="Refused calls" className="flex max-w-[860px] flex-col gap-4">
      <p className="text-sm text-fg-muted">
        {total === 1 ? "1 call was" : `${total} calls were`} refused
        {refusals.refused.length < total ? `, ${refusals.refused.length} different ones` : ""}.
        Allow adds the rule to {refusals.agentName}'s extra tools, so the next run can use it, its
        sub-agents too. The sandbox still applies, and secret files stay unreadable whatever is
        allowed.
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
  const tick = useTickPluginScript(refusals.projectId, refusals.agentId, runId);
  const script = refused.script;
  return (
    <li className="flex flex-col gap-2 px-4 py-3">
      <div className="flex items-baseline gap-3">
        <span className="shrink-0 text-sm font-medium text-fg">{refused.tool}</span>
        {refused.detail && (
          <code className="min-w-0 truncate font-mono text-xs text-fg-muted" title={refused.detail}>
            {refused.detail}
          </code>
        )}
        <span
          className="ml-auto shrink-0 font-mono text-xs text-warning"
          aria-label={`Refused ${refused.count} ${refused.count === 1 ? "time" : "times"}`}
        >
          ×{refused.count}
        </span>
      </div>
      {refused.agents.length > 0 && (
        <p className="text-xs text-fg-subtle">By {refused.agents.map(agentName).join(", ")}</p>
      )}
      {script ? (
        <div className="flex flex-wrap items-center gap-3">
          <span className="text-xs text-fg-muted">
            <span className="font-mono text-fg">{script.id}</span> from {script.plugin}: ticked in
            Plugins, it's allowed by its exact path in every run.
          </span>
          {script.ticked ? (
            <span className="flex items-center gap-1 text-xs text-success">
              <Check className="size-3.5" strokeWidth={1.5} />
              Ticked
            </span>
          ) : (
            <Button
              size="sm"
              aria-label={`Tick ${script.id}`}
              disabled={tick.isPending}
              onClick={() =>
                tick.mutate(
                  { plugin: script.plugin, id: script.id },
                  {
                    onSuccess: () =>
                      toast(`Ticked ${script.id}`, {
                        description: `${refusals.agentName}'s next run can run it.`,
                        variant: "success",
                      }),
                    onError: (err) =>
                      toast("Couldn't tick it", { description: err.message, variant: "error" }),
                  },
                )
              }
            >
              Tick it
            </Button>
          )}
        </div>
      ) : refused.locked ? (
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
