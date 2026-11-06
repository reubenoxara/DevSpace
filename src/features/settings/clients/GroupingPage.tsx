import { useEffect, useState } from "react";
import { Link, useNavigate } from "react-router";
import { useQueryClient } from "@tanstack/react-query";
import { CircleAlert, FolderTree, RefreshCw } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { EmptyState } from "@/components/ui/empty-state";
import { Input } from "@/components/ui/input";
import { Page } from "@/components/ui/page";
import { Skeleton } from "@/components/ui/skeleton";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import { toast } from "@/components/ui/toast-store";
import { IpcError, type GroupChoice, type GroupingPlan } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { clientNameProblem } from "./names";
import { useGroupClients, useGroupingPlan } from "./queries";

/** How long typing pauses before the preview is read again. */
const PREVIEW_DELAY_MS = 300;

/** Settings › Clients › Group: Phase 16's flat files into clients, in one step. */
export function GroupingPage() {
  const suggested = useGroupingPlan(null);
  return (
    <Page
      title="Group into clients"
      description="Pick the client each repo belongs to. What a client's repos all share is kept once on the client, and your logins move to Settings › Connectors. Only names are shown here, never values."
    >
      {suggested.isPending ? (
        <Skeleton className="h-64 w-full" />
      ) : suggested.error ? (
        <p className="text-sm text-error">Couldn't read the clients: {suggested.error.message}</p>
      ) : !suggested.data.needed ? (
        <EmptyState
          icon={FolderTree}
          title="Nothing to group"
          description={
            <>
              Every repo is in a client already. <Link to="/settings">Back to Settings</Link>
            </>
          }
        />
      ) : (
        <GroupingForm suggested={suggested.data} />
      )}
    </Page>
  );
}

function useDebounced<T>(value: T, ms: number): T {
  const [debounced, setDebounced] = useState(value);
  useEffect(() => {
    const timer = setTimeout(() => setDebounced(value), ms);
    return () => clearTimeout(timer);
  }, [value, ms]);
  return debounced;
}

function GroupingForm({ suggested }: { suggested: GroupingPlan }) {
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const group = useGroupClients();
  const [stale, setStale] = useState(false);
  const [names, setNames] = useState<Record<string, string>>(() =>
    Object.fromEntries(suggested.repos.map((r) => [r.name, r.client])),
  );

  const choices: GroupChoice[] = suggested.repos.map((r) => ({
    repo: r.name,
    client: (names[r.name] ?? "").trim(),
  }));
  const key = JSON.stringify(choices);
  const debouncedKey = useDebounced(key, PREVIEW_DELAY_MS);
  const debounced = JSON.parse(debouncedKey) as GroupChoice[];
  const fieldProblems = choices.flatMap((c) =>
    c.client === "" ? [`${c.repo} needs a client.`] : clientNameProblem(c.client) ? [c.repo] : [],
  );
  // Only ask for a preview the store could accept.
  const preview = useGroupingPlan(fieldProblems.length === 0 ? debounced : null);
  const plan = preview.data ?? suggested;
  const current =
    fieldProblems.length === 0 &&
    key === debouncedKey &&
    !!preview.data &&
    !preview.isPlaceholderData;
  const repoOf = new Map(plan.repos.map((r) => [r.name, r]));

  const submit = () =>
    group.mutate(
      { fingerprint: plan.fingerprint, choices },
      {
        onSuccess: (r) => {
          toast("Grouped into clients", {
            description: `${r.repos} ${r.repos === 1 ? "repo" : "repos"} now in ${
              r.created.length > 0 ? r.created.join(", ") : "their clients"
            }. The old files are in the Trash.`,
            variant: "success",
          });
          navigate("/settings");
        },
        onError: (err) => {
          if (err instanceof IpcError && err.error.kind === "conflict") setStale(true);
          else toast("Couldn't group them", { description: err.message, variant: "error" });
        },
      },
    );

  return (
    <div className="flex flex-col gap-8">
      {stale && (
        <div
          role="alert"
          className="flex items-center gap-3 rounded-sm border border-error/40 bg-error/5 px-3 py-2 text-sm text-error"
        >
          <span className="flex-1">
            A file in the store changed since this was read, so nothing moved. Read it again and
            check the preview.
          </span>
          <Button
            size="sm"
            onClick={() => {
              setStale(false);
              void queryClient.invalidateQueries({ queryKey: ["clients", "grouping"] });
            }}
          >
            <RefreshCw strokeWidth={1.5} />
            Read again
          </Button>
        </div>
      )}

      <section aria-label="Repos" className="flex flex-col gap-2">
        <h2 className="text-base font-semibold tracking-tight">Repos</h2>
        <Table aria-label="Repos to group">
          <TableHeader>
            <TableRow className="hover:bg-transparent">
              <TableHead className="w-48">Repo</TableHead>
              <TableHead className="w-56">Client</TableHead>
              <TableHead>Moves to the client</TableHead>
              <TableHead>Keeps</TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            {suggested.repos.map((r) => {
              const value = names[r.name] ?? "";
              const problem = clientNameProblem(value.trim());
              const shown = repoOf.get(r.name);
              return (
                <TableRow key={r.name} className="hover:bg-transparent">
                  <TableCell className="align-top font-mono text-fg">
                    <span className="block pt-1.5">{r.name}</span>
                  </TableCell>
                  <TableCell className="align-top">
                    <Input
                      aria-label={`Client for ${r.name}`}
                      value={value}
                      onChange={(e) => setNames((prev) => ({ ...prev, [r.name]: e.target.value }))}
                      aria-invalid={!!problem || value.trim() === ""}
                      className="font-mono text-xs aria-invalid:border-error/60"
                    />
                    {problem && <p className="mt-1 text-xs text-error">{problem}</p>}
                  </TableCell>
                  <TableCell className="align-top">
                    <Keys keys={shown?.toClient ?? []} />
                  </TableCell>
                  <TableCell className="align-top">
                    <Keys keys={shown?.keeps ?? []} />
                  </TableCell>
                </TableRow>
              );
            })}
          </TableBody>
        </Table>
      </section>

      <section
        aria-label="Preview"
        aria-busy={!current}
        className={cn("flex flex-col gap-3 transition-opacity", !current && "opacity-60")}
      >
        <h2 className="text-base font-semibold tracking-tight">What it makes</h2>
        <div className="grid grid-cols-1 gap-3 md:grid-cols-2">
          {plan.clients.map((c) => (
            <Card key={c.name} role="region" aria-label={`Client ${c.name}`}>
              <CardHeader className="flex flex-row items-center gap-2">
                <CardTitle>{c.name}</CardTitle>
                <Badge variant={c.exists ? "default" : "accent"}>
                  {c.exists ? "Already a client" : "New client"}
                </Badge>
              </CardHeader>
              <CardContent className="flex flex-col gap-2 text-[13px]">
                <Line label="Repos" keys={c.repos} />
                <Line label="Kept once here" keys={c.sharedByRepos} />
                <Line label="From the shared settings" keys={c.fromShared} />
              </CardContent>
            </Card>
          ))}
        </div>
        <Card role="region" aria-label="Your logins">
          <CardContent className="py-3 text-[13px]">
            <Line label="To your logins" keys={plan.toLogins} />
            <p className="mt-1 text-xs text-fg-subtle">
              A repo's login that's the same as yours is dropped from it; a different one stays as
              its own.
            </p>
          </CardContent>
        </Card>
      </section>

      {plan.problems.length > 0 && current && (
        <div
          role="alert"
          className="flex flex-col gap-1 rounded-sm border border-error/40 bg-error/5 px-3 py-2 text-sm text-error"
        >
          {plan.problems.map((p) => (
            <span key={p} className="flex items-start gap-2">
              <CircleAlert className="mt-0.5 size-4 shrink-0" strokeWidth={1.5} />
              {p}
            </span>
          ))}
        </div>
      )}

      <div className="sticky bottom-0 flex h-14 items-center justify-between gap-4 border-t border-border bg-bg py-3">
        <span className="text-xs text-fg-subtle">
          {fieldProblems.length > 0
            ? "Give every repo a valid client name."
            : "Nothing is moved until you group. The old files go to the Trash afterwards."}
        </span>
        <Button
          variant="primary"
          disabled={
            !current || plan.problems.length > 0 || group.isPending || stale || preview.isFetching
          }
          onClick={submit}
        >
          Group
        </Button>
      </div>
    </div>
  );
}

function Keys({ keys }: { keys: string[] }) {
  if (keys.length === 0) return <span className="block pt-1.5 text-xs text-fg-subtle">—</span>;
  return (
    <span className="flex flex-wrap gap-1 pt-1">
      {keys.map((k) => (
        <code key={k} className="font-mono text-xs text-fg-muted">
          {k}
        </code>
      ))}
    </span>
  );
}

function Line({ label, keys }: { label: string; keys: string[] }) {
  return (
    <div className="flex gap-3">
      <span className="w-44 shrink-0 text-fg-muted">{label}</span>
      {keys.length === 0 ? (
        <span className="text-fg-subtle">—</span>
      ) : (
        <span className="min-w-0 font-mono text-xs break-words text-fg">{keys.join(", ")}</span>
      )}
    </div>
  );
}
