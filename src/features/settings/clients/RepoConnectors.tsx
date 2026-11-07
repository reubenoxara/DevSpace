import { useId, useState, type FormEvent } from "react";
import { Link, useSearchParams } from "react-router";
import { Plus, Plug, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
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
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Input, Label } from "@/components/ui/input";
import { StatusDot } from "@/components/ui/status-dot";
import { toast } from "@/components/ui/toast-store";
import { connectorPath } from "@/features/settings/connectors/paths";
import type { ClientView, ConnectorStatus, EnvChange, KnownKey } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { sameName } from "./names";
import { useClients, useConnectRepo, useDisconnectRepo, useTestClientConnector } from "./queries";

/** The settings a status says are missing that are your own login, not the repo's or client's. */
function loginMissing(c: ConnectorStatus): string[] {
  const own = new Set([...c.repoKeys, ...c.clientKeys].map((k) => k.key));
  return c.missing.filter((k) => !own.has(k) && k !== "REPO_DIR");
}

/**
 * A repo's Connectors: the services runs on it may read, each added by the
 * user, with its settings, a test read, Edit and Remove.
 */
export function RepoConnectors({ view }: { view: ClientView }) {
  const name = view.name ?? "";
  const test = useTestClientConnector();
  const [params, setParams] = useSearchParams();
  const [results, setResults] = useState<Record<string, { ok: boolean; text: string }>>({});
  const [removing, setRemoving] = useState<ConnectorStatus | null>(null);
  const connected = view.connectors.filter((c) => c.connected);
  const others = view.connectors.filter((c) => !c.connected);
  // `?connect=<service>` (from a service's page) opens its dialog.
  const editingId = params.get("connect");
  const editing = view.connectors.find((c) => c.service === editingId) ?? null;
  const edit = (service: string | null) =>
    setParams(
      (p) => {
        const next = new URLSearchParams(p);
        if (service) next.set("connect", service);
        else next.delete("connect");
        return next;
      },
      { replace: true },
    );

  const runTest = (c: ConnectorStatus) =>
    test.mutate(
      { name, service: c.service },
      {
        onSuccess: (text) => setResults((r) => ({ ...r, [c.service]: { ok: true, text } })),
        onError: (err) =>
          setResults((r) => ({ ...r, [c.service]: { ok: false, text: err.message } })),
      },
    );

  return (
    <Card role="region" aria-label="Connectors">
      <CardHeader className="flex flex-row items-start justify-between gap-4">
        <div className="flex flex-col gap-1.5">
          <CardTitle>Connectors</CardTitle>
          <CardDescription>
            What runner agents may read for this repo. An agent's run reads only the services added
            here, and skips the rest with a line in its output. Your logins are in{" "}
            <Link to="/settings/connectors">Settings › Connectors</Link>.
          </CardDescription>
        </div>
        {others.length > 0 && (
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <Button size="sm">
                <Plus strokeWidth={1.5} />
                Add connector
              </Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end">
              {others.map((c) => (
                <DropdownMenuItem key={c.service} onSelect={() => edit(c.service)}>
                  <Plug strokeWidth={1.5} />
                  {c.name}
                </DropdownMenuItem>
              ))}
            </DropdownMenuContent>
          </DropdownMenu>
        )}
      </CardHeader>
      <CardContent className="flex flex-col divide-y divide-border">
        {connected.length === 0 && (
          <p className="text-sm text-fg-muted">
            Nothing yet: runs on {name} read no services. Add one to give its agents Jira, GitHub,
            Sigrid and the rest.
          </p>
        )}
        {connected.map((c) => {
          const result = results[c.service];
          const testing = test.isPending && test.variables.service === c.service;
          return (
            <div
              key={c.service}
              aria-label={c.name}
              className="flex flex-col gap-1 py-2.5 first:pt-0 last:pb-0"
            >
              <div className="flex items-center gap-4">
                <span className="w-28 text-sm font-medium">{c.name}</span>
                <span className="flex min-w-0 flex-1 items-center gap-3">
                  {c.ready ? (
                    <StatusDot status="succeeded" label="Set up" />
                  ) : (
                    <StatusDot
                      status="queued"
                      label={`Needs ${c.missing.join(", ")}`}
                      className="text-warning"
                    />
                  )}
                  {c.detail && (
                    <span className="truncate font-mono text-xs text-fg-subtle">{c.detail}</span>
                  )}
                </span>
                <Button
                  size="sm"
                  disabled={!c.ready || testing}
                  aria-label={`Test ${c.name}`}
                  onClick={() => runTest(c)}
                >
                  {testing ? "Testing…" : "Test"}
                </Button>
                {c.repoKeys.length + c.clientKeys.length > 0 && (
                  <Button size="sm" aria-label={`Edit ${c.name}`} onClick={() => edit(c.service)}>
                    Edit
                  </Button>
                )}
                <Button
                  size="icon-sm"
                  variant="ghost"
                  aria-label={`Remove ${c.name}`}
                  onClick={() => setRemoving(c)}
                >
                  <Trash2 strokeWidth={1.5} />
                </Button>
              </div>
              {result && (
                <p
                  role="status"
                  className={cn("pl-32 text-xs", result.ok ? "text-success" : "text-error")}
                >
                  {result.text}
                </p>
              )}
            </div>
          );
        })}
      </CardContent>
      {editing && (
        <ConnectDialog
          view={view}
          connector={editing}
          onDone={(ok) => {
            edit(null);
            // Try it straight away once it's connected and set up.
            if (ok) {
              const after = ok.connectors.find((c) => c.service === editing.service);
              if (after?.ready) runTest(after);
            }
          }}
        />
      )}
      {removing && (
        <RemoveDialog name={name} connector={removing} onClose={() => setRemoving(null)} />
      )}
    </Card>
  );
}

/** A key's value on this repo's page: its own, else its client's (or a hint for a secret). */
function current(view: ClientView, key: string, level: "repo" | "client") {
  const own = view.vars.find((v) => v.key === key);
  const inherited = view.inherited.find((v) => v.key === key);
  const v =
    level === "repo"
      ? own
      : view.kind === "repo"
        ? inherited?.from === "client"
          ? inherited
          : undefined
        : own;
  return { value: v && !v.secret ? (v.value ?? "") : "", hint: v?.secret ? v.hint : null };
}

/** Adds a service to the repo with its settings, or edits them. */
function ConnectDialog({
  view,
  connector: c,
  onDone,
}: {
  view: ClientView;
  connector: ConnectorStatus;
  onDone: (view: ClientView | null) => void;
}) {
  const id = useId();
  const name = view.name ?? "";
  const client = view.kind === "repo" ? view.client : null;
  const connect = useConnectRepo(name);
  const clients = useClients();
  const fields: { key: KnownKey; level: "repo" | "client" }[] = [
    ...c.repoKeys.map((key) => ({ key, level: "repo" as const })),
    ...c.clientKeys.map((key) => ({ key, level: "client" as const })),
  ];
  const initial = Object.fromEntries(
    fields.map((f) => [f.key.key, current(view, f.key.key, f.level).value]),
  );
  const [values, setValues] = useState<Record<string, string>>(initial);
  // Other repos of the same client, for a service with no settings of a repo's own.
  const siblings =
    client && c.repoKeys.length === 0
      ? (clients.data?.clients.find((x) => sameName(x.name, client))?.repos ?? []).filter(
          (r) =>
            !sameName(r.name, name) &&
            !r.connectors.some((s) => s.service === c.service && s.connected),
        )
      : [];
  const [also, setAlso] = useState<string[]>([]);
  const login = loginMissing(c);

  const changes = (level: "repo" | "client"): EnvChange[] =>
    // A repo with no client keeps the client's settings itself (the backend's call).
    fields
      .filter((f) => f.level === level)
      .flatMap((f): EnvChange[] => {
        const value = values[f.key.key] ?? "";
        if (value === initial[f.key.key]) return [];
        // A secret left empty keeps what's saved.
        if (f.key.secret && value === "") return [];
        return [{ kind: "set", key: f.key.key, value }];
      });

  const submit = (e: FormEvent) => {
    e.preventDefault();
    connect.mutate(
      { service: c.service, repo: changes("repo"), client: changes("client"), also },
      {
        onSuccess: (saved) => {
          toast(c.connected ? `Saved ${c.name}` : `Connected ${c.name} to ${name}`, {
            variant: "success",
          });
          onDone(saved);
        },
        onError: (err) =>
          toast(`Couldn't connect ${c.name}`, { description: err.message, variant: "error" }),
      },
    );
  };

  return (
    <Dialog open onOpenChange={(open) => !open && onDone(null)}>
      <DialogContent className="max-w-lg">
        <form onSubmit={submit} className="flex flex-col">
          <DialogHeader>
            <DialogTitle>
              {c.connected ? `${c.name} on ${name}` : `Connect ${c.name} to ${name}`}
            </DialogTitle>
            <DialogDescription>
              {c.connected
                ? `Runs on ${name} read ${c.name} with these settings.`
                : `Runs on ${name} will be able to read ${c.name}, for the agents that tick its reads.`}
            </DialogDescription>
          </DialogHeader>
          <DialogBody className="flex flex-col gap-4">
            {fields.map((f) => {
              const hint = current(view, f.key.key, f.level).hint;
              return (
                <div key={f.key.key} className="flex flex-col gap-1.5">
                  <Label htmlFor={`${id}-${f.key.key}`}>
                    <span className="font-mono">{f.key.key}</span>
                  </Label>
                  <Input
                    id={`${id}-${f.key.key}`}
                    type={f.key.secret ? "password" : "text"}
                    autoComplete="off"
                    spellCheck={false}
                    className="font-mono"
                    placeholder={hint ? `${hint} (leave empty to keep)` : undefined}
                    value={values[f.key.key] ?? ""}
                    onChange={(e) => setValues((v) => ({ ...v, [f.key.key]: e.target.value }))}
                  />
                  <span className="text-xs text-fg-subtle">
                    {f.key.description}
                    {f.level === "client" && client && `. Shared with ${client}'s other repos.`}
                  </span>
                </div>
              );
            })}
            {fields.length === 0 && (
              <p className="text-sm text-fg-muted">
                {c.service === "github"
                  ? "GitHub reads the repository REPO_DIR's clone points at, with your own gh login."
                  : `${c.name} needs nothing of the repo's own: it reads with your login.`}
              </p>
            )}
            {c.service === "github" && c.missing.includes("REPO_DIR") && (
              <p className="text-sm text-warning">Set REPO_DIR under Repository on this page.</p>
            )}
            {login.length > 0 && (
              <p className="text-sm text-warning">
                Your {c.name} login isn't set: add {login.join(", ")} in{" "}
                <Link to={connectorPath(c.service)}>Settings › Connectors › {c.name}</Link>.
              </p>
            )}
            {siblings.length > 0 && (
              <fieldset className="flex flex-col gap-2">
                <legend className="mb-1 text-sm text-fg-muted">Also add to</legend>
                {siblings.map((r) => (
                  <label key={r.name} className="flex items-center gap-2 text-sm">
                    <Checkbox
                      checked={also.includes(r.name)}
                      onCheckedChange={(on) =>
                        setAlso((a) => (on ? [...a, r.name] : a.filter((x) => x !== r.name)))
                      }
                    />
                    <span className="font-mono">{r.name}</span>
                  </label>
                ))}
              </fieldset>
            )}
          </DialogBody>
          <DialogFooter>
            <Button type="button" onClick={() => onDone(null)}>
              Cancel
            </Button>
            <Button type="submit" variant="primary" disabled={connect.isPending}>
              {c.connected ? "Save" : "Connect"}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

function RemoveDialog({
  name,
  connector: c,
  onClose,
}: {
  name: string;
  connector: ConnectorStatus;
  onClose: () => void;
}) {
  const remove = useDisconnectRepo(name);
  const [clear, setClear] = useState(false);
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="max-w-md">
        <DialogHeader>
          <DialogTitle>
            Remove {c.name} from {name}?
          </DialogTitle>
          <DialogDescription>
            Runs on {name} stop reading {c.name}. Agents that tick its reads skip them here, with a
            line in their output.
          </DialogDescription>
        </DialogHeader>
        {c.repoKeys.length > 0 && (
          <DialogBody>
            <label className="flex items-center gap-2 text-sm">
              <Checkbox checked={clear} onCheckedChange={(on) => setClear(on === true)} />
              Also clear its settings on {name} ({c.repoKeys.map((k) => k.key).join(", ")})
            </label>
          </DialogBody>
        )}
        <DialogFooter>
          <Button type="button" onClick={onClose}>
            Cancel
          </Button>
          <Button
            variant="destructive"
            disabled={remove.isPending}
            onClick={() =>
              remove.mutate(
                { service: c.service, clear },
                {
                  onSuccess: () => {
                    toast(`Removed ${c.name} from ${name}`, { variant: "success" });
                    onClose();
                  },
                  onError: (err) =>
                    toast("Couldn't remove it", { description: err.message, variant: "error" }),
                },
              )
            }
          >
            Remove
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
