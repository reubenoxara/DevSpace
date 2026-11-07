import { useState } from "react";
import { Link, useNavigate, useParams } from "react-router";
import { Check, CircleAlert, Plug, Plus } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { EmptyState } from "@/components/ui/empty-state";
import { Input } from "@/components/ui/input";
import { Page } from "@/components/ui/page";
import { Skeleton } from "@/components/ui/skeleton";
import { Table, TableBody, TableCell, TableRow } from "@/components/ui/table";
import { toast } from "@/components/ui/toast-store";
import { ConflictBanner } from "@/features/config/ConflictBanner";
import { SecretValue, type Edit } from "@/features/config/DotenvEditor";
import { IpcError, type ConnectorSettings, type EnvChange, type RepoConnector } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { repoPath, sourceLabel } from "@/features/settings/clients/names";
import {
  useConnectorSettings,
  useSaveView,
  useTestClientConnector,
} from "@/features/settings/clients/queries";
import { LoginStatus } from "./ConnectorsCard";
import { connectorsPath } from "./paths";

export function ConnectorCrumb() {
  const { service = "" } = useParams();
  const settings = useConnectorSettings();
  const name = settings.data?.find((c) => c.id === service)?.name ?? service;
  return (
    <span data-tauri-drag-region aria-current="page" className="font-medium text-fg">
      {name}
    </span>
  );
}

/** `/settings/connectors/<service>`: your login, its reads, and each repo with a test read. */
export function ConnectorPage() {
  const { service = "" } = useParams();
  const settings = useConnectorSettings();
  const connector = settings.data?.find((c) => c.id === service);

  if (settings.isPending) {
    return (
      <Page title={service}>
        <Skeleton className="h-64 w-full" />
      </Page>
    );
  }
  if (!connector) {
    return (
      <Page title={service}>
        <EmptyState
          icon={Plug}
          title="No such connector"
          description={
            settings.error ? (
              `Couldn't read the connectors: ${settings.error.message}`
            ) : (
              <Link to={connectorsPath}>Back to Connectors</Link>
            )
          }
        />
      </Page>
    );
  }
  return (
    <Page title={connector.name} description={connector.description}>
      <div className="flex flex-col gap-8">
        <section aria-label="Your login" className="flex flex-col gap-2">
          <div className="flex items-center gap-3">
            <h2 className="text-sm font-medium text-fg">Your login</h2>
            <LoginStatus connector={connector} />
          </div>
          <p className="text-sm text-fg-muted">{connector.login}</p>
          {connector.loginKeys.length > 0 && (
            <LoginForm
              key={connector.loginsVersion}
              connector={connector}
              onReload={() => void settings.refetch()}
            />
          )}
        </section>

        <section aria-label="Reads" className="flex flex-col gap-2">
          <h2 className="text-sm font-medium text-fg">Reads</h2>
          <ul className="divide-y divide-border rounded-md border border-border bg-bg-subtle">
            {connector.reads.map((r) => (
              <li key={r.id} className="flex flex-col gap-1 px-4 py-2.5">
                <span className="flex items-center gap-2">
                  <span className="text-sm text-fg">{r.label}</span>
                  <Badge>{r.before ? "Before or during" : "During only"}</Badge>
                </span>
                <span className="text-sm text-fg-muted">{r.description}</span>
                {r.before && (
                  <span className="text-xs text-fg-subtle">Before the run: {r.before}</span>
                )}
              </li>
            ))}
          </ul>
          <p className="text-xs text-fg-subtle">
            Which reads an agent may use is chosen on its Agent tab, under Connectors.
          </p>
        </section>

        <section aria-label="Repos" className="flex flex-col gap-2">
          <div className="flex items-center justify-between gap-4">
            <h2 className="text-sm font-medium text-fg">Connected repos</h2>
            <AddToRepo connector={connector} />
          </div>
          {connector.repos.length === 0 ? (
            <p className="text-sm text-fg-muted">
              Not connected to any repo yet. Runs read {connector.name} only on the repos it's added
              to.
            </p>
          ) : (
            <ul className="divide-y divide-border rounded-md border border-border bg-bg-subtle">
              {connector.repos.map((r) => (
                <RepoRow key={r.repo} service={connector} repo={r} />
              ))}
            </ul>
          )}
        </section>
      </div>
    </Page>
  );
}

/** The service's login keys in `logins.env`: secrets as a hint, replaced from an empty field. */
function LoginForm({
  connector,
  onReload,
}: {
  connector: ConnectorSettings;
  onReload: () => void;
}) {
  const save = useSaveView("logins", null);
  const [edits, setEdits] = useState<Record<string, Edit>>({});
  const [conflict, setConflict] = useState(false);
  const setEdit = (key: string, edit: Edit | null) =>
    setEdits((prev) => {
      const next = { ...prev };
      if (edit) next[key] = edit;
      else delete next[key];
      return next;
    });

  const changes: EnvChange[] = connector.loginKeys.flatMap((v): EnvChange[] => {
    const edit = edits[v.key];
    if (!edit || edit.kind !== "set") return [];
    if (edit.value === "" && v.empty) return [];
    if (!v.secret && v.value === edit.value) return [];
    return [{ kind: "set", key: v.key, value: edit.value }];
  });

  const submit = () =>
    save.mutate(
      { version: connector.loginsVersion, changes },
      {
        onSuccess: () => toast(`Saved your ${connector.name} login`, { variant: "success" }),
        onError: (err) => {
          if (err instanceof IpcError && err.error.kind === "conflict") setConflict(true);
          else toast("Couldn't save", { description: err.message, variant: "error" });
        },
      },
    );

  return (
    <div className="flex flex-col gap-3">
      {conflict && <ConflictBanner name="Your logins" onReload={onReload} />}
      <Table aria-label={`${connector.name} login`}>
        <TableBody>
          {connector.loginKeys.map((v) => {
            const edit = edits[v.key];
            // Your own login is in `logins.env`; anything else is where it's still read from.
            const elsewhere = v.from && v.from !== "logins";
            return (
              <TableRow key={v.key} className="hover:bg-transparent">
                <TableCell className="w-[38%] font-mono text-xs text-fg">{v.key}</TableCell>
                <TableCell>
                  {v.secret ? (
                    <SecretValue variable={v} edit={edit} onEdit={(e) => setEdit(v.key, e)} />
                  ) : (
                    <Input
                      aria-label={v.key}
                      value={edit?.kind === "set" ? edit.value : (v.value ?? "")}
                      placeholder="Not set"
                      onChange={(e) =>
                        setEdit(
                          v.key,
                          e.target.value === (v.value ?? "")
                            ? null
                            : { kind: "set", value: e.target.value },
                        )
                      }
                      className="font-mono text-xs"
                    />
                  )}
                </TableCell>
                <TableCell className="w-48">
                  {elsewhere && <Badge>{sourceLabel(v)}</Badge>}
                </TableCell>
              </TableRow>
            );
          })}
        </TableBody>
      </Table>
      <div className="flex items-center justify-between gap-4">
        <span className="text-xs text-fg-subtle">
          Saved in your logins, private to you (600), for every client.
        </span>
        <Button
          variant="primary"
          disabled={changes.length === 0 || save.isPending || conflict}
          onClick={submit}
        >
          Save
        </Button>
      </div>
    </div>
  );
}

/** Opens a repo's page with this service's connect dialog. */
function AddToRepo({ connector }: { connector: ConnectorSettings }) {
  const navigate = useNavigate();
  if (connector.otherRepos.length === 0) return null;
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button size="sm">
          <Plus strokeWidth={1.5} />
          Add to a repo
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end">
        {connector.otherRepos.map((r) => (
          <DropdownMenuItem
            key={r.repo}
            onSelect={() =>
              navigate(`${repoPath(r.client, r.repo)}?connect=${encodeURIComponent(connector.id)}`)
            }
          >
            <span className="font-mono">
              {r.client && <span className="text-fg-subtle">{r.client} › </span>}
              {r.repo}
            </span>
          </DropdownMenuItem>
        ))}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

function RepoRow({ service, repo: r }: { service: ConnectorSettings; repo: RepoConnector }) {
  const test = useTestClientConnector();
  return (
    <li className="flex flex-col gap-1.5 px-4 py-2.5" aria-label={r.repo}>
      <div className="flex items-center gap-3">
        <Link to={repoPath(r.client, r.repo)} className="font-mono text-[13px] text-fg">
          {r.client && <span className="text-fg-subtle">{r.client} › </span>}
          {r.repo}
        </Link>
        {r.ready ? (
          <span className="flex items-center gap-1 text-xs text-success">
            <Check className="size-3.5" strokeWidth={1.5} />
            Set up
          </span>
        ) : (
          <span className="flex items-center gap-1 text-xs text-warning">
            <CircleAlert className="size-3.5" strokeWidth={1.5} />
            Needs {r.missing.join(", ")}
          </span>
        )}
        <Button
          size="sm"
          className="ml-auto"
          disabled={!r.ready || test.isPending}
          aria-label={`Test ${r.repo}`}
          onClick={() => test.mutate({ name: r.repo, service: service.id })}
        >
          {test.isPending ? "Testing…" : "Test"}
        </Button>
      </div>
      {r.keys.length > 0 && (
        <ul
          className="flex flex-wrap gap-x-4 gap-y-1 text-xs"
          aria-label={`Where ${r.repo}'s settings come from`}
        >
          {r.keys.map((k) => (
            <li key={k.key} className="flex items-center gap-1.5">
              <span className="font-mono text-fg-muted">{k.key}</span>
              <span className={cn(k.from ? "text-fg-subtle" : "text-warning")}>
                {k.from ? sourceLabel({ from: k.from, fromName: r.client }) : "Not set"}
              </span>
            </li>
          ))}
        </ul>
      )}
      {test.data && (
        <span role="status" className="text-xs text-success">
          {test.data}
        </span>
      )}
      {test.error && (
        <span role="status" className="text-xs text-error">
          {test.error.message}
        </span>
      )}
    </li>
  );
}
