import { useState } from "react";
import { Link, useNavigate } from "react-router";
import { Download, FileWarning, Plus, Users } from "lucide-react";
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
import { clientPath, repoPath } from "./names";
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
            {data && data.strayFiles.length > 0 && <StrayFilesWarning files={data.strayFiles} />}
            {data && data.clients.length > 0 ? (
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

/**
 * Phase 16's flat files (`shared.env`, `<NAME>.env`) beside the client folders,
 * from a store that was never grouped. DevSpace never reads, moves or deletes
 * them, so it names them for the user to move by hand.
 */
function StrayFilesWarning({ files }: { files: string[] }) {
  return (
    <div
      role="status"
      aria-label="Files DevSpace doesn't read"
      className="flex items-start gap-3 rounded-sm border border-warning/40 bg-warning/5 px-3 py-2 text-sm"
    >
      <FileWarning className="mt-0.5 size-4 shrink-0 text-warning" strokeWidth={1.5} />
      <div className="flex flex-col gap-1 text-fg-muted">
        <span>
          DevSpace doesn't read{" "}
          {files.map((f, i) => (
            <span key={f}>
              {i > 0 && ", "}
              <code className="font-mono text-fg">{f}</code>
            </span>
          ))}
          : {files.length === 1 ? "it's" : "they're"} in the old flat layout, from before clients
          had folders.
        </span>
        <span>
          Move each repo's file into its client's folder by hand (and put shared.env's logins in
          Settings › Connectors), or open them in an older DevSpace to group them. DevSpace never
          moves or deletes them.
        </span>
      </div>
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
        <RepoRow key={r.name} repo={r} />
      ))}
    </>
  );
}

function RepoRow({ repo: r }: { repo: RepoSummary }) {
  const ready = r.connectors.filter((x) => x.connected);
  return (
    <TableRow>
      <TableCell className="pl-8">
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
