import { useState } from "react";
import { Link, useNavigate } from "react-router";
import { Download, Plus, Users } from "lucide-react";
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
import type { ClientSummary } from "@/lib/ipc";
import { clientNameProblem, clientPath } from "./names";
import { SHARED, useClients, useNewClient } from "./queries";

/** Settings › Clients: every client's settings, owned by DevSpace. */
export function ClientsCard() {
  const clients = useClients();
  const [adding, setAdding] = useState(false);

  return (
    <Card role="region" aria-label="Clients">
      <CardHeader className="flex flex-row items-start justify-between gap-4">
        <div className="flex flex-col gap-1.5">
          <CardTitle>Clients</CardTitle>
          <CardDescription>
            Each client's Jira, repository, Claude account, sandbox extras and connectors, in one
            place. Runner agents read these first; scripts take the logins their manifest names.
          </CardDescription>
        </div>
        <div className="flex shrink-0 items-center gap-2">
          <Button asChild>
            <Link to="/settings/import-clients">
              <Download strokeWidth={1.5} />
              Import from tools
            </Link>
          </Button>
          <Button onClick={() => setAdding(true)}>
            <Plus strokeWidth={1.5} />
            New client
          </Button>
        </div>
      </CardHeader>
      <CardContent className="flex flex-col gap-3">
        {clients.isPending ? (
          <Skeleton className="h-24 w-full" />
        ) : clients.error ? (
          <p className="text-sm text-error">Couldn't read the clients: {clients.error.message}</p>
        ) : (
          <>
            <Table aria-label="Clients">
              <TableHeader>
                <TableRow className="hover:bg-transparent">
                  <TableHead>Name</TableHead>
                  <TableHead>Jira project</TableHead>
                  <TableHead>Repository</TableHead>
                  <TableHead>Account</TableHead>
                  <TableHead>Connectors set</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                <TableRow>
                  <TableCell>
                    <Link
                      to={clientPath(SHARED)}
                      className="focus-ring rounded-sm font-medium text-fg hover:underline"
                    >
                      Shared settings
                    </Link>
                  </TableCell>
                  <TableCell colSpan={4} className="text-fg-muted">
                    {clients.data.shared.exists
                      ? `${clients.data.shared.set} ${clients.data.shared.set === 1 ? "setting" : "settings"} every client gets unless it sets its own`
                      : "None yet"}
                  </TableCell>
                </TableRow>
                {clients.data.clients.map((c) => (
                  <ClientRow key={c.name} client={c} />
                ))}
              </TableBody>
            </Table>
            {clients.data.clients.length === 0 && (
              <EmptyState
                icon={Users}
                title="No clients yet"
                description="Import them from jira-pickup, code-review and Workflows, or add one. Until then, runner agents read jira-pickup's files as before."
              />
            )}
            <p className="font-mono text-xs text-fg-subtle">{clients.data.displayDir}</p>
          </>
        )}
      </CardContent>
      {adding && <NewClientDialog onOpenChange={setAdding} />}
    </Card>
  );
}

function ClientRow({ client: c }: { client: ClientSummary }) {
  const ready = c.connectors.filter((x) => x.ready);
  const dash = <span className="text-fg-subtle">—</span>;
  return (
    <TableRow>
      <TableCell>
        <Link
          to={clientPath(c.name)}
          className="focus-ring rounded-sm font-mono text-fg hover:underline"
        >
          {c.name}
        </Link>
      </TableCell>
      <TableCell className="font-mono">{c.jiraProject ?? dash}</TableCell>
      <TableCell className="max-w-64 truncate font-mono" title={c.repo ?? undefined}>
        {c.repo ?? dash}
      </TableCell>
      <TableCell className="font-mono">{c.account ?? dash}</TableCell>
      <TableCell>
        {ready.length === 0 ? (
          dash
        ) : (
          <span className="flex flex-wrap gap-1" aria-label={`${c.name}'s connectors`}>
            {ready.map((x) => (
              <Badge key={x.service}>{x.name}</Badge>
            ))}
          </span>
        )}
      </TableCell>
    </TableRow>
  );
}

function NewClientDialog({ onOpenChange }: { onOpenChange: (open: boolean) => void }) {
  const create = useNewClient();
  const navigate = useNavigate();
  const [name, setName] = useState("");
  const problem = clientNameProblem(name.trim());

  return (
    <Dialog open onOpenChange={onOpenChange}>
      <DialogContent>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            const n = name.trim();
            if (!n || problem) return;
            create.mutate(n, {
              onSuccess: (view) => {
                toast(`Added ${view.name ?? n}`, {
                  description: "Fill in its settings and save.",
                  variant: "success",
                });
                onOpenChange(false);
                navigate(clientPath(view.name ?? n));
              },
              onError: (err) =>
                toast("Couldn't add the client", { description: err.message, variant: "error" }),
            });
          }}
        >
          <DialogHeader>
            <DialogTitle>New client</DialogTitle>
            <DialogDescription>
              Starts with every setting DevSpace knows, empty. It's private to you.
            </DialogDescription>
          </DialogHeader>
          <DialogBody className="flex flex-col gap-2">
            <Label htmlFor="new-client-name">Name</Label>
            <Input
              id="new-client-name"
              autoFocus
              placeholder="FP_BAU"
              value={name}
              onChange={(e) => setName(e.target.value)}
              aria-invalid={!!problem}
              className="font-mono aria-invalid:border-error/60"
            />
            {problem ? (
              <p className="text-xs text-error">{problem}</p>
            ) : (
              <p className="text-xs text-fg-subtle">Names are unique ignoring case.</p>
            )}
          </DialogBody>
          <DialogFooter>
            <Button type="button" onClick={() => onOpenChange(false)}>
              Cancel
            </Button>
            <Button
              type="submit"
              variant="primary"
              disabled={!name.trim() || !!problem || create.isPending}
            >
              Create
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
