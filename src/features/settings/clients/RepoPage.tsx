import { useId, useState } from "react";
import { Link, useNavigate, useParams } from "react-router";
import { FolderInput, PencilLine, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import {
  Dialog,
  DialogBody,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Label } from "@/components/ui/input";
import { Page } from "@/components/ui/page";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Skeleton } from "@/components/ui/skeleton";
import { StatusDot } from "@/components/ui/status-dot";
import { toast } from "@/components/ui/toast-store";
import type { ClientView, ConnectorStatus } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { ConfirmDialog, NameDialog } from "./dialogs";
import { GROUP_PATH, clientPath, repoPath, sameName } from "./names";
import {
  useClients,
  useDeleteRepo,
  useMoveRepo,
  useRenameRepo,
  useRepo,
  useTestClientConnector,
} from "./queries";
import { SettingsForm } from "./SettingsForm";

export function RepoCrumb() {
  const { repo = "" } = useParams();
  return (
    <span data-tauri-drag-region aria-current="page" className="font-medium text-fg">
      {repo}
    </span>
  );
}

/** `/settings/clients/<client>/<repo>`. */
export function RepoRoute() {
  const { repo = "" } = useParams();
  return <RepoPage name={repo} />;
}

/** A repo's settings, with what it gets from its client and your logins. */
export function RepoPage({ name }: { name: string }) {
  const query = useRepo(name);
  if (query.isPending) {
    return (
      <Page title={name}>
        <Skeleton className="h-64 w-full" />
      </Page>
    );
  }
  if (query.error) {
    return (
      <Page title={name}>
        <p className="text-sm text-error">Couldn't read it: {query.error.message}</p>
      </Page>
    );
  }
  return <RepoBody view={query.data} onReload={() => void query.refetch()} />;
}

function RepoBody({ view, onReload }: { view: ClientView; onReload: () => void }) {
  const name = view.name ?? "";
  const client = view.client ?? null;
  const [dialog, setDialog] = useState<"move" | "rename" | "delete" | null>(null);
  const close = (open: boolean) => {
    if (!open) setDialog(null);
  };

  return (
    <Page
      title={name}
      description={
        client ? (
          <>
            In <Link to={clientPath(client)}>{client}</Link>. Its own values win over {client}'s and
            your logins.
          </>
        ) : (
          <>
            Not in a client yet. <Link to={GROUP_PATH}>Group your repos into clients</Link> to share
            what they have in common.
          </>
        )
      }
      actions={
        <>
          {client && (
            <Button onClick={() => setDialog("move")}>
              <FolderInput strokeWidth={1.5} />
              Move
            </Button>
          )}
          <Button onClick={() => setDialog("rename")}>
            <PencilLine strokeWidth={1.5} />
            Rename
          </Button>
          <Button variant="destructive-ghost" onClick={() => setDialog("delete")}>
            <Trash2 strokeWidth={1.5} />
            Delete
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-8">
        <p className="font-mono text-xs text-fg-subtle">{view.displayPath}</p>
        <Connectors name={name} connectors={view.connectors} />
        {/* A new version (after a save or a reload) starts a fresh draft. */}
        <SettingsForm key={view.version} view={view} onReload={onReload} />
      </div>
      {dialog === "move" && client && (
        <MoveDialog name={name} client={client} onOpenChange={close} />
      )}
      {dialog === "rename" && <RenameRepoDialog view={view} onOpenChange={close} />}
      {dialog === "delete" && <DeleteRepoDialog view={view} onOpenChange={close} />}
    </Page>
  );
}

/** Which connectors have what they read with, each with a test read. */
function Connectors({ name, connectors }: { name: string; connectors: ConnectorStatus[] }) {
  const test = useTestClientConnector();
  const [results, setResults] = useState<Record<string, { ok: boolean; text: string }>>({});
  return (
    <Card role="region" aria-label="Connectors">
      <CardHeader>
        <CardTitle>Connectors</CardTitle>
        <CardDescription>
          What runner agents can read for this repo. A test makes one harmless read with the saved
          settings. Your logins are in <Link to="/settings/connectors">Settings › Connectors</Link>.
        </CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col divide-y divide-border">
        {connectors.map((c) => {
          const result = results[c.service];
          return (
            <div key={c.service} className="flex flex-col gap-1 py-2.5 first:pt-0 last:pb-0">
              <div className="flex items-center gap-4">
                <span className="w-28 text-sm font-medium">{c.name}</span>
                <span className="flex-1">
                  {c.ready ? (
                    <StatusDot status="succeeded" label="Set" />
                  ) : (
                    <StatusDot
                      status="idle"
                      label={`Needs ${c.missing.join(", ")}`}
                      className="text-fg-muted"
                    />
                  )}
                </span>
                <Button
                  size="sm"
                  disabled={!c.ready || (test.isPending && test.variables.service === c.service)}
                  aria-label={`Test ${c.name}`}
                  onClick={() =>
                    test.mutate(
                      { name, service: c.service },
                      {
                        onSuccess: (text) =>
                          setResults((r) => ({ ...r, [c.service]: { ok: true, text } })),
                        onError: (err) =>
                          setResults((r) => ({
                            ...r,
                            [c.service]: { ok: false, text: err.message },
                          })),
                      },
                    )
                  }
                >
                  Test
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
    </Card>
  );
}

function MoveDialog({
  name,
  client,
  onOpenChange,
}: {
  name: string;
  client: string;
  onOpenChange: (open: boolean) => void;
}) {
  const id = useId();
  const clients = useClients();
  const move = useMoveRepo();
  const navigate = useNavigate();
  const others = (clients.data?.clients ?? []).filter((c) => !sameName(c.name, client));
  const [to, setTo] = useState("");
  return (
    <Dialog open onOpenChange={onOpenChange}>
      <DialogContent>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            if (!to) return;
            move.mutate(
              { name, client: to },
              {
                onSuccess: (view) => {
                  onOpenChange(false);
                  toast(`Moved ${name} to ${view.client ?? to}`, { variant: "success" });
                  navigate(repoPath(view.client ?? to, view.name ?? name), { replace: true });
                },
                onError: (err) =>
                  toast("Couldn't move it", { description: err.message, variant: "error" }),
              },
            );
          }}
        >
          <DialogHeader>
            <DialogTitle>Move {name}</DialogTitle>
            <DialogDescription>
              It keeps its own settings and its name, and gets the other client's instead of{" "}
              {client}'s.
            </DialogDescription>
          </DialogHeader>
          <DialogBody className="flex flex-col gap-2">
            <Label htmlFor={id}>Client</Label>
            {others.length === 0 ? (
              <p className="text-sm text-fg-muted">
                There's no other client. Add one in Settings first.
              </p>
            ) : (
              <Select value={to} onValueChange={setTo}>
                <SelectTrigger id={id} aria-label="Client">
                  <SelectValue placeholder="Choose…" />
                </SelectTrigger>
                <SelectContent>
                  {others.map((c) => (
                    <SelectItem key={c.name} value={c.name}>
                      {c.name}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            )}
          </DialogBody>
          <DialogFooter>
            <Button type="button" onClick={() => onOpenChange(false)}>
              Cancel
            </Button>
            <Button type="submit" variant="primary" disabled={!to || move.isPending}>
              Move
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

function RenameRepoDialog({
  view,
  onOpenChange,
}: {
  view: ClientView;
  onOpenChange: (open: boolean) => void;
}) {
  const name = view.name ?? "";
  const rename = useRenameRepo();
  const navigate = useNavigate();
  return (
    <NameDialog
      title={`Rename ${name}`}
      description="Runs, schedules and pipelines already made keep the old name; pick the new one in them."
      initial={name}
      submitLabel="Rename"
      note="Repo names are unique across every client, ignoring case."
      pending={rename.isPending}
      onOpenChange={onOpenChange}
      onSubmit={(to) =>
        rename.mutate(
          { name, to },
          {
            onSuccess: (renamed) => {
              onOpenChange(false);
              navigate(repoPath(renamed.client ?? view.client, renamed.name ?? to), {
                replace: true,
              });
            },
            onError: (err) =>
              toast("Couldn't rename it", { description: err.message, variant: "error" }),
          },
        )
      }
    />
  );
}

function DeleteRepoDialog({
  view,
  onOpenChange,
}: {
  view: ClientView;
  onOpenChange: (open: boolean) => void;
}) {
  const name = view.name ?? "";
  const remove = useDeleteRepo();
  const navigate = useNavigate();
  return (
    <ConfirmDialog
      title={`Delete ${name}?`}
      description="Its file goes to the Trash, so Finder can put it back. Runs that name it fall back to the tools' own files, if they have one."
      confirmLabel="Move to the Trash"
      pending={remove.isPending}
      onOpenChange={onOpenChange}
      onConfirm={() =>
        remove.mutate(name, {
          onSuccess: () => {
            toast(`Moved ${name} to the Trash`, { variant: "success" });
            navigate(view.client ? clientPath(view.client) : "/settings");
          },
          onError: (err) =>
            toast("Couldn't delete it", { description: err.message, variant: "error" }),
        })
      }
    />
  );
}
