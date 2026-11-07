import { useState } from "react";
import { RotateCcw, Trash2, X } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Table, TableBody, TableCell, TableRow } from "@/components/ui/table";
import { toast } from "@/components/ui/toast-store";
import { Tooltip } from "@/components/ui/tooltip";
import { ConflictBanner } from "@/features/config/ConflictBanner";
import { AddVariable, SECRET_NAME, SecretValue, type Edit } from "@/features/config/DotenvEditor";
import { IpcError, type ClientView, type EnvChange, type EnvVar, type SourcedVar } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { useClaudeAccounts } from "@/features/settings/accounts/queries";
import { shownValue, sourceLabel } from "./names";
import { useSaveView } from "./queries";

const NONE = "__none__";
const ACCOUNT_KEY = "CLAUDE_ACCOUNT";

/**
 * One file's settings: its level's known keys, Other, what it gets from
 * elsewhere, and Add variable. Secrets are never shown, only their hints.
 */
export function SettingsForm({ view, onReload }: { view: ClientView; onReload: () => void }) {
  const name = view.name ?? null;
  const save = useSaveView(view.kind, name);
  const accounts = useClaudeAccounts();
  const accountNames = accounts.data?.accounts.map((a) => a.name) ?? [];
  const [edits, setEdits] = useState<Record<string, Edit>>({});
  const [added, setAdded] = useState<{ key: string; value: string }[]>([]);
  const [conflict, setConflict] = useState(false);

  const vars = new Map(view.vars.map((v) => [v.key, v]));
  const inherited = new Map(view.inherited.map((v) => [v.key, v]));
  const known = new Set(view.groups.flatMap((g) => g.keys.map((k) => k.key)));
  const others = view.vars.filter((v) => !known.has(v.key));
  const addedKeys = new Set(added.map((a) => a.key));
  // A client's or repo's connector settings and your logins live with the
  // connectors (this page's Connectors section and Settings › Connectors).
  const withConnectors = view.kind === "repo" || view.kind === "client";
  const connectorKeys = new Set(
    view.connectors.flatMap((c) => [...c.repoKeys, ...c.clientKeys].map((k) => k.key)),
  );
  // Inherited values that no row above shows: override one to set it here.
  const elsewhere = view.inherited.filter(
    (v) =>
      !known.has(v.key) &&
      !vars.has(v.key) &&
      !addedKeys.has(v.key) &&
      !(withConnectors && (v.from === "logins" || connectorKeys.has(v.key))),
  );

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

  const label = name ?? "Your logins";
  const submit = () =>
    save.mutate(
      { version: view.version, changes },
      {
        onSuccess: () => toast(`Saved ${label}`, { variant: "success" }),
        onError: (err) => {
          if (err instanceof IpcError && err.error.kind === "conflict") setConflict(true);
          else toast("Couldn't save", { description: err.message, variant: "error" });
        },
      },
    );

  const taken = new Set([...view.vars.map((v) => v.key), ...known, ...addedKeys]);
  const empty = (key: string, secret: boolean): EnvVar => ({
    key,
    value: secret ? null : "",
    secret,
    hint: null,
    empty: true,
    comment: null,
  });

  return (
    <div className="flex flex-col gap-6">
      {conflict && <ConflictBanner name={label} onReload={onReload} />}

      {view.groups
        .filter((group) => !(withConnectors && group.service))
        .map((group) => (
          <div key={group.id} className="flex flex-col gap-2">
            <h2 className="text-base font-semibold tracking-tight">{group.label}</h2>
            <Table aria-label={`${group.label} settings`}>
              <TableBody>
                {group.keys.map((k) => (
                  <SettingRow
                    key={k.key}
                    variable={vars.get(k.key) ?? empty(k.key, k.secret)}
                    present={vars.has(k.key)}
                    description={k.description}
                    inherited={inherited.get(k.key)}
                    accounts={k.key === ACCOUNT_KEY ? accountNames : undefined}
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

      {elsewhere.length > 0 && (
        <div className="flex flex-col gap-2">
          <h2 className="text-base font-semibold tracking-tight">From elsewhere</h2>
          <p className="text-sm text-fg-muted">
            What {name ?? "this"} gets because it doesn't set them itself. Override one to give it
            its own value.
          </p>
          <Table aria-label="Inherited settings">
            <TableBody>
              {elsewhere.map((v) => (
                <TableRow key={v.key} className="hover:bg-transparent">
                  <TableCell className="w-[38%] font-mono text-xs text-fg">{v.key}</TableCell>
                  <TableCell className="min-w-0 truncate font-mono text-xs text-fg-muted">
                    {shownValue(v)}
                  </TableCell>
                  <TableCell className="w-44">
                    <Badge>{sourceLabel(v)}</Badge>
                  </TableCell>
                  <TableCell className="w-24 text-right">
                    <Button
                      size="sm"
                      aria-label={`Override ${v.key}`}
                      onClick={() => setAdded((prev) => [...prev, { key: v.key, value: "" }])}
                    >
                      Override
                    </Button>
                  </TableCell>
                </TableRow>
              ))}
            </TableBody>
          </Table>
        </div>
      )}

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
  );
}

function SettingRow({
  variable: v,
  present,
  description,
  inherited,
  accounts,
  edit,
  onEdit,
}: {
  variable: EnvVar;
  present: boolean;
  description?: string | null;
  inherited?: SourcedVar;
  /** For `CLAUDE_ACCOUNT`: DevSpace's accounts, shown as a select when there are any. */
  accounts?: string[];
  edit: Edit | undefined;
  onEdit: (edit: Edit | null) => void;
}) {
  const removed = edit?.kind === "remove";
  const fromElsewhere = inherited && (v.empty || removed) && edit?.kind !== "set";
  const value = edit?.kind === "set" ? edit.value : (v.value ?? "");
  const setValue = (next: string) =>
    onEdit(next === (v.value ?? "") ? null : { kind: "set", value: next });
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
        ) : accounts && accounts.length > 0 ? (
          <Select
            value={value || NONE}
            onValueChange={(next) => setValue(next === NONE ? "" : next)}
          >
            <SelectTrigger aria-label={v.key} className="font-mono text-xs">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value={NONE}>
                {fromElsewhere ? sourceLabel(inherited) : "Not set"}
              </SelectItem>
              {[...accounts, ...(value && !accounts.includes(value) ? [value] : [])].map((a) => (
                <SelectItem key={a} value={a}>
                  <span className="font-mono">{a}</span>
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        ) : (
          <Input
            aria-label={v.key}
            value={value}
            placeholder={fromElsewhere ? sourceLabel(inherited) : "Not set"}
            onChange={(e) => setValue(e.target.value)}
            className="font-mono text-xs"
          />
        )}
        {fromElsewhere && (
          <p className="mt-1 flex items-center gap-2 text-xs text-fg-subtle">
            <Badge>{sourceLabel(inherited)}</Badge>
            <span className="truncate font-mono">{shownValue(inherited)}</span>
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
