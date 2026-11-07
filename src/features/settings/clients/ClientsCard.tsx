import { useState } from "react";
import { Link, useNavigate } from "react-router";
import { Download, FolderTree, Plus, Users } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { EmptyState } from "@/components/ui/empty-state";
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
import type { ClientSummary, RepoSummary } from "@/lib/ipc";
import { NameDialog } from "./dialogs";
import { GROUP_PATH, clientPath, repoPath } from "./names";
import { useClients, useNewClient } from "./queries";

/** Settings › Clients: each client with its repos, owned by DevSpace. */
export function ClientsCard() {
  const clients = useClients();
  const [adding, setAdding] = useState(false);
  const data = clients.data;

  return (
    <Card role="region" aria-label="Clients">
      <CardHeader className="flex flex-row items-start justify-between gap-4">
        <div className="flex flex-col gap-1.5">
          <CardTitle>Clients</CardTitle>
          <CardDescription>
            Each client holds what its repos share (Jira site, Claude account); each repo its own
            Jira project, folder and sandbox extras. Runner agents read these first.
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
            {data?.groupingNeeded && <GroupingBanner />}
            {data && data.clients.length + data.legacy.length > 0 ? (
              <Table aria-label="Clients">
                <TableHeader>
                  <TableRow className="hover:bg-transparent">
                    <TableHead>Name</TableHead>
                    <TableHead>Jira project</TableHead>
                    <TableHead>Repository</TableHead>
                    <TableHead>Account</TableHead>
                    <TableHead>Connectors</TableHead>
                  </TableRow>
                </TableHeader>
                <TableBody>
                  {data.clients.map((c) => (
                    <ClientRows key={c.name} client={c} />
                  ))}
                  {data.legacy.length > 0 && (
                    <>
                      <TableRow className="hover:bg-transparent">
                        <TableCell colSpan={5} className="text-xs text-fg-muted">
                          Not in a client yet
                        </TableCell>
                      </TableRow>
                      {data.legacy.map((r) => (
                        <RepoRow key={r.name} repo={r} />
                      ))}
                    </>
                  )}
                </TableBody>
              </Table>
            ) : (
              <EmptyState
                icon={Users}
                title="No clients yet"
                description="Import them from jira-pickup, code-review and Workflows, or add one. Until then, runner agents read jira-pickup's files as before."
              />
            )}
            {data && <p className="font-mono text-xs text-fg-subtle">{data.displayDir}</p>}
          </>
        )}
      </CardContent>
      {adding && <NewClientDialog onOpenChange={setAdding} />}
    </Card>
  );
}

/** Shown until Phase 16's flat files are grouped into clients. */
function GroupingBanner() {
  return (
    <div
      role="status"
      className="flex items-center gap-3 rounded-sm border border-warning/40 bg-warning/5 px-3 py-2 text-sm"
    >
      <FolderTree className="size-4 shrink-0 text-warning" strokeWidth={1.5} />
      <span className="flex-1 text-fg-muted">
        Your repos are still in the old flat layout. Group them into clients, so what they share is
        kept once.
      </span>
      <Button asChild size="sm">
        <Link to={GROUP_PATH}>Group into clients</Link>
      </Button>
    </div>
  );
}

const dash = <span className="text-fg-subtle">—</span>;

function ClientRows({ client: c }: { client: ClientSummary }) {
  return (
    <>
      <TableRow>
        <TableCell>
          <Link
            to={clientPath(c.name)}
            className="focus-ring rounded-sm font-medium text-fg hover:underline"
          >
            {c.name}
          </Link>
        </TableCell>
        <TableCell colSpan={2} className="text-fg-muted">
          {c.repos.length === 0
            ? "No repos yet"
            : `${c.repos.length} ${c.repos.length === 1 ? "repo" : "repos"}`}
        </TableCell>
        <TableCell className="font-mono">{c.account ?? dash}</TableCell>
        <TableCell />
      </TableRow>
      {c.repos.map((r) => (
        <RepoRow key={r.name} repo={r} nested />
      ))}
    </>
  );
}

function RepoRow({ repo: r, nested = false }: { repo: RepoSummary; nested?: boolean }) {
  const ready = r.connectors.filter((x) => x.connected);
  return (
    <TableRow>
      <TableCell className={nested ? "pl-8" : undefined}>
        <Link
          to={repoPath(r.client, r.name)}
          className="focus-ring rounded-sm font-mono text-fg hover:underline"
        >
          {r.name}
        </Link>
      </TableCell>
      <TableCell className="font-mono">{r.jiraProject ?? dash}</TableCell>
      <TableCell className="max-w-64 truncate font-mono" title={r.repo ?? undefined}>
        {r.repo ?? dash}
      </TableCell>
      <TableCell className="font-mono">{r.account ?? dash}</TableCell>
      <TableCell>
        {ready.length === 0 ? (
          dash
        ) : (
          <span className="flex flex-wrap gap-1" aria-label={`${r.name}'s connectors`}>
            {ready.map((x) => (
              <Badge
                key={x.service}
                variant={x.ready ? undefined : "warning"}
                title={x.ready ? undefined : `Needs ${x.missing.join(", ")}`}
              >
                {x.name}
              </Badge>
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
  return (
    <NameDialog
      title="New client"
      description="A customer, such as Chill. Its repos go under it and share its settings."
      placeholder="Chill"
      submitLabel="Create"
      pending={create.isPending}
      onOpenChange={onOpenChange}
      onSubmit={(name) =>
        create.mutate(name, {
          onSuccess: (view) => {
            toast(`Added ${view.name ?? name}`, {
              description: "Add its repos on its page.",
              variant: "success",
            });
            onOpenChange(false);
            navigate(clientPath(view.name ?? name));
          },
          onError: (err) =>
            toast("Couldn't add the client", { description: err.message, variant: "error" }),
        })
      }
    />
  );
}
