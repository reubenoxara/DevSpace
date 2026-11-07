import { useId, useState, type FormEvent } from "react";
import { Link } from "react-router";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogBody,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input, Label } from "@/components/ui/input";
import { toast } from "@/components/ui/toast-store";
import { connectorPath } from "@/features/settings/connectors/paths";
import type { ClientView, ConnectorStatus, EnvChange } from "@/lib/ipc";
import { repoPath } from "./names";
import { useSaveView } from "./queries";

/**
 * A client's Connectors: each service its repos are connected to, which
 * repos, and the settings they share (the Jira site, Sigrid's customer).
 * Services are added on a repo's page.
 */
export function ClientConnectors({ view }: { view: ClientView }) {
  const name = view.name ?? "";
  const [editing, setEditing] = useState<ConnectorStatus | null>(null);
  const used = view.connectors
    .map((c) => ({
      c,
      repos: view.repos
        .filter((r) => r.connectors.some((x) => x.service === c.service && x.connected))
        .map((r) => r.name),
    }))
    .filter((u) => u.repos.length > 0);
  const own = new Map(view.vars.map((v) => [v.key, v]));

  return (
    <section aria-label="Connectors" className="flex flex-col gap-2">
      <h2 className="text-base font-semibold tracking-tight">Connectors</h2>
      <p className="text-sm text-fg-muted">
        What {name}'s repos read, and the settings they share. Add a service on a repo's page; your
        logins are in <Link to="/settings/connectors">Settings › Connectors</Link>.
      </p>
      {used.length === 0 ? (
        <p className="text-sm text-fg-muted">None of its repos is connected to anything yet.</p>
      ) : (
        <ul className="divide-y divide-border rounded-md border border-border bg-bg-subtle">
          {used.map(({ c, repos }) => {
            return (
              <li key={c.service} aria-label={c.name} className="flex flex-col gap-1.5 px-4 py-2.5">
                <div className="flex items-center gap-3">
                  <Link to={connectorPath(c.service)} className="w-24 text-sm font-medium">
                    {c.name}
                  </Link>
                  <span className="flex flex-1 flex-wrap gap-1">
                    {repos.map((r) => (
                      <Link key={r} to={repoPath(name, r)}>
                        <Badge className="font-mono">{r}</Badge>
                      </Link>
                    ))}
                  </span>
                  {c.clientKeys.length > 0 && (
                    <Button size="sm" aria-label={`Edit ${c.name}`} onClick={() => setEditing(c)}>
                      Edit
                    </Button>
                  )}
                </div>
                {c.clientKeys.length > 0 && (
                  <dl className="flex flex-wrap gap-x-5 gap-y-1 pl-27 text-xs">
                    {c.clientKeys.map((k) => {
                      const v = own.get(k.key);
                      const shown = v?.secret ? v.hint : v?.value;
                      return (
                        <div key={k.key} className="flex gap-1.5">
                          <dt className="font-mono text-fg-muted">{k.key}</dt>
                          <dd className={shown ? "font-mono text-fg-subtle" : "text-warning"}>
                            {shown || "Not set"}
                          </dd>
                        </div>
                      );
                    })}
                  </dl>
                )}
              </li>
            );
          })}
        </ul>
      )}
      {editing && <SharedDialog view={view} connector={editing} onClose={() => setEditing(null)} />}
    </section>
  );
}

/** Edits the settings a service's repos share on the client. */
function SharedDialog({
  view,
  connector: c,
  onClose,
}: {
  view: ClientView;
  connector: ConnectorStatus;
  onClose: () => void;
}) {
  const id = useId();
  const name = view.name ?? "";
  const save = useSaveView("client", name);
  const initial = Object.fromEntries(
    c.clientKeys.map((k) => {
      const v = view.vars.find((x) => x.key === k.key);
      return [k.key, v && !v.secret ? (v.value ?? "") : ""];
    }),
  );
  const [values, setValues] = useState<Record<string, string>>(initial);
  const changes: EnvChange[] = c.clientKeys.flatMap((k): EnvChange[] => {
    const value = values[k.key] ?? "";
    if (value === initial[k.key] || (k.secret && value === "")) return [];
    return [{ kind: "set", key: k.key, value }];
  });

  const submit = (e: FormEvent) => {
    e.preventDefault();
    save.mutate(
      { version: view.version, changes },
      {
        onSuccess: () => {
          toast(`Saved ${name}'s ${c.name} settings`, { variant: "success" });
          onClose();
        },
        onError: (err) => toast("Couldn't save", { description: err.message, variant: "error" }),
      },
    );
  };

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="max-w-lg">
        <form onSubmit={submit} className="flex flex-col">
          <DialogHeader>
            <DialogTitle>
              {c.name} for {name}
            </DialogTitle>
            <DialogDescription>
              Shared by every {name} repo connected to {c.name}. A repo's own value wins.
            </DialogDescription>
          </DialogHeader>
          <DialogBody className="flex flex-col gap-4">
            {c.clientKeys.map((k) => (
              <div key={k.key} className="flex flex-col gap-1.5">
                <Label htmlFor={`${id}-${k.key}`}>
                  <span className="font-mono">{k.key}</span>
                </Label>
                <Input
                  id={`${id}-${k.key}`}
                  type={k.secret ? "password" : "text"}
                  autoComplete="off"
                  spellCheck={false}
                  className="font-mono"
                  value={values[k.key] ?? ""}
                  onChange={(e) => setValues((v) => ({ ...v, [k.key]: e.target.value }))}
                />
                <span className="text-xs text-fg-subtle">{k.description}</span>
              </div>
            ))}
          </DialogBody>
          <DialogFooter>
            <Button type="button" onClick={onClose}>
              Cancel
            </Button>
            <Button
              type="submit"
              variant="primary"
              disabled={changes.length === 0 || save.isPending}
            >
              Save
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
