import { useState } from "react";
import { Link, useParams } from "react-router";
import { Lock } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Page } from "@/components/ui/page";
import { Skeleton } from "@/components/ui/skeleton";
import { StatusDot } from "@/components/ui/status-dot";
import { formatRelative } from "@/features/runs/format";
import { ipc, type PipelineRunView, type PipelineStepView, type StepState } from "@/lib/ipc";
import { BeforeContinue } from "./BeforeContinue";
import { PipelineCanvas } from "./PipelineCanvas";
import { pipelineStatus, stepStatus } from "./model";
import { usePipelineLanes, usePipelineRun } from "./queries";

export function PipelineRunCrumb() {
  const { id = "" } = useParams();
  const run = usePipelineRun(id);
  return (
    <span data-tauri-drag-region className="font-medium text-fg">
      {run.data ? `${run.data.run.def.name} run` : "Pipeline run"}
    </span>
  );
}

/** One pipeline run: where each step is, the gates waiting, and Stop, Retry and Skip. */
export function PipelineRunPage() {
  const { id = "" } = useParams();
  const view = usePipelineRun(id);
  if (view.isPending) {
    return (
      <Page title="Pipeline run">
        <Skeleton className="h-64 w-full" />
      </Page>
    );
  }
  if (view.error) {
    return (
      <Page title="Pipeline run">
        <p className="text-sm text-error">Couldn&apos;t read it: {view.error.message}</p>
      </Page>
    );
  }
  return <RunBody view={view.data} onChange={() => void view.refetch()} />;
}

function RunBody({ view, onChange }: { view: PipelineRunView; onChange: () => void }) {
  const { run } = view;
  const states = Object.fromEntries(run.steps.map((s) => [s.stepId, s]));
  const info = Object.fromEntries(view.steps.map((s) => [s.stepId, s]));
  const waiting = run.steps.filter((s) => s.status === "waiting");
  const [selected, setSelected] = useState<string | null>(
    waiting[0]?.stepId ?? run.steps.find((s) => s.status === "failed")?.stepId ?? null,
  );
  const [error, setError] = useState<string | null>(null);
  const act = (p: Promise<unknown>) =>
    p.then(onChange).catch((e: unknown) => setError(e instanceof Error ? e.message : String(e)));
  const status = pipelineStatus(run.status);
  const inputs = Object.entries(run.inputs)
    .map(([k, v]) => `${k} ${v}`)
    .join(" · ");
  const step = run.def.steps.find((s) => s.id === selected);
  // The first gate that publishes: what to read before its Continue.
  const gate = run.def.steps.find(
    (s) => states[s.id]?.status === "waiting" && info[s.id]?.publishes,
  );

  return (
    <Page
      title={run.def.name}
      description={
        <span className="flex items-center gap-3">
          <StatusDot status={status.status} label={status.label} />
          <span title={run.createdAt}>Started {formatRelative(run.createdAt)}</span>
          {inputs && <span className="font-mono text-sm">{inputs}</span>}
          {run.scheduleId && (
            <Link to="/schedules" className="text-sm hover:underline">
              From a schedule
            </Link>
          )}
        </span>
      }
      actions={
        <>
          <Button asChild variant="ghost" size="sm">
            <Link to={`/pipelines/${run.pipelineId}`}>Edit pipeline</Link>
          </Button>
          {!["finished", "failed", "stopped"].includes(run.status) && (
            <Button variant="destructive-ghost" onClick={() => act(ipc.stopPipelineRun(run.id))}>
              Stop pipeline
            </Button>
          )}
        </>
      }
    >
      <div className="flex flex-col gap-6">
        {error && <p className="text-sm text-error">{error}</p>}
        {run.reason && (
          <p role="alert" className="text-sm text-error">
            It couldn&apos;t start: {run.reason}
          </p>
        )}
        {run.batchId && <Lanes batchId={run.batchId} current={run.id} act={act} />}
        <div className="grid grid-cols-[minmax(0,1fr)_360px] gap-4">
          <PipelineCanvas
            steps={run.def.steps}
            toolName={(s) => info[s.id]?.toolName ?? s.toolId}
            publishes={(s) => !!info[s.id]?.publishes}
            statuses={Object.fromEntries(run.steps.map((s) => [s.stepId, s.status]))}
            selected={selected}
            onSelect={setSelected}
          />
          {step && states[step.id] ? (
            <StepPanel
              runId={run.id}
              stopped={run.status === "stopped"}
              state={states[step.id]}
              info={info[step.id]}
              act={act}
            />
          ) : (
            <p className="text-sm text-fg-muted">Pick a step to see it.</p>
          )}
        </div>
        {gate && <BeforeContinue key={gate.id} run={run} step={gate} info={info[gate.id]} />}
      </div>
    </Page>
  );
}

/** The lanes started with this run: one per ticket, each with its own gates. */
function Lanes({
  batchId,
  current,
  act,
}: {
  batchId: string;
  current: string;
  act: (p: Promise<unknown>) => void;
}) {
  const lanes = usePipelineLanes(batchId);
  if (!lanes.data?.length) return null;
  const waiting = lanes.data.filter((l) => l.steps.some((s) => s.status === "waiting"));
  return (
    <section aria-label="Lanes" className="flex flex-col gap-2">
      <div className="flex items-center gap-3">
        <h2 className="text-sm font-medium">Lanes</h2>
        {waiting.length > 0 && (
          <Button
            size="sm"
            variant="primary"
            className="ml-auto"
            onClick={() => act(ipc.continueLanes(batchId).then(() => lanes.refetch()))}
          >
            Continue all {waiting.length} waiting
          </Button>
        )}
      </div>
      <ul className="divide-y divide-border rounded-md border border-border text-[13px]">
        {lanes.data.map((lane) => {
          const s = pipelineStatus(lane.status);
          const gate = lane.steps.find((x) => x.status === "waiting");
          const last = [...lane.steps].reverse().find((x) => x.status === "succeeded");
          return (
            <li key={lane.id} className="flex items-center gap-4 px-3 py-2">
              <Link to={`/pipelines/runs/${lane.id}`} className="font-mono">
                {Object.values(lane.inputs).join(" · ") || lane.id}
              </Link>
              {lane.id === current && <span className="text-xs text-fg-muted">this lane</span>}
              <span className="text-xs text-fg-muted">
                {gate ? `Waiting before ${gate.stepId}` : last ? `Last done: ${last.stepId}` : ""}
              </span>
              <StatusDot className="ml-auto" status={s.status} label={s.label} />
            </li>
          );
        })}
      </ul>
    </section>
  );
}

function StepPanel({
  runId,
  stopped,
  state,
  info,
  act,
}: {
  runId: string;
  stopped: boolean;
  state: StepState;
  info: PipelineStepView | undefined;
  act: (p: Promise<unknown>) => void;
}) {
  const s = stepStatus(state.status);
  const fields = Object.entries(info?.fields ?? {}).filter(
    ([k]) => k !== "status" && k !== "exitCode",
  );
  return (
    <aside
      aria-label={`Step ${state.stepId}`}
      className="flex flex-col gap-4 rounded-md border border-border bg-bg-subtle p-4"
    >
      <div className="flex items-center gap-2">
        <span className="font-mono text-[13px]">{state.stepId}</span>
        <StatusDot className="ml-auto" status={s.status} label={s.label} />
      </div>
      <p className="text-sm text-fg-muted">{info?.toolName}</p>
      {state.reason && <p className="text-sm">{state.reason}</p>}
      {state.runId && (
        <Link to={`/runs/${state.runId}`} className="text-sm">
          Open its run
        </Link>
      )}
      {fields.length > 0 && (
        <dl className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1 text-[13px]">
          {fields.map(([k, v]) => (
            <div key={k} className="contents">
              <dt className="font-mono text-fg-muted">{k}</dt>
              <dd className="truncate" title={v}>
                {v}
              </dd>
            </div>
          ))}
        </dl>
      )}
      {state.status === "waiting" && (
        <div className="flex flex-col gap-3">
          {info?.publishes && (
            <p className="flex items-start gap-2 text-xs text-warning">
              <Lock className="mt-0.5 size-3.5 shrink-0" strokeWidth={1.5} />
              {info.toolName} publishes. Read what came before it, below, then continue only if it
              should go out.
            </p>
          )}
          {info?.command ? (
            <div className="flex flex-col gap-1">
              <span className="text-xs text-fg-muted">It will run</span>
              <code className="rounded-md border border-border bg-bg p-2 font-mono text-xs break-all">
                {info.command.join(" ")}
              </code>
            </div>
          ) : (
            info?.commandError && <p className="text-xs text-error">{info.commandError}</p>
          )}
          {state.waitingSince && (
            <p className="text-xs text-fg-muted" title={state.waitingSince}>
              Waiting since {formatRelative(state.waitingSince)}
            </p>
          )}
          <Button
            variant="primary"
            disabled={!!state.continuedAt}
            onClick={() => act(ipc.continuePipelineStep(runId, state.stepId))}
          >
            {state.continuedAt ? "Starting…" : "Continue"}
          </Button>
        </div>
      )}
      {state.status === "failed" && !stopped && (
        <div className="flex gap-2">
          <Button onClick={() => act(ipc.retryPipelineStep(runId, state.stepId))}>
            Retry step
          </Button>
          <Button variant="ghost" onClick={() => act(ipc.skipPipelineStep(runId, state.stepId))}>
            Skip
          </Button>
        </div>
      )}
    </aside>
  );
}
