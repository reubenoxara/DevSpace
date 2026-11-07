import { useId, useState, type ReactNode } from "react";
import { KeyRound, PencilLine, Plus, Settings2, Trash2, UserRound } from "lucide-react";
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
import { EmptyState } from "@/components/ui/empty-state";
import { Input, Label } from "@/components/ui/input";
import { Page } from "@/components/ui/page";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Skeleton } from "@/components/ui/skeleton";
import { Switch } from "@/components/ui/switch";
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
import { IpcError, type AccountChanges, type ClaudeAccount, type ModelChoice } from "@/lib/ipc";
import { formatClock } from "@/features/home/format";
import { modelLabel } from "./models";
import { ModelSelect } from "./ModelSelect";
import { formatDateTime } from "@/features/runs/format";
import { ConfirmDialog, NameDialog } from "@/features/settings/clients/dialogs";
import { accountNameProblem } from "@/features/settings/clients/names";
import {
  useAddClaudeAccount,
  useClaudeAccounts,
  useRemoveClaudeAccount,
  useRenameClaudeAccount,
  useSaveClaudeAccount,
  useSetClaudeDefaultAccount,
  useSetClaudeFailover,
} from "./queries";

const DEFAULT = "__default__";
/** The default-account choice for Claude Code's own login. */
const OWN_LOGIN = "__own_login__";
const DESCRIPTION = (
  <>
    Your Claude subscriptions, each with a year-long token from{" "}
    <code className="font-mono">claude setup-token</code>. Runner agents use the one the run, the
    agent or the client names.
  </>
);

/** Settings › Claude accounts, as a card on the Settings page. */
export function ClaudeAccountsCard() {
  const [adding, setAdding] = useState(false);
  return (
    <Card role="region" aria-label="Claude accounts">
      <CardHeader className="flex flex-row items-start justify-between gap-4">
        <div className="flex flex-col gap-1.5">
          <CardTitle>Claude accounts</CardTitle>
          <CardDescription>{DESCRIPTION}</CardDescription>
        </div>
        <Button className="shrink-0" onClick={() => setAdding(true)}>
          <Plus strokeWidth={1.5} />
          Add account
        </Button>
      </CardHeader>
      <CardContent>
        <ClaudeAccounts onAdd={() => setAdding(true)} />
      </CardContent>
      {adding && <AddAccountDialog onOpenChange={setAdding} />}
    </Card>
  );
}

/** `/settings/claude-accounts`, where Home's token warnings open. */
export function ClaudeAccountsPage() {
  const [adding, setAdding] = useState(false);
  return (
    <Page
      title="Claude accounts"
      description={DESCRIPTION}
      actions={
        <Button onClick={() => setAdding(true)}>
          <Plus strokeWidth={1.5} />
          Add account
        </Button>
      }
    >
      <ClaudeAccounts onAdd={() => setAdding(true)} />
      {adding && <AddAccountDialog onOpenChange={setAdding} />}
    </Page>
  );
}

type Open = { kind: "edit" | "rename" | "remove"; account: ClaudeAccount } | null;

function ClaudeAccounts({ onAdd }: { onAdd: () => void }) {
  const list = useClaudeAccounts();
  const failover = useSetClaudeFailover();
  const setDefault = useSetClaudeDefaultAccount();
  const [open, setOpen] = useState<Open>(null);
  const close = (o: boolean) => {
    if (!o) setOpen(null);
  };

  if (list.isPending) return <Skeleton className="h-24 w-full" />;
  if (list.error) {
    return <p className="text-sm text-error">Couldn't read the accounts: {list.error.message}</p>;
  }
  const { accounts, models, efforts, displayDir } = list.data;
  const chosenDefault = accounts.find((a) => a.isDefault)?.name ?? OWN_LOGIN;

  return (
    <div className="flex flex-col gap-4">
      {accounts.length > 0 && (
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="claude-default-account">Default account</Label>
          <Select
            value={chosenDefault}
            disabled={setDefault.isPending}
            onValueChange={(v) =>
              setDefault.mutate(v === OWN_LOGIN ? null : v, {
                onError: (err) =>
                  toast("Couldn't change the default account", {
                    description: err.message,
                    variant: "error",
                  }),
              })
            }
          >
            <SelectTrigger id="claude-default-account" className="w-72">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value={OWN_LOGIN}>Claude Code&apos;s own login</SelectItem>
              {accounts.map((a) => (
                <SelectItem key={a.name} value={a.name}>
                  <span className="font-mono">{a.name}</span>
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
          <span className="text-xs text-fg-muted">
            Runner agents and Ask about a comment use it when neither the run, the agent nor the
            client names an account.
          </span>
        </div>
      )}
      <div className="flex items-start gap-3">
        <Switch
          id="claude-failover"
          checked={list.data.failover}
          disabled={failover.isPending}
          onCheckedChange={(on) =>
            failover.mutate(on, {
              onError: (err) =>
                toast("Couldn't change fail-over", { description: err.message, variant: "error" }),
            })
          }
          className="mt-0.5"
        />
        <div className="flex flex-col gap-0.5">
          <label htmlFor="claude-failover" className="text-sm font-medium text-fg">
            Fail-over
          </label>
          <span className="text-xs text-fg-muted">
            When an account hits its rate limit, its queued runs move to another account that has
            room and is used for fail-over. A run that has started never moves.
          </span>
        </div>
      </div>

      {accounts.length === 0 ? (
        <EmptyState
          icon={UserRound}
          title="No accounts yet"
          description="Until you add one, runner agents use Claude Code's own login, or the client's login.sh account."
          action={
            <Button onClick={onAdd}>
              <Plus strokeWidth={1.5} />
              Add account
            </Button>
          }
        />
      ) : (
        <Table aria-label="Claude accounts">
          <TableHeader>
            <TableRow className="hover:bg-transparent">
              <TableHead>Name</TableHead>
              <TableHead>Model</TableHead>
              <TableHead>Effort</TableHead>
              <TableHead>Token expires</TableHead>
              <TableHead>Fail-over</TableHead>
              <TableHead className="w-28" />
            </TableRow>
          </TableHeader>
          <TableBody>
            {accounts.map((a) => (
              <AccountRow
                key={a.name}
                account={a}
                models={models}
                onOpen={(kind) => setOpen({ kind, account: a })}
              />
            ))}
          </TableBody>
        </Table>
      )}
      <p className="font-mono text-xs text-fg-subtle">{displayDir}</p>

      {open?.kind === "edit" && (
        <EditAccountDialog account={open.account} efforts={efforts} onOpenChange={close} />
      )}
      {open?.kind === "rename" && (
        <RenameAccountDialog account={open.account} onOpenChange={close} />
      )}
      {open?.kind === "remove" && (
        <RemoveAccountDialog account={open.account} onOpenChange={close} />
      )}
    </div>
  );
}

const dash = <span className="text-fg-subtle">—</span>;

function AccountRow({
  account: a,
  models,
  onOpen,
}: {
  account: ClaudeAccount;
  models: ModelChoice[];
  onOpen: (kind: "edit" | "rename" | "remove") => void;
}) {
  const save = useSaveClaudeAccount();
  return (
    <TableRow aria-label={a.name}>
      <TableCell>
        <div className="flex items-center gap-2">
          <span className="font-mono text-fg">{a.name}</span>
          {a.isDefault && <Badge>Default</Badge>}
          {a.pausedUntil && (
            <Badge variant="warning" title={formatDateTime(a.pausedUntil)}>
              Paused until {formatClock(a.pausedUntil)}
            </Badge>
          )}
        </div>
      </TableCell>
      <TableCell>{a.model ? modelLabel(models, a.model) : dash}</TableCell>
      <TableCell className="font-mono">{a.effort ?? dash}</TableCell>
      <TableCell>
        <Expiry account={a} />
      </TableCell>
      <TableCell>
        <Switch
          aria-label={`Use ${a.name} for fail-over`}
          checked={a.failover}
          disabled={save.isPending}
          onCheckedChange={(on) =>
            save.mutate(
              { name: a.name, version: a.version, changes: { failover: on } },
              {
                onError: (err) =>
                  toast("Couldn't save the account", {
                    description: err.message,
                    variant: "error",
                  }),
              },
            )
          }
        />
      </TableCell>
      <TableCell>
        <div className="flex items-center justify-end gap-1">
          <IconButton label={`Edit ${a.name}`} onClick={() => onOpen("edit")}>
            <Settings2 strokeWidth={1.5} />
          </IconButton>
          <IconButton label={`Rename ${a.name}`} onClick={() => onOpen("rename")}>
            <PencilLine strokeWidth={1.5} />
          </IconButton>
          <IconButton label={`Remove ${a.name}`} onClick={() => onOpen("remove")} destructive>
            <Trash2 strokeWidth={1.5} />
          </IconButton>
        </div>
      </TableCell>
    </TableRow>
  );
}

function IconButton({
  label,
  onClick,
  destructive = false,
  children,
}: {
  label: string;
  onClick: () => void;
  destructive?: boolean;
  children: ReactNode;
}) {
  return (
    <Tooltip content={label}>
      <Button
        variant={destructive ? "destructive-ghost" : "ghost"}
        size="icon-sm"
        aria-label={label}
        onClick={onClick}
      >
        {children}
      </Button>
    </Tooltip>
  );
}

/** When the token runs out: a warning within 30 days of it, an error once it has. */
function Expiry({ account: a }: { account: ClaudeAccount }) {
  if (!a.tokenSet) return <Badge variant="error">No token</Badge>;
  if (!a.expiresOn) return dash;
  return (
    <span
      className="flex items-center gap-2"
      title={a.added ? `Token added ${a.added}` : undefined}
    >
      <span className="font-mono text-[13px]">{a.expiresOn}</span>
      {a.expired ? (
        <Badge variant="error">Expired</Badge>
      ) : a.expiresSoon ? (
        <Badge variant="warning">Expires soon</Badge>
      ) : null}
    </span>
  );
}

/** What to do in the user's own terminal, and why DevSpace doesn't do it. */
function SetupTokenHelp() {
  return (
    <div className="flex flex-col gap-1 text-xs text-fg-muted">
      <p>
        Run <code className="font-mono text-fg">claude setup-token</code> in your own terminal and
        paste the token here.
      </p>
      <p className="text-fg-subtle">
        DevSpace doesn't run it for you: a run's output is kept, and it would keep the token.
      </p>
    </div>
  );
}

/** A token as `claude setup-token` prints it: one line, nothing else. */
function tokenProblem(token: string): string | null {
  if (/[\r\n]/.test(token.trim())) return "Paste the token alone, on one line.";
  return null;
}

function AddAccountDialog({ onOpenChange }: { onOpenChange: (open: boolean) => void }) {
  const nameId = useId();
  const tokenId = useId();
  const add = useAddClaudeAccount();
  const [name, setName] = useState("");
  const [token, setToken] = useState("");
  const problem = accountNameProblem(name.trim());
  const badToken = tokenProblem(token);
  const disabled = !name.trim() || !!problem || !token.trim() || !!badToken || add.isPending;
  return (
    <Dialog open onOpenChange={onOpenChange}>
      <DialogContent>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            if (disabled) return;
            add.mutate(
              { name: name.trim(), token: token.trim() },
              {
                onSuccess: (a) => {
                  toast(`Added ${a.name}`, {
                    description: `Its token expires on ${a.expiresOn ?? "a year from today"}.`,
                    variant: "success",
                  });
                  onOpenChange(false);
                },
                onError: (err) =>
                  toast("Couldn't add the account", { description: err.message, variant: "error" }),
              },
            );
          }}
        >
          <DialogHeader>
            <DialogTitle>Add a Claude account</DialogTitle>
            <DialogDescription>
              A token lasts a year. It's kept private to you, never shown again, and masked in every
              run.
            </DialogDescription>
          </DialogHeader>
          <DialogBody className="flex flex-col gap-4">
            <div className="flex flex-col gap-2">
              <Label htmlFor={nameId}>Name</Label>
              <Input
                id={nameId}
                autoFocus
                placeholder="work"
                value={name}
                onChange={(e) => setName(e.target.value)}
                aria-invalid={!!problem}
                className="font-mono aria-invalid:border-error/60"
              />
              {problem && <p className="text-xs text-error">{problem}</p>}
            </div>
            <div className="flex flex-col gap-2">
              <Label htmlFor={tokenId}>Token</Label>
              <SetupTokenHelp />
              <Input
                id={tokenId}
                type="password"
                autoComplete="off"
                spellCheck={false}
                placeholder="sk-ant-oat01-…"
                value={token}
                onChange={(e) => setToken(e.target.value)}
                aria-invalid={!!badToken}
                className="font-mono aria-invalid:border-error/60"
              />
              {badToken && <p className="text-xs text-error">{badToken}</p>}
            </div>
          </DialogBody>
          <DialogFooter>
            <Button type="button" onClick={() => onOpenChange(false)}>
              Cancel
            </Button>
            <Button type="submit" variant="primary" disabled={disabled}>
              Add account
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

function EditAccountDialog({
  account: a,
  efforts,
  onOpenChange,
}: {
  account: ClaudeAccount;
  efforts: string[];
  onOpenChange: (open: boolean) => void;
}) {
  const modelId = useId();
  const effortId = useId();
  const save = useSaveClaudeAccount();
  const [model, setModel] = useState(a.model ?? "");
  const [effort, setEffort] = useState(a.effort ?? "");
  const [token, setToken] = useState<string | null>(null);
  const badToken = token === null ? null : tokenProblem(token);

  const changes: AccountChanges = {};
  if (model !== (a.model ?? "")) changes.model = model;
  if (effort !== (a.effort ?? "")) changes.effort = effort;
  if (token !== null && token.trim()) changes.token = token.trim();
  const changed = Object.keys(changes).length > 0;

  return (
    <Dialog open onOpenChange={onOpenChange}>
      <DialogContent>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            if (!changed || badToken) return;
            save.mutate(
              { name: a.name, version: a.version, changes },
              {
                onSuccess: () => {
                  toast(`Saved ${a.name}`, { variant: "success" });
                  onOpenChange(false);
                },
                onError: (err) =>
                  toast(
                    err instanceof IpcError && err.error.kind === "conflict"
                      ? "The account changed since this was opened"
                      : "Couldn't save the account",
                    {
                      description:
                        err instanceof IpcError && err.error.kind === "conflict"
                          ? "Open it again to see what changed."
                          : err.message,
                      variant: "error",
                    },
                  ),
              },
            );
          }}
        >
          <DialogHeader>
            <DialogTitle>{a.name}</DialogTitle>
            <DialogDescription>
              Its defaults, used when neither the run nor the agent chooses a model or effort.
            </DialogDescription>
          </DialogHeader>
          <DialogBody className="flex flex-col gap-4">
            <div className="flex flex-col gap-2">
              <Label htmlFor={modelId}>Model</Label>
              <ModelSelect id={modelId} value={model} onChange={setModel} />
              <p className="text-xs text-fg-subtle">
                “Latest” follows each new version; a numbered one stays on that version.
              </p>
            </div>
            <div className="flex flex-col gap-2">
              <Label htmlFor={effortId}>Effort</Label>
              <Select
                value={effort || DEFAULT}
                onValueChange={(v) => setEffort(v === DEFAULT ? "" : v)}
              >
                <SelectTrigger id={effortId} aria-label="Effort">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value={DEFAULT}>Default</SelectItem>
                  {efforts.map((e) => (
                    <SelectItem key={e} value={e}>
                      <span className="font-mono">{e}</span>
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </div>
            <div className="flex flex-col gap-2">
              <span className="text-sm font-medium text-fg">Token</span>
              {token === null ? (
                <div className="flex h-8 items-center gap-3">
                  <KeyRound className="size-3.5 shrink-0 text-fg-subtle" strokeWidth={1.5} />
                  <span
                    className="flex-1 font-mono text-xs text-fg-muted"
                    aria-label={`${a.name}'s token is ${a.tokenSet ? "set" : "not set"}`}
                  >
                    {a.tokenSet ? (a.tokenHint ?? "••••••••") : "Not set"}
                  </span>
                  <Button type="button" size="sm" onClick={() => setToken("")}>
                    {a.tokenSet ? "Replace" : "Set"}
                  </Button>
                </div>
              ) : (
                <>
                  <SetupTokenHelp />
                  <div className="flex items-center gap-2">
                    <Input
                      aria-label="New token"
                      type="password"
                      autoComplete="off"
                      spellCheck={false}
                      autoFocus
                      placeholder="sk-ant-oat01-…"
                      value={token}
                      onChange={(e) => setToken(e.target.value)}
                      aria-invalid={!!badToken}
                      className="font-mono text-xs aria-invalid:border-error/60"
                    />
                    <Button type="button" variant="ghost" size="sm" onClick={() => setToken(null)}>
                      Cancel
                    </Button>
                  </div>
                  {badToken ? (
                    <p className="text-xs text-error">{badToken}</p>
                  ) : (
                    <p className="text-xs text-fg-subtle">
                      Its year starts again from today when you save.
                    </p>
                  )}
                </>
              )}
            </div>
          </DialogBody>
          <DialogFooter>
            <Button type="button" onClick={() => onOpenChange(false)}>
              Cancel
            </Button>
            <Button
              type="submit"
              variant="primary"
              disabled={!changed || !!badToken || save.isPending}
            >
              Save
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

/** "Chill and FP_BAU name it…": what renaming or removing an account leaves behind. */
function UsedBy({ account: a, action }: { account: ClaudeAccount; action: string }) {
  if (a.usedBy.length === 0) return null;
  return (
    <span className="mt-2 block text-warning">
      <span className="font-mono">{a.usedBy.join(", ")}</span>{" "}
      {a.usedBy.length === 1 ? "names it as its" : "name it as their"} account, and{" "}
      {a.usedBy.length === 1 ? "isn't" : "aren't"} changed when you {action} it. Update{" "}
      {a.usedBy.length === 1 ? "it" : "them"} in Settings › Clients afterwards.
    </span>
  );
}

function RenameAccountDialog({
  account: a,
  onOpenChange,
}: {
  account: ClaudeAccount;
  onOpenChange: (open: boolean) => void;
}) {
  const rename = useRenameClaudeAccount();
  return (
    <NameDialog
      title={`Rename ${a.name}`}
      description={
        <>
          Agents and schedules that name it keep the old name.
          <UsedBy account={a} action="rename" />
        </>
      }
      initial={a.name}
      submitLabel="Rename"
      pending={rename.isPending}
      onOpenChange={onOpenChange}
      onSubmit={(to) =>
        rename.mutate(
          { name: a.name, to },
          {
            onSuccess: () => onOpenChange(false),
            onError: (err) =>
              toast("Couldn't rename it", { description: err.message, variant: "error" }),
          },
        )
      }
    />
  );
}

function RemoveAccountDialog({
  account: a,
  onOpenChange,
}: {
  account: ClaudeAccount;
  onOpenChange: (open: boolean) => void;
}) {
  const remove = useRemoveClaudeAccount();
  return (
    <ConfirmDialog
      title={`Remove ${a.name}?`}
      description={
        <>
          Its token and config folder go to the Trash. Runs that name it fail until you add it again
          or pick another.
          <UsedBy account={a} action="remove" />
        </>
      }
      confirmLabel="Remove"
      pending={remove.isPending}
      onOpenChange={onOpenChange}
      onConfirm={() =>
        remove.mutate(a.name, {
          onSuccess: () => {
            toast(`Removed ${a.name}`, { variant: "success" });
            onOpenChange(false);
          },
          onError: (err) =>
            toast("Couldn't remove it", { description: err.message, variant: "error" }),
        })
      }
    />
  );
}
