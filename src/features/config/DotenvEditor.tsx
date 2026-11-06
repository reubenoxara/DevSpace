import { useState } from "react";
import { KeyRound, RotateCcw, Trash2, X } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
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
import { Tooltip } from "@/components/ui/tooltip";
import { IpcError, type DotenvView, type EnvChange, type EnvVar } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { ConflictBanner } from "./ConflictBanner";
import { FileHeader } from "./FileHeader";
import { useDotenv, useSaveDotenv } from "./queries";

/** Matches the Rust side's idea of a secret-looking name. */
export const SECRET_NAME = /TOKEN|SECRET|PASSWORD|PASSWD|KEY|DATABASE_URL|_DSN/i;
const VALID_NAME = /^[A-Za-z_][A-Za-z0-9_]*$/;

/** A pending change to one variable. */
export type Edit = { kind: "set"; value: string } | { kind: "remove" };

export function DotenvEditor({ projectId, fileId }: { projectId: string; fileId: string }) {
  const query = useDotenv(projectId, fileId);

  if (query.isPending) return <Skeleton className="h-64 w-full" />;
  if (query.error) {
    return <p className="text-sm text-error">Couldn't read this file: {query.error.message}</p>;
  }
  // A new version (after a save or a reload) starts a fresh draft.
  return (
    <DotenvForm
      key={query.data.version}
      projectId={projectId}
      view={query.data}
      onReload={() => void query.refetch()}
    />
  );
}

function DotenvForm({
  projectId,
  view,
  onReload,
}: {
  projectId: string;
  view: DotenvView;
  onReload: () => void;
}) {
  const save = useSaveDotenv(projectId, view.file.id);
  const [edits, setEdits] = useState<Record<string, Edit>>({});
  const [added, setAdded] = useState<{ key: string; value: string }[]>([]);
  const [conflict, setConflict] = useState(false);

  const setEdit = (key: string, edit: Edit | null) =>
    setEdits((prev) => {
      const next = { ...prev };
      if (edit) next[key] = edit;
      else delete next[key];
      return next;
    });

  const changes: EnvChange[] = [
    ...view.vars.flatMap((v): EnvChange[] => {
      const edit = edits[v.key];
      if (!edit) return [];
      return [
        edit.kind === "remove"
          ? { kind: "remove", key: v.key }
          : { kind: "set", key: v.key, value: edit.value },
      ];
    }),
    ...added.map((a): EnvChange => ({ kind: "set", key: a.key, value: a.value })),
  ];

  const submit = () =>
    save.mutate(
      { version: view.version, changes },
      {
        onSuccess: () => toast(`Saved ${view.file.name}`, { variant: "success" }),
        onError: (err) => {
          if (err instanceof IpcError && err.error.kind === "conflict") setConflict(true);
          else toast("Couldn't save", { description: err.message, variant: "error" });
        },
      },
    );

  const taken = new Set([...view.vars.map((v) => v.key), ...added.map((a) => a.key)]);

  return (
    <div className="flex flex-col gap-4">
      <FileHeader projectId={projectId} file={view.file} />
      {conflict && <ConflictBanner name={view.file.name} onReload={onReload} />}
      {!view.file.exists && (
        <p className="text-sm text-fg-muted">
          This file doesn't exist yet. Add a variable and save to create it, private to you.
        </p>
      )}

      <Table aria-label="Variables">
        <TableHeader>
          <TableRow className="hover:bg-transparent">
            <TableHead className="w-[38%]">Name</TableHead>
            <TableHead>Value</TableHead>
            <TableHead className="w-10" />
          </TableRow>
        </TableHeader>
        <TableBody>
          {view.vars.map((v) => (
            <VarRow
              key={v.key}
              variable={v}
              edit={edits[v.key]}
              onEdit={(edit) => setEdit(v.key, edit)}
            />
          ))}
          {added.map((a, i) => (
            <TableRow key={a.key} className="hover:bg-transparent">
              <TableCell className="align-top">
                <div className="flex items-center gap-2 pt-1.5">
                  <span className="font-mono text-xs text-fg">{a.key}</span>
                  <Badge variant="accent">New</Badge>
                </div>
              </TableCell>
              <TableCell>
                <Input
                  aria-label={a.key}
                  type={SECRET_NAME.test(a.key) ? "password" : "text"}
                  value={a.value}
                  onChange={(e) =>
                    setAdded((prev) =>
                      prev.map((p, j) => (j === i ? { ...p, value: e.target.value } : p)),
                    )
                  }
                  className="font-mono text-xs"
                />
              </TableCell>
              <TableCell>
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

      <AddVariable
        taken={taken}
        onAdd={(key, value) => setAdded((prev) => [...prev, { key, value }])}
      />

      <div className="flex h-12 items-center justify-between gap-4 border-t border-border pt-3">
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
  );
}

function VarRow({
  variable: v,
  edit,
  onEdit,
}: {
  variable: EnvVar;
  edit: Edit | undefined;
  onEdit: (edit: Edit | null) => void;
}) {
  const removed = edit?.kind === "remove";

  return (
    <TableRow className="hover:bg-transparent">
      <TableCell className="align-top">
        <div className="flex flex-col gap-0.5 pt-1.5">
          <span
            className={cn("font-mono text-xs text-fg", removed && "text-fg-subtle line-through")}
          >
            {v.key}
          </span>
          {v.comment && <span className="text-xs text-fg-subtle">{v.comment}</span>}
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
            onChange={(e) =>
              onEdit(e.target.value === v.value ? null : { kind: "set", value: e.target.value })
            }
            className="font-mono text-xs"
          />
        )}
      </TableCell>
      <TableCell className="align-top">
        {removed ? (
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
        )}
      </TableCell>
    </TableRow>
  );
}

/**
 * A secret is never shown, only its hint (`••••9f2c`). Replace swaps in an
 * empty password field for the new value.
 */
export function SecretValue({
  variable: v,
  edit,
  onEdit,
}: {
  variable: EnvVar;
  edit: Edit | undefined;
  onEdit: (edit: Edit | null) => void;
}) {
  if (edit?.kind === "set") {
    return (
      <div className="flex items-center gap-2">
        <Input
          aria-label={`New ${v.key}`}
          type="password"
          autoComplete="off"
          autoFocus
          placeholder="Paste the new value"
          value={edit.value}
          onChange={(e) => onEdit({ kind: "set", value: e.target.value })}
          className="font-mono text-xs"
        />
        <Button variant="ghost" size="sm" onClick={() => onEdit(null)}>
          Cancel
        </Button>
      </div>
    );
  }
  return (
    <div className="flex h-8 items-center gap-3">
      <KeyRound className="size-3.5 shrink-0 text-fg-subtle" strokeWidth={1.5} />
      <span
        className="flex-1 font-mono text-xs text-fg-muted"
        aria-label={`${v.key} is ${v.empty ? "empty" : "set"}`}
      >
        {v.empty ? "Not set" : (v.hint ?? "••••••••")}
      </span>
      <Button size="sm" onClick={() => onEdit({ kind: "set", value: "" })}>
        {v.empty ? "Set" : "Replace"}
      </Button>
    </div>
  );
}

export function AddVariable({
  taken,
  onAdd,
}: {
  taken: Set<string>;
  onAdd: (key: string, value: string) => void;
}) {
  const [key, setKey] = useState("");
  const [value, setValue] = useState("");
  const error =
    key === ""
      ? null
      : !VALID_NAME.test(key)
        ? "Use letters, digits and _, not starting with a digit."
        : taken.has(key)
          ? `${key} is already in this file.`
          : null;

  return (
    <form
      aria-label="Add a variable"
      className="flex flex-col gap-1.5"
      onSubmit={(e) => {
        e.preventDefault();
        if (!key || error) return;
        onAdd(key, value);
        setKey("");
        setValue("");
      }}
    >
      <div className="flex items-center gap-2">
        <Input
          aria-label="New variable name"
          placeholder="NAME"
          value={key}
          onChange={(e) => setKey(e.target.value)}
          aria-invalid={!!error}
          className="w-[38%] font-mono text-xs aria-invalid:border-error/60"
        />
        <Input
          aria-label="New variable value"
          placeholder="Value"
          type={SECRET_NAME.test(key) ? "password" : "text"}
          autoComplete="off"
          value={value}
          onChange={(e) => setValue(e.target.value)}
          className="flex-1 font-mono text-xs"
        />
        <Button type="submit" disabled={!key || !!error}>
          Add
        </Button>
      </div>
      {error && <p className="text-xs text-error">{error}</p>}
    </form>
  );
}
