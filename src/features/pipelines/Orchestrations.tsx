import { useState } from "react";
import { Link, useNavigate, useParams } from "react-router";
import { useQuery } from "@tanstack/react-query";
import { Lock } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogBody,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input, Label } from "@/components/ui/input";
import { Page } from "@/components/ui/page";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Skeleton } from "@/components/ui/skeleton";
import { StatusDot, type Status } from "@/components/ui/status-dot";
import { formatRelative } from "@/features/runs/format";
import {
  ipc,
  type ItemStatus,
  type Orchestration,
  type OrchestrationItem,
  type OrchestrationStatus,
} from "@/lib/ipc";
import { useProjects } from "@/lib/queries";
import { cn } from "@/lib/utils";

const ORCH_STATUS: Record<OrchestrationStatus, { status: Status; label: string }> = {
  running: { status: "running", label: "Running" },
  waiting: { status: "queued", label: "Waiting for you" },
  finished: { status: "succeeded", label: "Finished" },
  failed: { status: "failed", label: "Failed" },
  stopped: { status: "stopped", label: "Stopped" },
};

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

function useOrchestration(id: string) {
  return useQuery({
    queryKey: ["orchestration", id],
    queryFn: () => ipc.getOrchestration(id),
    refetchInterval: (q) => (q.state.data?.status === "running" ? 3000 : false),
  });
}

/** Orchestrations on the Pipelines page: the latest, and New orchestration. */
export function OrchestrationsSection() {
  const orchestrators = useQuery({ queryKey: ["orchestrators"], queryFn: ipc.listOrchestrators });
  const list = useQuery({
    queryKey: ["orchestrations"],
    queryFn: ipc.listOrchestrations,
    refetchInterval: (q) => (q.state.data?.some((o) => o.status === "running") ? 5000 : false),
  });
  const [starting, setStarting] = useState(false);
  if (!orchestrators.data?.length && !list.data?.length) return null;
  return (
    <section aria-label="Orchestrations" className="flex flex-col gap-2">
      <div className="flex items-center justify-between">
        <h2 className="text-sm font-medium">Orchestrations</h2>
        {!!orchestrators.data?.length && (
          <Button size="sm" onClick={() => setStarting(true)}>
            New orchestration
          </Button>
        )}
      </div>
      <p className="text-xs text-fg-muted">
        An orchestrator agent decides what else to run; DevSpace checks and runs each request and
        resumes it with the results.
      </p>
      {!!list.data?.length && (
        <ul className="divide-y divide-border rounded-md border border-border text-[13px]">
          {list.data.map((o) => {
            const s = ORCH_STATUS[o.status];
            return (
              <li key={o.id}>
                <Link
                  to={`/pipelines/orchestrations/${o.id}`}
                  className="flex items-center gap-4 px-3 py-2 hover:bg-bg-hover"
                >
                  <span className="font-mono">{o.agentId}</span>
                  <span className="text-fg-muted">
                    {o.items.filter((i) => i.kind === "run").length} asked
                  </span>
                  <StatusDot className="ml-auto" status={s.status} label={s.label} />
                  <span className="w-24 text-right text-xs text-fg-muted" title={o.createdAt}>
                    {formatRelative(o.createdAt)}
                  </span>
                </Link>
              </li>
            );
          })}
        </ul>
      )}
      <NewOrchestrationDialog open={starting} onOpenChange={setStarting} />
    </section>
  );
}

function NewOrchestrationDialog({
  open,
  onOpenChange,
}: {
  open: boolean;
  onOpenChange: (o: boolean) => void;
}) {
  const navigate = useNavigate();
  const orchestrators = useQuery({ queryKey: ["orchestrators"], queryFn: ipc.listOrchestrators });
  const projects = useProjects();
  const [key, setKey] = useState("");
  const [client, setClient] = useState("");
  const [ticket, setTicket] = useState("");
  const [error, setError] = useState<string | null>(null);
  const chosen = orchestrators.data?.find((o) => `${o.projectId}/${o.agentId}` === key);
  const project = projects.data?.find((p) => p.id === chosen?.projectId);
  const tool = project?.manifest?.tools.find((t) => t.id === chosen?.agentId);
  const takesTicket = !!tool?.params.some((p) => p.name === "target");

  const start = async () => {
    if (!chosen) return;
    setError(null);
    try {
      const inputs = {
        params: {
          client: client.trim(),
          ...(takesTicket && ticket.trim() ? { target: ticket.trim().toUpperCase() } : {}),
        },
        env: {},
      };
      const o = await ipc.startOrchestration(chosen.projectId, chosen.agentId, inputs);
      navigate(`/pipelines/orchestrations/${o.id}`);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  };

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>New orchestration</DialogTitle>
        </DialogHeader>
        <DialogBody className="flex flex-col gap-3">
          <div className="flex flex-col gap-1.5">
            <Label htmlFor="orch-agent">Orchestrator</Label>
            <Select value={key} onValueChange={setKey}>
              <SelectTrigger id="orch-agent" aria-label="Orchestrator">
                <SelectValue placeholder="Choose an agent" />
              </SelectTrigger>
              <SelectContent>
                {orchestrators.data?.map((o) => (
                  <SelectItem
                    key={`${o.projectId}/${o.agentId}`}
                    value={`${o.projectId}/${o.agentId}`}
                  >
                    {o.name}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
            {chosen && (
              <p className="text-xs text-fg-muted">
                May ask for {chosen.orchestrates.tools.join(", ") || "nothing"}; at most{" "}
                {chosen.orchestrates.maxSpawns} runs and $
                {(chosen.orchestrates.maxCostUsd ?? 5).toFixed(2)}.
              </p>
            )}
          </div>
          <div className="flex flex-col gap-1.5">
            <Label htmlFor="orch-client">Client</Label>
            {project?.clients.length ? (
              <Select value={client} onValueChange={setClient}>
                <SelectTrigger id="orch-client" aria-label="Client">
                  <SelectValue placeholder="Choose a client" />
                </SelectTrigger>
                <SelectContent>
                  {project.clients.map((c) => (
                    <SelectItem key={c} value={c}>
                      {c}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            ) : (
              <Input id="orch-client" value={client} onChange={(e) => setClient(e.target.value)} />
            )}
          </div>
          {takesTicket && (
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="orch-ticket">Ticket</Label>
              <Input
                id="orch-ticket"
                className="font-mono"
                value={ticket}
                onChange={(e) => setTicket(e.target.value)}
              />
            </div>
          )}
          {error && <p className="text-sm text-error">{error}</p>}
        </DialogBody>
        <DialogFooter>
          <Button onClick={() => onOpenChange(false)}>Cancel</Button>
          <Button
            variant="primary"
            disabled={!chosen || !client.trim()}
            onClick={() => void start()}
          >
            Start
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

export function OrchestrationCrumb() {
  const { id = "" } = useParams();
  const o = useOrchestration(id);
  return (
    <span data-tauri-drag-region className="font-medium text-fg">
      {o.data ? `${o.data.agentId} orchestration` : "Orchestration"}
    </span>
  );
}

/** One orchestration: its rounds, what was asked for, and what waits for you. */
export function OrchestrationPage() {
  const { id = "" } = useParams();
  const o = useOrchestration(id);
  if (o.isPending) {
    return (
      <Page title="Orchestration">
        <Skeleton className="h-64 w-full" />
      </Page>
    );
  }
  if (o.error) {
    return (
      <Page title="Orchestration">
        <p className="text-sm text-error">Couldn&apos;t read it: {o.error.message}</p>
      </Page>
    );
  }
  return <OrchestrationBody o={o.data} onChange={() => void o.refetch()} />;
}

function OrchestrationBody({ o, onChange }: { o: Orchestration; onChange: () => void }) {
  const [error, setError] = useState<string | null>(null);
  const act = (p: Promise<unknown>) =>
    p.then(onChange).catch((e: unknown) => setError(e instanceof Error ? e.message : String(e)));
  const s = ORCH_STATUS[o.status];
  const spawns = o.items.filter((i) => i.kind === "run" && i.runId).length;
  const rounds = [...new Set(o.items.map((i) => i.round))];
  const capped =
    o.items.some((i) => i.status === "cap") ||
    (o.status === "waiting" && /Spent/.test(o.reason ?? ""));
  return (
    <Page
      title={`${o.agentId} orchestration`}
      description={
        <span className="flex items-center gap-3">
          <StatusDot status={s.status} label={s.label} />
          <span title={o.createdAt}>Started {formatRelative(o.createdAt)}</span>
          <span className="font-mono text-sm">
            {spawns} of {o.maxSpawns} runs · cap ${(o.maxCostUsd ?? 0).toFixed(2)}
          </span>
        </span>
      }
      actions={
        <>
          {capped && (
            <Button onClick={() => act(ipc.allowMoreOrchestration(o.id))}>Allow more</Button>
          )}
          {!["finished", "failed", "stopped"].includes(o.status) && (
            <Button variant="destructive-ghost" onClick={() => act(ipc.stopOrchestration(o.id))}>
              Stop
            </Button>
          )}
        </>
      }
    >
      <div className="flex flex-col gap-6">
        {o.reason && <p className="text-sm">{o.reason}</p>}
        {error && <p className="text-sm text-error">{error}</p>}
        <p className="text-xs text-fg-muted">
          May ask for: <span className="font-mono">{o.tools.join(", ") || "nothing"}</span>
        </p>
        {rounds.map((round) => (
          <section key={round} aria-label={`Round ${round + 1}`} className="flex flex-col gap-2">
            <h2 className="text-sm font-medium">Round {round + 1}</h2>
            <ul className="flex flex-col gap-2">
              {o.items
                .filter((i) => i.round === round)
                .map((item) => (
                  <ItemRow key={item.position} o={o} item={item} act={act} />
                ))}
            </ul>
          </section>
        ))}
      </div>
    </Page>
  );
}

function ItemRow({
  o,
  item,
  act,
}: {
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
  return (
    <li
      aria-label={title}
      className={cn(
        "flex flex-col gap-2 rounded-md border border-border bg-bg-subtle p-3 text-[13px]",
        (item.status === "approval" || item.status === "question") && "border-warning/60",
      )}
    >
      <div className="flex items-center gap-3">
        <span className={cn(item.kind !== "ask" && "font-mono")}>{title}</span>
        {item.kind === "run" && inputs && <span className="font-mono text-fg-muted">{inputs}</span>}
        <StatusDot className="ml-auto" status={s.status} label={s.label} />
      </div>
      {item.why && <p className="text-fg-muted">Why: {item.why}</p>}
      {item.reason && <p className="text-fg-muted">{item.reason}</p>}
      {item.answer && <p>Your answer: {item.answer}</p>}
      {item.runId && (
        <Link to={`/runs/${item.runId}`} className="self-start">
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
            onClick={() => act(ipc.decideOrchestrationItem(o.id, item.position, true, null))}
          >
            Approve
          </Button>
          <Button
            size="sm"
            variant="ghost"
            onClick={() => act(ipc.decideOrchestrationItem(o.id, item.position, false, null))}
          >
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
            onClick={() => act(ipc.decideOrchestrationItem(o.id, item.position, true, answer))}
          >
            Answer
          </Button>
          <Button
            size="sm"
            variant="ghost"
            onClick={() => act(ipc.decideOrchestrationItem(o.id, item.position, false, null))}
          >
            Decline
          </Button>
        </div>
      )}
    </li>
  );
}
