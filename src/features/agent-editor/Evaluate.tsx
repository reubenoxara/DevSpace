import { useId, useMemo, useState } from "react";
import { Link, useNavigate, useParams } from "react-router";
import { useQuery } from "@tanstack/react-query";
import { Check, ChevronRight, Scale } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import {
  Dialog,
  DialogBody,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { EmptyState } from "@/components/ui/empty-state";
import { Input } from "@/components/ui/input";
import { Page } from "@/components/ui/page";
import { Segmented } from "@/components/ui/segmented";
import { Skeleton } from "@/components/ui/skeleton";
import { StatusDot, type Status } from "@/components/ui/status-dot";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { toast } from "@/components/ui/toast-store";
import { Markdown } from "@/features/outputs/Markdown";
import { DiffView } from "@/features/outputs/DiffView";
import { formatRelative } from "@/features/runs/format";
import {
  ipc,
  type AgentChange,
  type Estimate,
  type EvaluationView,
  type PairView,
} from "@/lib/ipc";
import { useProjects } from "@/lib/queries";
import { cn } from "@/lib/utils";
import {
  agentResults,
  blindOrder,
  evaluationPath,
  formatAgentJson,
  OWN_FILE,
  unifiedDiff,
} from "./model";
import { useAgentTests, useEvaluations, useEvaluationView } from "./queries";

const money = (n: number | null | undefined) => (n == null ? "–" : `$${n.toFixed(2)}`);

/** The agent and its variants, from the project's list of variants. */
function useGroup(projectId: string, agentId: string) {
  const projects = useProjects();
  const project = projects.data?.find((p) => p.id === projectId);
  const variants = project?.agentVariants ?? {};
  const original = variants[agentId] ?? agentId;
  const members = [
    original,
    ...Object.entries(variants)
      .filter(([, of]) => of === original)
      .map(([id]) => id)
      .sort(),
  ];
  const name = (id: string) => project?.manifest?.tools.find((t) => t.id === id)?.name ?? id;
  return { original, members, name };
}

/** The Agent tab's Evaluate: start a comparison, and past ones. */
export function EvaluatePanel({ projectId, agentId }: { projectId: string; agentId: string }) {
  const navigate = useNavigate();
  const { original, members, name } = useGroup(projectId, agentId);
  const tests = useAgentTests(projectId, agentId);
  const past = useEvaluations(projectId, agentId);
  const [agents, setAgents] = useState<string[] | null>(null);
  const [testIds, setTestIds] = useState<string[] | null>(null);
  const [concurrency, setConcurrency] = useState("2");
  const [estimate, setEstimate] = useState<Estimate | null>(null);
  const [starting, setStarting] = useState(false);
  const chosenAgents = agents ?? members;
  const allTests = tests.data?.tests ?? [];
  const chosenTests = testIds ?? allTests.map((t) => t.id);
  const toggle = (list: string[], id: string, on: boolean) =>
    on ? [...list, id] : list.filter((x) => x !== id);

  const askEstimate = () =>
    void ipc
      .estimateEvaluation(projectId, agentId, chosenAgents, chosenTests)
      .then(setEstimate)
      .catch((err: Error) =>
        toast("Couldn't estimate it", { description: err.message, variant: "error" }),
      );
  const start = async () => {
    setStarting(true);
    try {
      const e = await ipc.startEvaluation(
        projectId,
        agentId,
        chosenAgents,
        chosenTests,
        Number(concurrency),
      );
      void navigate(evaluationPath(projectId, e.id));
    } catch (err) {
      toast("Couldn't start it", { description: (err as Error).message, variant: "error" });
    } finally {
      setStarting(false);
      setEstimate(null);
    }
  };

  return (
    <section aria-label="Evaluate" className="flex max-w-[860px] flex-col gap-6">
      <p className="text-sm text-fg-muted">
        Compare {name(original)} and its variants on its tests: each runs every ticket, a few at a
        time. You then rate the reports without knowing which version wrote which. Make a variant
        with Duplicate as variant in Settings.
      </p>
      {allTests.length === 0 ? (
        <EmptyState
          icon={Scale}
          title="No tests yet"
          description="Add tests under Tests first: tickets with known answers to compare on."
        />
      ) : (
        <div className="flex flex-col gap-4 rounded-md border border-border p-4">
          <fieldset className="flex flex-col gap-2">
            <legend className="mb-1 text-sm font-medium text-fg">Versions to compare</legend>
            {members.map((id) => (
              <Choice
                key={id}
                label={`${name(id)}${id === original ? "" : " (variant)"}`}
                checked={chosenAgents.includes(id)}
                onChange={(on) => setAgents(toggle(chosenAgents, id, on))}
              />
            ))}
          </fieldset>
          <fieldset className="flex flex-col gap-2">
            <legend className="mb-1 text-sm font-medium text-fg">Tests</legend>
            {allTests.map((t) => (
              <Choice
                key={t.id}
                label={`${t.id} · ${t.client}${t.ticket ? ` · ${t.ticket}` : ""}`}
                checked={chosenTests.includes(t.id)}
                onChange={(on) => setTestIds(toggle(chosenTests, t.id, on))}
              />
            ))}
          </fieldset>
          <div className="flex flex-wrap items-center gap-3">
            <span className="text-sm text-fg">At a time</span>
            <Segmented
              aria-label="Runs at a time"
              value={concurrency}
              onValueChange={setConcurrency}
              options={["1", "2", "3", "4"].map((v) => ({ value: v, label: v }))}
            />
            <Button
              variant="primary"
              className="ml-auto"
              disabled={!chosenAgents.length || !chosenTests.length}
              onClick={askEstimate}
            >
              Compare…
            </Button>
          </div>
        </div>
      )}

      <section aria-label="Past comparisons" className="flex flex-col gap-2">
        <h3 className="text-sm font-medium text-fg">Past comparisons</h3>
        {(past.data ?? []).length === 0 ? (
          <p className="text-sm text-fg-muted">None yet.</p>
        ) : (
          <ul className="divide-y divide-border rounded-md border border-border bg-bg-subtle">
            {(past.data ?? []).map((e) => (
              <li key={e.id}>
                <Link
                  to={evaluationPath(projectId, e.id)}
                  className="focus-ring group flex items-center gap-4 px-4 py-2.5 hover:bg-bg-hover"
                >
                  <StatusDot
                    status={
                      e.status === "running"
                        ? "running"
                        : e.status === "stopped"
                          ? "stopped"
                          : "succeeded"
                    }
                    label={e.status === "finished" ? "Finished" : undefined}
                  />
                  <span className="text-xs text-fg-muted">{formatRelative(e.createdAt)}</span>
                  <span className="ml-auto text-xs text-fg-muted">
                    est. {money(e.estimatedCost)}
                  </span>
                  <ChevronRight className="size-4 text-fg-subtle" strokeWidth={1.5} />
                </Link>
              </li>
            ))}
          </ul>
        )}
      </section>

      <Dialog open={!!estimate} onOpenChange={(o) => !o && setEstimate(null)}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Start this comparison?</DialogTitle>
            <DialogDescription>
              {estimate?.runs} runs, {concurrency} at a time. They're real runs: they use your
              Claude account and read from the clients' Jira and repositories.
            </DialogDescription>
          </DialogHeader>
          <DialogBody className="flex flex-col gap-2 text-sm">
            <p className="text-fg">
              {estimate?.cost != null
                ? `About ${money(estimate.cost)}, from each version's runs so far.`
                : "The cost can't be estimated yet: a version below has never finished a run."}
            </p>
            <ul className="flex flex-col gap-1 text-xs text-fg-muted">
              {estimate?.agents.map((a) => (
                <li key={a.agentId}>
                  {name(a.agentId)}:{" "}
                  {a.averageCost != null
                    ? `${money(a.averageCost)} a run on average, from ${a.history}`
                    : "no finished runs yet"}
                </li>
              ))}
            </ul>
          </DialogBody>
          <DialogFooter>
            <Button onClick={() => setEstimate(null)}>Cancel</Button>
            <Button variant="primary" disabled={starting} onClick={() => void start()}>
              Start {estimate?.runs} runs
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </section>
  );
}

function Choice({
  label,
  checked,
  onChange,
}: {
  label: string;
  checked: boolean;
  onChange: (on: boolean) => void;
}) {
  const id = useId();
  return (
    <div className="flex items-center gap-2">
      <Checkbox id={id} checked={checked} onCheckedChange={(c) => onChange(c === true)} />
      <label htmlFor={id} className="text-sm text-fg-muted">
        {label}
      </label>
    </div>
  );
}

export function EvaluationCrumb() {
  return (
    <span data-tauri-drag-region className="font-medium text-fg">
      Comparison
    </span>
  );
}

/** One comparison: results by version and test, and the blind review. */
export function EvaluationPage() {
  const { projectId = "", id = "" } = useParams();
  const view = useEvaluationView(id);
  if (view.isPending) {
    return (
      <Page title="Comparison">
        <Skeleton className="h-64 w-full" />
      </Page>
    );
  }
  if (view.error) {
    return (
      <Page title="Comparison">
        <p className="text-sm text-error">Couldn't read it: {view.error.message}</p>
      </Page>
    );
  }
  return (
    <EvaluationBody projectId={projectId} view={view.data} onChange={() => void view.refetch()} />
  );
}

function EvaluationBody({
  projectId,
  view,
  onChange,
}: {
  projectId: string;
  view: EvaluationView;
  onChange: () => void;
}) {
  const { name } = useGroup(projectId, view.agentId);
  const results = agentResults(view.pairs);
  const [promoting, setPromoting] = useState<string | null>(null);
  return (
    <Page
      title={`Comparison of ${name(view.agentId)}`}
      description={`Started ${formatRelative(view.createdAt)} · estimated ${money(view.estimatedCost)} · ${view.concurrency} at a time`}
      actions={
        view.status === "running" && (
          <Button
            size="sm"
            variant="destructive-ghost"
            onClick={() => void ipc.stopEvaluation(view.id).then(onChange)}
          >
            Stop starting runs
          </Button>
        )
      }
    >
      <Tabs defaultValue="results" className="flex flex-col gap-6">
        <TabsList>
          <TabsTrigger value="results">Results</TabsTrigger>
          <TabsTrigger value="review">Blind review</TabsTrigger>
        </TabsList>
        <TabsContent value="results" className="flex flex-col gap-8">
          <section aria-label="By version" className="flex flex-col gap-2">
            <table className="w-full text-[13px]">
              <thead className="text-left text-xs text-fg-muted">
                <tr className="border-b border-border">
                  <th className="py-2 font-normal">Version</th>
                  <th className="font-normal">Done</th>
                  <th className="font-normal">Rating</th>
                  <th className="font-normal">Fields matched</th>
                  <th className="font-normal">Cost</th>
                  <th className="font-normal">A run</th>
                  <th className="font-normal">Time</th>
                  <th className="font-normal">Refused</th>
                  <th />
                </tr>
              </thead>
              <tbody>
                {results.map((r) => (
                  <tr key={r.agentId} className="border-b border-border">
                    <td className="py-2 text-fg">{name(r.agentId)}</td>
                    <td className="font-mono">
                      {r.finished}/{r.total}
                      {r.failed > 0 && <span className="text-error"> ({r.failed} failed)</span>}
                    </td>
                    <td className="font-mono">
                      {r.averageRating != null ? `${r.averageRating.toFixed(1)} / 5` : "–"}
                      <span className="text-fg-subtle"> ({r.rated})</span>
                    </td>
                    <td className="font-mono">
                      {r.fieldsChecked ? `${r.fieldsMatched}/${r.fieldsChecked}` : "–"}
                    </td>
                    <td className="font-mono">{money(r.cost)}</td>
                    <td className="font-mono">{money(r.averageCost)}</td>
                    <td className="font-mono">
                      {r.averageSeconds != null ? `${Math.round(r.averageSeconds)}s` : "–"}
                    </td>
                    <td className={cn("font-mono", r.refusals > 0 && "text-error")}>
                      {r.refusals}
                    </td>
                    <td className="text-right">
                      {r.agentId === view.agentId ? (
                        <Badge variant="success">For clients</Badge>
                      ) : (
                        <Button size="sm" onClick={() => setPromoting(r.agentId)}>
                          Use for clients
                        </Button>
                      )}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
            <p className="text-xs text-fg-subtle">
              Fields matched compares each report's fields with the test's expected answer, ignoring
              case; free-text fields rarely match word for word, so read those in the review. Use
              for clients puts a variant's files into {name(view.agentId)}, after a diff, so
              schedules and the menu bar run it.
            </p>
          </section>
          <section aria-label="By test" className="flex flex-col gap-2">
            <h3 className="text-sm font-medium text-fg">By test</h3>
            <ul className="flex flex-col gap-2">
              {[...new Set(view.pairs.map((p) => p.test.id))].map((testId) => {
                const own = view.pairs.filter((p) => p.test.id === testId);
                const t = own[0].test;
                return (
                  <li key={testId} className="rounded-md border border-border px-4 py-2.5">
                    <span className="text-sm text-fg">
                      {t.id} · {t.client}
                      {t.ticket ? ` · ${t.ticket}` : ""}
                    </span>
                    <ul className="mt-1 flex flex-col gap-1">
                      {own.map((p) => (
                        <PairLine key={p.position} pair={p} name={name(p.agentId)} />
                      ))}
                    </ul>
                  </li>
                );
              })}
            </ul>
          </section>
        </TabsContent>
        <TabsContent value="review">
          <BlindReview view={view} name={name} onRated={onChange} />
        </TabsContent>
      </Tabs>
      {promoting && (
        <PromoteDialog
          projectId={projectId}
          original={view.agentId}
          variant={promoting}
          name={name}
          onClose={() => setPromoting(null)}
        />
      )}
    </Page>
  );
}

function PairLine({ pair, name }: { pair: PairView; name: string }) {
  const status = (
    ["queued", "running", "succeeded", "failed", "cancelled", "lost"].includes(pair.status)
      ? pair.status
      : pair.status === "waiting"
        ? "idle"
        : "failed"
  ) as Status;
  return (
    <li className="flex flex-wrap items-center gap-3 text-xs text-fg-muted">
      <StatusDot
        status={status}
        label={pair.status === "waiting" ? "Waiting" : undefined}
        className="w-28 text-xs"
      />
      <span className="w-48 truncate text-fg">{name}</span>
      <span className="font-mono">{money(pair.costUsd)}</span>
      {pair.fields.map((f) => (
        <span
          key={f.field}
          className={f.matches ? "text-success" : "text-fg-muted"}
          title={`Expected ${f.expected}, got ${f.got ?? "nothing"}`}
        >
          {f.field} {f.matches ? "✓" : "✗"}
        </span>
      ))}
      {pair.rating != null && <span className="font-mono">rated {pair.rating}</span>}
      {pair.error && <span className="text-error">{pair.error}</span>}
      {pair.runId && (
        <Link to={`/runs/${pair.runId}`} className="ml-auto">
          Open run
        </Link>
      )}
    </li>
  );
}

/**
 * Each test's reports side by side, labelled A, B, C in a fixed shuffle, so
 * nobody knows which version wrote which until every report of the test is
 * rated.
 */
function BlindReview({
  view,
  name,
  onRated,
}: {
  view: EvaluationView;
  name: (id: string) => string;
  onRated: () => void;
}) {
  const testIds = [...new Set(view.pairs.map((p) => p.test.id))];
  const [testId, setTestId] = useState(testIds[0]);
  const own = useMemo(
    () =>
      blindOrder(
        `${view.id}/${testId}`,
        view.pairs.filter((p) => p.test.id === testId && p.hasReport),
      ),
    [view, testId],
  );
  const revealed = own.length > 0 && own.every((p) => p.rating != null);
  const test = view.pairs.find((p) => p.test.id === testId)?.test;

  return (
    <section aria-label="Blind review" className="flex flex-col gap-4">
      <Segmented
        aria-label="Test"
        value={testId}
        onValueChange={setTestId}
        options={testIds.map((t) => ({ value: t, label: t }))}
      />
      {test && (
        <p className="text-sm text-fg-muted">
          {test.client}
          {test.ticket ? ` · ${test.ticket}` : ""}
          {Object.entries(test.expected).filter(([, v]) => v.trim()).length > 0 && (
            <>
              {" · expected "}
              {Object.entries(test.expected)
                .filter(([, v]) => v.trim())
                .map(([k, v]) => `${k}: ${v}`)
                .join(", ")}
            </>
          )}
          {test.note ? ` · ${test.note}` : ""}
        </p>
      )}
      {own.length === 0 ? (
        <p className="text-sm text-fg-muted">No reports for this test yet.</p>
      ) : (
        <div className="grid grid-cols-[repeat(auto-fit,minmax(320px,1fr))] gap-4">
          {own.map((p, i) => (
            <ReviewCard
              key={p.position}
              evaluationId={view.id}
              pair={p}
              label={`Report ${String.fromCharCode(65 + i)}`}
              reveal={revealed ? name(p.agentId) : null}
              onRated={onRated}
            />
          ))}
        </div>
      )}
    </section>
  );
}

function ReviewCard({
  evaluationId,
  pair,
  label,
  reveal,
  onRated,
}: {
  evaluationId: string;
  pair: PairView;
  label: string;
  reveal: string | null;
  onRated: () => void;
}) {
  const report = useQuery({
    queryKey: ["runs", "report", pair.runId],
    queryFn: () => ipc.runReport(pair.runId!),
    enabled: !!pair.runId,
  });
  const [note, setNote] = useState(pair.note ?? "");
  const rate = (score: number) =>
    void ipc
      .rateRun(evaluationId, pair.runId!, score, note.trim() || null)
      .then(onRated)
      .catch((err: Error) =>
        toast("Couldn't save the rating", { description: err.message, variant: "error" }),
      );
  return (
    <article
      aria-label={label}
      className="flex flex-col gap-3 rounded-md border border-border bg-bg-subtle p-4"
    >
      <header className="flex items-center justify-between">
        <span className="text-sm font-medium text-fg">{label}</span>
        {reveal && <Badge>{reveal}</Badge>}
      </header>
      <div className="max-h-[50vh] overflow-y-auto">
        {report.data ? <Markdown text={report.data.text} /> : <Skeleton className="h-24 w-full" />}
      </div>
      <div className="flex flex-col gap-2 border-t border-border pt-3">
        <div role="group" aria-label={`Rate ${label}`} className="flex items-center gap-1">
          {[1, 2, 3, 4, 5].map((n) => (
            <button
              key={n}
              type="button"
              aria-pressed={pair.rating === n}
              aria-label={`${n} out of 5`}
              onClick={() => rate(n)}
              className={cn(
                "focus-ring size-8 rounded-sm border border-border font-mono text-sm text-fg-muted hover:border-border-strong hover:text-fg",
                pair.rating === n && "border-fg bg-bg-hover text-fg",
              )}
            >
              {n}
            </button>
          ))}
          {pair.rating != null && <Check className="ml-2 size-4 text-success" strokeWidth={1.5} />}
        </div>
        <Input
          aria-label={`Note on ${label}`}
          placeholder="Why (optional, saved with the rating)"
          value={note}
          onChange={(e) => setNote(e.target.value)}
        />
      </div>
    </article>
  );
}

/**
 * Use for clients: the variant's own files put into the original, after a
 * diff, so schedules and the menu bar run the winner under the original's id.
 */
function PromoteDialog({
  projectId,
  original,
  variant,
  name,
  onClose,
}: {
  projectId: string;
  original: string;
  variant: string;
  name: (id: string) => string;
  onClose: () => void;
}) {
  const plan = useQuery({
    queryKey: ["promote", projectId, original, variant],
    queryFn: async () => {
      const [to, from] = await Promise.all([
        ipc.agentFiles(projectId, original),
        ipc.agentFiles(projectId, variant),
      ]);
      if (!from.def || !to.def) throw new Error("One of the agent.json files can't be read.");
      const def = { ...from.def, name: to.def.name, description: to.def.description };
      delete (def as { variantOf?: string }).variantOf;
      const changes: (AgentChange & { before: string | null })[] = [];
      const current = new Map(to.files.map((f) => [f.path, f]));
      const json = formatAgentJson(def);
      const was = current.get("agent.json");
      if (was?.text !== json) {
        changes.push({
          path: "agent.json",
          version: was?.version ?? "missing",
          text: json,
          before: was?.text ?? null,
        });
      }
      for (const f of from.files.filter((f) => OWN_FILE(f.path) && f.path !== "agent.json")) {
        const now = current.get(f.path);
        if (now?.text !== f.text) {
          changes.push({
            path: f.path,
            version: now?.version ?? "missing",
            text: f.text,
            before: now?.text ?? null,
          });
        }
      }
      for (const f of to.files.filter(
        (f) => OWN_FILE(f.path) && f.path !== "agent.json" && f.path !== "SKILL.md",
      )) {
        if (!from.files.some((g) => g.path === f.path)) {
          changes.push({ path: f.path, version: f.version, text: null, before: f.text });
        }
      }
      return changes;
    },
  });
  const [saving, setSaving] = useState(false);
  const save = async () => {
    if (!plan.data) return;
    setSaving(true);
    try {
      await ipc.saveAgentFiles(
        projectId,
        original,
        plan.data.map(({ path, version, text }) => ({ path, version, text })),
      );
      toast(`${name(original)} now runs as ${name(variant)}`, { variant: "success" });
      onClose();
    } catch (err) {
      toast("Couldn't save it", { description: (err as Error).message, variant: "error" });
    } finally {
      setSaving(false);
    }
  };
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="max-w-3xl">
        <DialogHeader>
          <DialogTitle>Use {name(variant)} for clients?</DialogTitle>
          <DialogDescription>
            Its settings, skill, sub-agents and extra skills go into {name(original)}, keeping{" "}
            {name(original)}'s name and id, so its schedules and the menu bar run it. The variant
            stays as it is; delete it from its Settings once you're happy.
          </DialogDescription>
        </DialogHeader>
        <DialogBody className="max-h-[60vh] overflow-y-auto">
          {plan.isPending ? (
            <Skeleton className="h-40 w-full" />
          ) : plan.error ? (
            <p className="text-sm text-error">{plan.error.message}</p>
          ) : plan.data.length === 0 ? (
            <p className="text-sm text-fg-muted">They're already the same.</p>
          ) : (
            <DiffView
              diff={plan.data.map((c) => unifiedDiff(c.path, c.before, c.text)).join("\n")}
            />
          )}
        </DialogBody>
        <DialogFooter>
          <Button onClick={onClose}>Cancel</Button>
          <Button
            variant="primary"
            disabled={!plan.data?.length || saving}
            onClick={() => void save()}
          >
            Use for clients
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
