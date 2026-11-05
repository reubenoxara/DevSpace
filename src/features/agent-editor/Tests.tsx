import { useId, useState } from "react";
import { FlaskConical, Plus, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";
import { Input } from "@/components/ui/input";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Skeleton } from "@/components/ui/skeleton";
import { TagInput } from "@/components/ui/tag-input";
import { toast } from "@/components/ui/toast-store";
import type { AgentDef, TestCase, TestSet } from "@/lib/ipc";
import { nextTestId } from "./model";
import { useAgentTests, useSaveAgentTests } from "./queries";

/**
 * The Agent tab's Tests: the agent's test tickets, each with what a good
 * report says. Kept in its git-ignored out/ (client data); a variant uses
 * its original's.
 */
export function TestsPanel({
  projectId,
  agentId,
  def,
  clients,
}: {
  projectId: string;
  agentId: string;
  def: AgentDef;
  clients: string[];
}) {
  const query = useAgentTests(projectId, agentId);
  if (query.isPending) return <Skeleton className="h-40 w-full" />;
  if (query.error) {
    return <p className="text-sm text-error">Couldn't read the tests: {query.error.message}</p>;
  }
  return (
    <TestsEditor
      key={query.data.version}
      projectId={projectId}
      agentId={agentId}
      def={def}
      clients={clients}
      set={query.data}
    />
  );
}

function TestsEditor({
  projectId,
  agentId,
  def,
  clients,
  set,
}: {
  projectId: string;
  agentId: string;
  def: AgentDef;
  clients: string[];
  set: TestSet;
}) {
  const save = useSaveAgentTests(projectId, agentId);
  const [tests, setTests] = useState<TestCase[]>(set.tests);
  const changed = JSON.stringify(tests) !== JSON.stringify(set.tests);
  const update = (i: number, patch: Partial<TestCase>) =>
    setTests((ts) => ts.map((t, n) => (n === i ? { ...t, ...patch } : t)));

  return (
    <section aria-label="Tests" className="flex max-w-[860px] flex-col gap-4">
      <p className="text-sm text-fg-muted">
        Tickets to compare versions on, each with what a good report says. Closed tickets whose real
        cause or size you know make the best tests.{" "}
        {set.agentId !== agentId && <>They're {set.agentId}'s: its variants share them. </>}
        Kept on this Mac only, in <span className="font-mono text-xs">{set.displayFile}</span>.
      </p>
      {tests.length === 0 ? (
        <EmptyState
          icon={FlaskConical}
          title="No tests yet"
          description="Add 3 to 5 tickets with known answers to compare versions on."
        />
      ) : (
        <ol className="flex flex-col gap-3">
          {tests.map((t, i) => (
            <TestRow
              key={t.id}
              test={t}
              def={def}
              clients={clients}
              onChange={(patch) => update(i, patch)}
              onRemove={() => setTests((ts) => ts.filter((_, n) => n !== i))}
            />
          ))}
        </ol>
      )}
      <div className="flex items-center justify-between gap-4 border-t border-border pt-3">
        <Button
          size="sm"
          onClick={() =>
            setTests((ts) => [
              ...ts,
              {
                id: nextTestId(ts),
                client: ts.at(-1)?.client ?? clients[0] ?? "",
                ticket: null,
                inputs: {},
                expected: {},
                checks: [],
                note: null,
              },
            ])
          }
        >
          <Plus strokeWidth={1.5} />
          Add test
        </Button>
        <span className="flex items-center gap-2">
          {changed && (
            <Button variant="ghost" onClick={() => setTests(set.tests)}>
              Discard
            </Button>
          )}
          <Button
            variant="primary"
            disabled={!changed || save.isPending}
            onClick={() =>
              save.mutate(
                { version: set.version, tests },
                {
                  onSuccess: () => toast("Saved the tests", { variant: "success" }),
                  onError: (err) =>
                    toast("Couldn't save the tests", {
                      description: err.message,
                      variant: "error",
                    }),
                },
              )
            }
          >
            Save tests
          </Button>
        </span>
      </div>
    </section>
  );
}

function TestRow({
  test,
  def,
  clients,
  onChange,
  onRemove,
}: {
  test: TestCase;
  def: AgentDef;
  clients: string[];
  onChange: (patch: Partial<TestCase>) => void;
  onRemove: () => void;
}) {
  const id = useId();
  const checksId = useId();
  return (
    <li
      aria-label={`Test ${test.id}`}
      className="flex flex-col gap-3 rounded-md border border-border bg-bg-subtle px-4 py-3"
    >
      <div className="flex flex-wrap items-center gap-3">
        <span className="font-mono text-xs text-fg-subtle">{test.id}</span>
        <Select value={test.client || undefined} onValueChange={(client) => onChange({ client })}>
          <SelectTrigger aria-label="Client" className="w-44">
            <SelectValue placeholder="Client" />
          </SelectTrigger>
          <SelectContent>
            {clients.map((c) => (
              <SelectItem key={c} value={c}>
                {c}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
        {def.context.ticket && (
          <Input
            aria-label="Ticket"
            placeholder="DE-3215"
            value={test.ticket ?? ""}
            onChange={(e) => onChange({ ticket: e.target.value.trim().toUpperCase() || null })}
            className="w-32 font-mono"
          />
        )}
        {def.inputs.map((input) => (
          <Input
            key={input.name}
            aria-label={input.label}
            placeholder={input.label}
            value={test.inputs[input.name] ?? ""}
            onChange={(e) => onChange({ inputs: { ...test.inputs, [input.name]: e.target.value } })}
            className="w-48"
          />
        ))}
        <Button
          variant="ghost"
          size="icon"
          aria-label={`Remove test ${test.id}`}
          className="ml-auto"
          onClick={onRemove}
        >
          <Trash2 strokeWidth={1.5} />
        </Button>
      </div>
      {def.reportFields.length > 0 && (
        <div className="grid grid-cols-[repeat(auto-fit,minmax(200px,1fr))] gap-3">
          {def.reportFields.map((field) => (
            <label key={field} className="flex flex-col gap-1">
              <span className="text-xs text-fg-muted">Expected {field}</span>
              <Input
                value={test.expected[field] ?? ""}
                placeholder="Leave empty to skip"
                onChange={(e) =>
                  onChange({ expected: { ...test.expected, [field]: e.target.value } })
                }
              />
            </label>
          ))}
        </div>
      )}
      <div className="flex flex-col gap-1">
        <label htmlFor={checksId} className="text-xs text-fg-muted">
          Checks a good report passes (for the judge)
        </label>
        <TagInput
          id={checksId}
          value={test.checks}
          onChange={(checks) => onChange({ checks })}
          placeholder="Names the component"
        />
      </div>
      <Input
        id={id}
        aria-label="Note"
        placeholder="Note: what you know about this ticket"
        value={test.note ?? ""}
        onChange={(e) => onChange({ note: e.target.value || null })}
      />
    </li>
  );
}
