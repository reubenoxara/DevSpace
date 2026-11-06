import { useState } from "react";
import { useNavigate, useParams } from "react-router";
import { PencilLine, RotateCcw, Trash2, X } from "lucide-react";
import { Badge } from "@/components/ui/badge";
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
import { Input, Label } from "@/components/ui/input";
import { Page } from "@/components/ui/page";
import { Skeleton } from "@/components/ui/skeleton";
import { StatusDot } from "@/components/ui/status-dot";
import { Table, TableBody, TableCell, TableRow } from "@/components/ui/table";
import { toast } from "@/components/ui/toast-store";
import { Tooltip } from "@/components/ui/tooltip";
import { ConflictBanner } from "@/features/config/ConflictBanner";
import { AddVariable, SECRET_NAME, SecretValue, type Edit } from "@/features/config/DotenvEditor";
import {
  IpcError,
  type ClientView,
  type ConnectorStatus,
  type EnvChange,
  type EnvVar,
} from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { clientNameProblem, clientPath } from "./names";
import {
  SHARED,
  useClient,
  useDeleteClient,
  useRenameClient,
  useSaveClient,
  useTestClientConnector,
} from "./queries";

/** The client named in the URL; `null` for the shared settings. */
function useClientName(): string | null {
  const { name = SHARED } = useParams();
  return name.toLowerCase() === SHARED ? null : name;
}

export function ClientCrumb() {
  const name = useClientName();
  return (
    <span data-tauri-drag-region aria-current="page" className="font-medium text-fg">
      {name ?? "Shared settings"}
    </span>
  );
}

/** One client's settings (or the shared ones), grouped, secrets never shown. */
export function ClientPage() {
  const name = useClientName();
  const query = useClient(name);

  if (query.isPending) {
    return (
      <Page title={name ?? "Shared settings"}>
        <Skeleton className="h-64 w-full" />
      </Page>
    );
  }
  if (query.error) {
    return (
      <Page title={name ?? "Shared settings"}>
        <p className="text-sm text-error">Couldn't read it: {query.error.message}</p>
      </Page>
    );
  }
  // A new version (after a save or a reload) starts a fresh draft.
  return (
    <ClientForm key={query.data.version} view={query.data} onReload={() => void query.refetch()} />
  );
}

function ClientForm({ view, onReload }: { view: ClientView; onReload: () => void }) {
  const name = view.name ?? null;
  const save = useSaveClient(name);
  const [edits, setEdits] = useState<Record<string, Edit>>({});
  const [added, setAdded] = useState<{ key: string; value: string }[]>([]);
  const [conflict, setConflict] = useState(false);
  const [renaming, setRenaming] = useState(false);
  const [deleting, setDeleting] = useState(false);

  const vars = new Map(view.vars.map((v) => [v.key, v]));
  const inherited = new Map(view.inherited.map((v) => [v.key, v]));
  const known = new Set(view.groups.flatMap((g) => g.keys.map((k) => k.key)));
  const others = view.vars.filter((v) => !known.has(v.key));

  const setEdit = (key: string, edit: Edit | null) =>
    setEdits((prev) => {
      const next = { ...prev };
      if (edit) next[key] = edit;
      else delete next[key];
      return next;
    });

  const changes: EnvChange[] = [
    ...Object.entries(edits).flatMap(([key, edit]): EnvChange[] => {
      if (edit.kind === "remove") return vars.has(key) ? [{ kind: "remove", key }] : [];
      const current = vars.get(key);
      // Setting a key that isn't there (or is empty) to nothing changes nothing.
      if (edit.value === "" && (!current || current.empty)) return [];
      if (current && !current.secret && current.value === edit.value) return [];
      return [{ kind: "set", key, value: edit.value }];
    }),
    ...added.map((a): EnvChange => ({ kind: "set", key: a.key, value: a.value })),
  ];

  const label = name ?? "The shared settings";
  const submit = () =>
    save.mutate(
      { version: view.version, changes },
      {
        onSuccess: () => toast(`Saved ${name ?? "the shared settings"}`, { variant: "success" }),
        onError: (err) => {
          if (err instanceof IpcError && err.error.kind === "conflict") setConflict(true);
          else toast("Couldn't save", { description: err.message, variant: "error" });
        },
      },
    );

  const taken = new Set([...view.vars.map((v) => v.key), ...known, ...added.map((a) => a.key)]);

  return (
    <Page
      title={name ?? "Shared settings"}
      description={
        name
          ? "A value here wins over the shared settings."
          : "Every client gets these unless it sets its own."
      }
      actions={
        name && (
          <>
            <Button onClick={() => setRenaming(true)}>
              <PencilLine strokeWidth={1.5} />
              Rename
            </Button>
            <Button variant="destructive-ghost" onClick={() => setDeleting(true)}>
              <Trash2 strokeWidth={1.5} />
              Delete
            </Button>
          </>
        )
      }
    >
      <div className="flex flex-col gap-6">
        <p className="font-mono text-xs text-fg-subtle">{view.displayPath}</p>
        {conflict && <ConflictBanner name={label} onReload={onReload} />}
        {!view.exists && (
          <p className="text-sm text-fg-muted">
            There are no shared settings yet. Set one and save to create the file, private to you.
          </p>
        )}

        {name && <Connectors name={name} connectors={view.connectors} />}

        {view.groups.map((group) => (
          <div key={group.id} className="flex flex-col gap-2">
            <h2 className="text-base font-semibold tracking-tight">{group.label}</h2>
            <Table aria-label={`${group.label} settings`}>
              <TableBody>
                {group.keys.map((k) => (
                  <SettingRow
                    key={k.key}
                    variable={
                      vars.get(k.key) ?? {
                        key: k.key,
                        value: k.secret ? null : "",
                        secret: k.secret,
                        hint: null,
                        empty: true,
                        comment: null,
                      }
                    }
                    present={vars.has(k.key)}
                    description={k.description}
                    inherited={inherited.get(k.key)}
                    edit={edits[k.key]}
                    onEdit={(edit) => setEdit(k.key, edit)}
                  />
                ))}
              </TableBody>
            </Table>
          </div>
        ))}

        <div className="flex flex-col gap-2">
          <h2 className="text-base font-semibold tracking-tight">Other</h2>
          {others.length + added.length > 0 && (
            <Table aria-label="Other settings">
              <TableBody>
                {others.map((v) => (
                  <SettingRow
                    key={v.key}
                    variable={v}
                    present
                    description={v.comment}
                    inherited={inherited.get(v.key)}
                    edit={edits[v.key]}
                    onEdit={(edit) => setEdit(v.key, edit)}
                  />
                ))}
                {added.map((a, i) => (
                  <TableRow key={a.key} className="hover:bg-transparent">
                    <TableCell className="w-[38%] align-top">
                      <div className="flex items-center gap-2 pt-1.5">
                        <span className="font-mono text-xs text-fg">{a.key}</span>
                        <Badge variant="accent">New</Badge>
                      </div>
                    </TableCell>
                    <TableCell>
                      <Input
                        aria-label={a.key}
                        type={SECRET_NAME.test(a.key) ? "password" : "text"}
                        autoComplete="off"
                        value={a.value}
                        onChange={(e) =>
                          setAdded((prev) =>
                            prev.map((p, j) => (j === i ? { ...p, value: e.target.value } : p)),
                          )
                        }
                        className="font-mono text-xs"
                      />
                    </TableCell>
                    <TableCell className="w-10">
                      <Tooltip content="Don't add">
                        <Button
                          variant="ghost"
                          size="icon-sm"
                          aria-label={`Don't add ${a.key}`}
                          onClick={() => setAdded((prev) => prev.filter((_, j) => j !== i))}
                        >
                          <X strokeWidth={1.5} />
                        </Button>
                      </Tooltip>
                    </TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          )}
          <AddVariable
            taken={taken}
            onAdd={(key, value) => setAdded((prev) => [...prev, { key, value }])}
          />
        </div>

        <div className="sticky bottom-0 flex h-14 items-center justify-between gap-4 border-t border-border bg-bg py-3">
          <span className="text-xs text-fg-subtle">
            {changes.length > 0
              ? `${changes.length} unsaved ${changes.length === 1 ? "change" : "changes"}`
              : "Values are saved single-quoted, and the file is kept private to you (600)."}
          </span>
          <div className="flex items-center gap-2">
            {changes.length > 0 && (
              <Button
                variant="ghost"
                onClick={() => {
                  setEdits({});
                  setAdded([]);
                }}
              >
                Discard
              </Button>
            )}
            <Button
              variant="primary"
              disabled={changes.length === 0 || save.isPending || conflict}
              onClick={submit}
            >
              Save
            </Button>
          </div>
        </div>
      </div>
      {renaming && name && <RenameDialog name={name} onOpenChange={setRenaming} />}
      {deleting && name && <DeleteDialog name={name} onOpenChange={setDeleting} />}
    </Page>
  );
}

function SettingRow({
  variable: v,
  present,
  description,
  inherited,
  edit,
  onEdit,
}: {
  variable: EnvVar;
  present: boolean;
  description?: string | null;
  inherited?: EnvVar;
  edit: Edit | undefined;
  onEdit: (edit: Edit | null) => void;
}) {
  const removed = edit?.kind === "remove";
  const fromShared = inherited && (v.empty || removed) && edit?.kind !== "set";
  return (
    <TableRow className="hover:bg-transparent">
      <TableCell className="w-[38%] align-top">
        <div className="flex flex-col gap-0.5 pt-1.5">
          <span
            className={cn("font-mono text-xs text-fg", removed && "text-fg-subtle line-through")}
          >
            {v.key}
          </span>
          {description && <span className="text-xs text-fg-subtle">{description}</span>}
        </div>
      </TableCell>
      <TableCell className="align-top">
        {removed ? (
          <span className="block pt-1.5 text-xs text-fg-subtle">Removed when you save</span>
        ) : v.secret ? (
          <SecretValue variable={v} edit={edit} onEdit={onEdit} />
        ) : (
          <Input
            aria-label={v.key}
            value={edit?.kind === "set" ? edit.value : (v.value ?? "")}
            placeholder={fromShared ? "From the shared settings" : "Not set"}
            onChange={(e) =>
              onEdit(
                e.target.value === (v.value ?? "") ? null : { kind: "set", value: e.target.value },
              )
            }
            className="font-mono text-xs"
          />
        )}
        {fromShared && (
          <p className="mt-1 text-xs text-fg-subtle">
            From the shared settings:{" "}
            <span className="font-mono">
              {inherited.secret ? (inherited.hint ?? "set") : inherited.value}
            </span>
          </p>
        )}
      </TableCell>
      <TableCell className="w-10 align-top">
        {present &&
          (removed ? (
            <Tooltip content="Keep it">
              <Button
                variant="ghost"
                size="icon-sm"
                aria-label={`Keep ${v.key}`}
                onClick={() => onEdit(null)}
              >
                <RotateCcw strokeWidth={1.5} />
              </Button>
            </Tooltip>
          ) : (
            <Tooltip content="Remove">
              <Button
                variant="ghost"
                size="icon-sm"
                aria-label={`Remove ${v.key}`}
                onClick={() => onEdit({ kind: "remove" })}
              >
                <Trash2 strokeWidth={1.5} />
              </Button>
            </Tooltip>
          ))}
      </TableCell>
    </TableRow>
  );
}

/** Which connectors have what they read with, each with the library's test read. */
function Connectors({ name, connectors }: { name: string; connectors: ConnectorStatus[] }) {
  const test = useTestClientConnector();
  const [results, setResults] = useState<Record<string, { ok: boolean; text: string }>>({});
  return (
    <Card role="region" aria-label="Connectors">
      <CardHeader>
        <CardTitle>Connectors</CardTitle>
        <CardDescription>
          What runner agents can read for this client. A test makes one harmless read with the saved
          settings.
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

function RenameDialog({
  name,
  onOpenChange,
}: {
  name: string;
  onOpenChange: (open: boolean) => void;
}) {
  const rename = useRenameClient();
  const navigate = useNavigate();
  const [to, setTo] = useState(name);
  const problem = clientNameProblem(to.trim());
  return (
    <Dialog open onOpenChange={onOpenChange}>
      <DialogContent>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            const n = to.trim();
            if (!n || problem || n === name) return;
            rename.mutate(
              { name, to: n },
              {
                onSuccess: (view) => {
                  onOpenChange(false);
                  navigate(clientPath(view.name ?? n), { replace: true });
                },
                onError: (err) =>
                  toast("Couldn't rename it", { description: err.message, variant: "error" }),
              },
            );
          }}
        >
          <DialogHeader>
            <DialogTitle>Rename {name}</DialogTitle>
            <DialogDescription>
              Runs and schedules already made keep the old name; pick the new one in them.
            </DialogDescription>
          </DialogHeader>
          <DialogBody className="flex flex-col gap-2">
            <Label htmlFor="rename-client">New name</Label>
            <Input
              id="rename-client"
              autoFocus
              value={to}
              onChange={(e) => setTo(e.target.value)}
              aria-invalid={!!problem}
              className="font-mono aria-invalid:border-error/60"
            />
            {problem && <p className="text-xs text-error">{problem}</p>}
          </DialogBody>
          <DialogFooter>
            <Button type="button" onClick={() => onOpenChange(false)}>
              Cancel
            </Button>
            <Button
              type="submit"
              variant="primary"
              disabled={!to.trim() || !!problem || to.trim() === name || rename.isPending}
            >
              Rename
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

function DeleteDialog({
  name,
  onOpenChange,
}: {
  name: string;
  onOpenChange: (open: boolean) => void;
}) {
  const remove = useDeleteClient();
  const navigate = useNavigate();
  return (
    <Dialog open onOpenChange={onOpenChange}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Delete {name}?</DialogTitle>
          <DialogDescription>
            Its file goes to the Trash, so Finder can put it back. Runner agents fall back to the
            tools' own files for it, if they have one.
          </DialogDescription>
        </DialogHeader>
        <DialogFooter>
          <Button type="button" onClick={() => onOpenChange(false)}>
            Cancel
          </Button>
          <Button
            variant="destructive"
            disabled={remove.isPending}
            onClick={() =>
              remove.mutate(name, {
                onSuccess: () => {
                  toast(`Moved ${name} to the Trash`, { variant: "success" });
                  navigate("/settings");
                },
                onError: (err) =>
                  toast("Couldn't delete it", { description: err.message, variant: "error" }),
              })
            }
          >
            Move to the Trash
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
