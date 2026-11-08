import { useState } from "react";
import { Link } from "react-router";
import { Lock } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { StatusDot, type Status } from "@/components/ui/status-dot";
import { ipc, type ItemStatus, type Orchestration, type OrchestrationItem } from "@/lib/ipc";
import { cn } from "@/lib/utils";

const ITEM_STATUS: Record<ItemStatus, { status: Status; label: string }> = {
  pending: { status: "idle", label: "Pending" },
  approval: { status: "queued", label: "Waits for Approve" },
  question: { status: "queued", label: "Waits for your answer" },
  cap: { status: "queued", label: "Past the caps" },
  running: { status: "running", label: "Running" },
  done: { status: "succeeded", label: "Done" },
  failed: { status: "failed", label: "Failed" },
  refused: { status: "cancelled", label: "Refused" },
  answered: { status: "succeeded", label: "Answered" },
  declined: { status: "cancelled", label: "Declined" },
};

/**
 * An orchestrator step's rounds on a pipeline run's page: what it asked
 * for, each request's run, and what waits for the user (Approve, an answer,
 * Allow more). Stopping it is the pipeline's Stop.
 */
export function OrchestratorRounds({
  runId,
  stepId,
  o,
  act,
}: {
  runId: string;
  stepId: string;
  o: Orchestration;
  act: (p: Promise<unknown>) => void;
}) {
  const spawns = o.items.filter((i) => i.kind === "run" && i.runId).length;
  const rounds = [...new Set(o.items.map((i) => i.round))];
  const capped =
    o.items.some((i) => i.status === "cap") ||
    (o.status === "waiting" && /^Spent/.test(o.reason ?? ""));
  return (
    <section aria-label="Orchestration" className="flex flex-col gap-3">
      <div className="flex items-center gap-2">
        <h3 className="text-xs text-fg-muted">Orchestration</h3>
        <span className="ml-auto font-mono text-xs text-fg-muted">
          {spawns} of {o.maxSpawns} runs · cap ${(o.maxCostUsd ?? 0).toFixed(2)}
        </span>
      </div>
      <p className="text-xs text-fg-muted">
        May ask for: <span className="font-mono">{o.tools.join(", ") || "nothing"}</span>
      </p>
      {o.reason && <p className="text-sm">{o.reason}</p>}
      {capped && (
        <Button className="self-start" onClick={() => act(ipc.allowMoreStep(runId, stepId))}>
          Allow more
        </Button>
      )}
      {rounds.map((round) => (
        <section key={round} aria-label={`Round ${round + 1}`} className="flex flex-col gap-2">
          <h4 className="text-xs font-medium">Round {round + 1}</h4>
          <ul className="flex flex-col gap-2">
            {o.items
              .filter((i) => i.round === round)
              .map((item) => (
                <ItemRow
                  key={item.position}
                  runId={runId}
                  stepId={stepId}
                  o={o}
                  item={item}
                  act={act}
                />
              ))}
          </ul>
        </section>
      ))}
    </section>
  );
}

function ItemRow({
  runId,
  stepId,
  o,
  item,
  act,
}: {
  runId: string;
  stepId: string;
  o: Orchestration;
  item: OrchestrationItem;
  act: (p: Promise<unknown>) => void;
}) {
  const [answer, setAnswer] = useState("");
  const s = ITEM_STATUS[item.status];
  const title =
    item.kind === "orchestrator"
      ? `${o.agentId} (the orchestrator)`
      : item.kind === "ask"
        ? `Asks: ${item.question ?? ""}`
        : `Run ${item.tool ?? "(unreadable request)"}`;
  const inputs = Object.entries(item.inputs?.params ?? {})
    .map(([k, v]) => `${k}=${Array.isArray(v) ? v.join(",") : String(v)}`)
    .join(" ");
  const decide = (approve: boolean, text: string | null) =>
    act(ipc.decideStepRequest(runId, stepId, item.position, approve, text));
  return (
    <li
      aria-label={title}
      className={cn(
        "flex flex-col gap-2 rounded-md border border-border bg-bg p-2.5 text-[13px]",
        (item.status === "approval" || item.status === "question") && "border-warning/60",
      )}
    >
      <div className="flex items-center gap-3">
        <span className={cn("min-w-0 truncate", item.kind !== "ask" && "font-mono")}>
          {title}
        </span>
        <StatusDot className="ml-auto shrink-0" status={s.status} label={s.label} />
      </div>
      {item.kind === "run" && inputs && (
        <span className="font-mono text-xs break-all text-fg-muted">{inputs}</span>
      )}
      {item.why && <p className="text-fg-muted">Why: {item.why}</p>}
      {item.reason && <p className="text-fg-muted">{item.reason}</p>}
      {item.answer && <p>Your answer: {item.answer}</p>}
      {item.runId && (
        <Link to={`/runs/${item.runId}`} className="self-start text-xs">
          Open its run
        </Link>
      )}
      {item.status === "approval" && (
        <div className="flex items-center gap-2">
          <Lock className="size-3.5 text-warning" strokeWidth={1.5} />
          <span className="text-xs text-warning">This tool publishes.</span>
          <Button
            size="sm"
            variant="primary"
            className="ml-auto"
            onClick={() => decide(true, null)}
          >
            Approve
          </Button>
          <Button size="sm" variant="ghost" onClick={() => decide(false, null)}>
            Decline
          </Button>
        </div>
      )}
      {item.status === "question" && (
        <div className="flex items-center gap-2">
          <Input
            aria-label="Your answer"
            value={answer}
            onChange={(e) => setAnswer(e.target.value)}
          />
          <Button
            size="sm"
            variant="primary"
            disabled={!answer.trim()}
            onClick={() => decide(true, answer)}
          >
            Answer
          </Button>
          <Button size="sm" variant="ghost" onClick={() => decide(false, null)}>
            Decline
          </Button>
        </div>
      )}
    </li>
  );
}
