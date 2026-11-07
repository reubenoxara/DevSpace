import { useState } from "react";
import { Link, useNavigate, useParams } from "react-router";
import { FolderGit2, PencilLine, Plus, Trash2, Users } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";
import { Page } from "@/components/ui/page";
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
import type { ClientView, RepoSummary } from "@/lib/ipc";
import { ClientConnectors } from "./ClientConnectors";
import { ConfirmDialog, NameDialog } from "./dialogs";
import { clientPath, repoPath, sameName } from "./names";
import { useClientView, useClients, useDeleteClient, useNewRepo, useRenameClient } from "./queries";
import { RepoPage } from "./RepoPage";
import { SettingsForm } from "./SettingsForm";

/** The client named in the URL, as a crumb; a link when a repo's page is open under it. */
export function ClientCrumb() {
  const { name = "", repo } = useParams();
  if (repo) {
    return (
      <Link
        to={clientPath(name)}
        className="focus-ring rounded-sm text-fg-muted transition-colors hover:text-fg"
      >
        {name}
      </Link>
    );
  }
  return (
    <span data-tauri-drag-region aria-current="page" className="font-medium text-fg">
      {name}
    </span>
  );
}

/**
 * `/settings/clients/<name>`: a client's page, or a repo in Phase 16's flat
 * layout (which has no client yet) until it's grouped.
 */
export function ClientRoute() {
  const { name = "" } = useParams();
  const list = useClients();
  if (list.isPending) {
    return (
      <Page title={name}>
        <Skeleton className="h-64 w-full" />
      </Page>
    );
  }
  const data = list.data;
  if (data?.clients.some((c) => sameName(c.name, name))) return <ClientPage name={name} />;
  const legacy = data?.legacy.find((r) => sameName(r.name, name));
  if (legacy) return <RepoPage name={legacy.name} />;
  return (
    <Page title={name}>
      <EmptyState
        icon={Users}
        title="No such client"
        description={
          list.error ? (
            `Couldn't read the clients: ${list.error.message}`
          ) : (
            <Link to="/settings">Back to Settings</Link>
          )
        }
      />
    </Page>
  );
}

function ClientPage({ name }: { name: string }) {
  const query = useClientView(name);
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
  return <ClientBody view={query.data} onReload={() => void query.refetch()} />;
}

function ClientBody({ view, onReload }: { view: ClientView; onReload: () => void }) {
  const name = view.name ?? "";
  const [renaming, setRenaming] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const [adding, setAdding] = useState(false);
  const hasRepos = view.repos.length > 0;

  return (
    <Page
      title={name}
      description="What this client's repos share. A repo's own value wins over the client's."
      actions={
        <>
          <Button onClick={() => setRenaming(true)}>
            <PencilLine strokeWidth={1.5} />
            Rename
          </Button>
          <Tooltip content={hasRepos ? "Move or delete its repos first" : "Move it to the Trash"}>
            <span>
              <Button
                variant="destructive-ghost"
                disabled={hasRepos}
                onClick={() => setDeleting(true)}
              >
                <Trash2 strokeWidth={1.5} />
                Delete
              </Button>
            </span>
          </Tooltip>
        </>
      }
    >
      <div className="flex flex-col gap-8">
        <p className="font-mono text-xs text-fg-subtle">{view.displayPath}</p>

        <section aria-label="Repos" className="flex flex-col gap-2">
          <div className="flex items-center justify-between gap-4">
            <h2 className="text-base font-semibold tracking-tight">Repos</h2>
            <Button size="sm" onClick={() => setAdding(true)}>
              <Plus strokeWidth={1.5} />
              New repo
            </Button>
          </div>
          {hasRepos ? (
            <ReposTable client={name} repos={view.repos} />
          ) : (
            <EmptyState
              icon={FolderGit2}
              title="No repos yet"
              description="Add one for each setup of this client, such as Chill_Backend. Runs pick a repo by its name."
            />
          )}
        </section>

        <ClientConnectors view={view} />

        {/* A new version (after a save or a reload) starts a fresh draft. */}
        <SettingsForm key={view.version} view={view} onReload={onReload} />
      </div>
      {renaming && <RenameClientDialog name={name} onOpenChange={setRenaming} />}
      {deleting && <DeleteClientDialog name={name} onOpenChange={setDeleting} />}
      {adding && <NewRepoDialog client={name} onOpenChange={setAdding} />}
    </Page>
  );
}

function ReposTable({ client, repos }: { client: string; repos: RepoSummary[] }) {
  const dash = <span className="text-fg-subtle">—</span>;
  return (
    <Table aria-label={`${client}'s repos`}>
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
        {repos.map((r) => {
          const ready = r.connectors.filter((x) => x.connected);
          return (
            <TableRow key={r.name}>
              <TableCell>
                <Link
                  to={repoPath(client, r.name)}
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
                  <span className="flex flex-wrap gap-1">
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
        })}
      </TableBody>
    </Table>
  );
}

function RenameClientDialog({
  name,
  onOpenChange,
}: {
  name: string;
  onOpenChange: (open: boolean) => void;
}) {
  const rename = useRenameClient();
  const navigate = useNavigate();
  return (
    <NameDialog
      title={`Rename ${name}`}
      description="Its repos keep their names, so runs and schedules still find them."
      initial={name}
      submitLabel="Rename"
      pending={rename.isPending}
      onOpenChange={onOpenChange}
      onSubmit={(to) =>
        rename.mutate(
          { name, to },
          {
            onSuccess: (view) => {
              onOpenChange(false);
              navigate(clientPath(view.name ?? to), { replace: true });
            },
            onError: (err) =>
              toast("Couldn't rename it", { description: err.message, variant: "error" }),
          },
        )
      }
    />
  );
}

function DeleteClientDialog({
  name,
  onOpenChange,
}: {
  name: string;
  onOpenChange: (open: boolean) => void;
}) {
  const remove = useDeleteClient();
  const navigate = useNavigate();
  return (
    <ConfirmDialog
      title={`Delete ${name}?`}
      description="Its folder goes to the Trash, so Finder can put it back."
      confirmLabel="Move to the Trash"
      pending={remove.isPending}
      onOpenChange={onOpenChange}
      onConfirm={() =>
        remove.mutate(name, {
          onSuccess: () => {
            toast(`Moved ${name} to the Trash`, { variant: "success" });
            navigate("/settings");
          },
          onError: (err) =>
            toast("Couldn't delete it", { description: err.message, variant: "error" }),
        })
      }
    />
  );
}

function NewRepoDialog({
  client,
  onOpenChange,
}: {
  client: string;
  onOpenChange: (open: boolean) => void;
}) {
  const create = useNewRepo();
  const navigate = useNavigate();
  return (
    <NameDialog
      title={`New repo in ${client}`}
      description="One setup of this client. Runs, schedules and pipelines pick it by this name."
      placeholder={`${client}_Backend`}
      submitLabel="Create"
      note="Repo names are unique across every client, ignoring case."
      pending={create.isPending}
      onOpenChange={onOpenChange}
      onSubmit={(name) =>
        create.mutate(
          { client, name },
          {
            onSuccess: (view) => {
              onOpenChange(false);
              navigate(repoPath(view.client ?? client, view.name ?? name));
            },
            onError: (err) =>
              toast("Couldn't add the repo", { description: err.message, variant: "error" }),
          },
        )
      }
    />
  );
}
