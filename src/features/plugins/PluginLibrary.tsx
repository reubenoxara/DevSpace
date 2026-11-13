import { Fragment, useId, useState } from "react";
import { Link, useNavigate, useParams } from "react-router";
import { Bot, CircleAlert, Download, Plus, Puzzle } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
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
import { Input } from "@/components/ui/input";
import { Page } from "@/components/ui/page";
import { Skeleton } from "@/components/ui/skeleton";
import { toast } from "@/components/ui/toast-store";
import { DiffView } from "@/features/outputs/DiffView";
import { ipc, type PluginItem, type PluginScript, type Project, type SpottedRole } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import {
  pluginCounts,
  pluginPath,
  plural,
  shortCommit as short,
} from "@/features/agent-editor/model";
import {
  useAddPlugin,
  useCheckPluginUpdate,
  useDownloadPlugin,
  useFindPlugins,
  usePluginLibrary,
  useRemovePlugin,
  useUpdatePlugin,
} from "@/features/agent-editor/queries";
import { pluginItemPath } from "./pluginItem";
import { ClaudeCodeSection, ClaudeCodeSwitch, HooksAndServers } from "./ClaudeCode";
import { ClaudeChatSection, ClaudeChatSwitch } from "./Chat";
import { useClaudeChatPlugins, useClaudeCodePlugins } from "./queries";

/** A project's plugin library on the Plugins page, each with its In Claude Code switch. */
export function PluginsSection({ project, titled }: { project: Project; titled: boolean }) {
  const library = usePluginLibrary(project.id);
  const claude = useClaudeCodePlugins(project.id);
  const chat = useClaudeChatPlugins(project.id);
  const plugins = library.data?.plugins ?? [];

  return (
    <section aria-label={titled ? project.name : "Library"} className="flex flex-col gap-3">
      <header className="flex items-end justify-between gap-4">
        <div className="flex flex-col gap-1">
          {titled && <h2 className="text-base font-semibold tracking-tight">{project.name}</h2>}
          <p className="text-sm text-fg-muted">
            Pinned to one commit each
            {library.data && (
              <>
                {" "}
                in <span className="font-mono text-xs">{library.data.displayFile}</span>
              </>
            )}
            .
          </p>
          {claude.data?.problem && (
            <p role="alert" className="text-sm text-warning">
              Claude Code: {claude.data.problem}
            </p>
          )}
        </div>
        <AddPluginButton projectId={project.id} />
      </header>
      {library.isPending ? (
        <Skeleton className="h-14 w-full" />
      ) : library.error ? (
        <p className="text-sm text-error">Couldn't read the library: {library.error.message}</p>
      ) : plugins.length === 0 ? (
        <p className="text-sm text-fg-muted">
          No plugins yet. Add one from a GitHub repository, e.g. mattpocock/skills.
        </p>
      ) : (
        <ul className="divide-y divide-border overflow-hidden rounded-md border border-border bg-bg-subtle">
          {plugins.map((p) => (
            <li
              key={p.name}
              className="flex items-center gap-4 pr-4 transition-colors hover:bg-bg-hover"
            >
              <Link
                to={pluginPath(project.id, p.name)}
                className="focus-ring flex min-w-0 flex-1 items-center gap-4 py-3 pl-4"
              >
                <div className="flex size-8 shrink-0 items-center justify-center rounded-sm border border-border bg-bg">
                  <Puzzle className="size-4 text-fg-muted" strokeWidth={1.5} />
                </div>
                <div className="flex min-w-0 flex-1 flex-col">
                  <span className="flex items-baseline gap-2">
                    <span className="text-sm font-medium text-fg">{p.name}</span>
                    <span className="font-mono text-xs text-fg-subtle">
                      {p.repo}@{short(p.commit)}
                    </span>
                  </span>
                  {p.description && (
                    <span className="truncate text-sm text-fg-muted">{p.description}</span>
                  )}
                  {claude.data?.plugins.find((c) => c.name === p.name)?.error && (
                    <span className="truncate text-xs text-error">
                      {claude.data.plugins.find((c) => c.name === p.name)!.error}
                    </span>
                  )}
                </div>
                <div className="flex shrink-0 items-center gap-2">
                  {p.downloaded ? (
                    <span className="text-xs text-fg-muted">{pluginCounts(p)}</span>
                  ) : (
                    <Badge variant="warning">Not downloaded</Badge>
                  )}
                </div>
              </Link>
              <div role="group" aria-label="Use in" className="flex shrink-0 items-center gap-4">
                <ClaudeCodeSwitch
                  projectId={project.id}
                  plugin={p}
                  status={claude.data}
                  loading={claude.isPending}
                  label="Code"
                />
                <ClaudeChatSwitch
                  projectId={project.id}
                  plugin={p}
                  state={chat.data?.find((c) => c.name === p.name)}
                  loading={chat.isPending}
                  label="Chat"
                />
              </div>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

function AddPluginButton({ projectId }: { projectId: string }) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <Button size="sm" onClick={() => setOpen(true)}>
        <Plus strokeWidth={1.5} />
        Add plugin
      </Button>
      {open && <AddPluginDialog projectId={projectId} onClose={() => setOpen(false)} />}
    </>
  );
}

function AddPluginDialog({ projectId, onClose }: { projectId: string; onClose: () => void }) {
  const navigate = useNavigate();
  const inputId = useId();
  const find = useFindPlugins();
  const add = useAddPlugin(projectId);
  const [repo, setRepo] = useState("");
  const [picked, setPicked] = useState<string | null>(null);
  const found = find.data;
  const choice = picked ?? found?.plugins.find((p) => !p.problem)?.name ?? null;

  const submit = () => {
    if (!found) {
      if (repo.trim()) find.mutate(repo.trim());
      return;
    }
    if (!choice) return;
    add.mutate(
      { repo: found.repo, name: choice },
      {
        onSuccess: () => {
          onClose();
          toast(`Added ${choice}`, { variant: "success" });
          void navigate(pluginPath(projectId, choice));
        },
      },
    );
  };
  const error = find.error ?? add.error;

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            submit();
          }}
        >
          <DialogHeader>
            <DialogTitle>Add a plugin</DialogTitle>
            <DialogDescription>
              DevSpace downloads the repository from GitHub with git and pins the plugin to its
              latest commit. A repository of plain skills (one the Skills CLI installs from) is
              added as one plugin. Nothing in it runs until an agent uses it, and then only its
              skills, sub-agents and commands.
            </DialogDescription>
          </DialogHeader>
          <DialogBody className="flex flex-col gap-4">
            <div className="flex flex-col gap-1.5">
              <label htmlFor={inputId} className="text-sm font-medium text-fg">
                GitHub repository
              </label>
              <Input
                id={inputId}
                autoFocus
                placeholder="mattpocock/skills"
                value={repo}
                disabled={!!found}
                onChange={(e) => setRepo(e.target.value)}
                className="font-mono"
              />
            </div>
            {found && (
              <fieldset className="flex flex-col gap-2">
                <legend className="mb-1.5 text-sm font-medium text-fg">
                  {found.plugins.length === 1 ? "Plugin" : "Pick a plugin"}
                </legend>
                {found.plugins.map((p) => (
                  <label
                    key={p.name}
                    className={cn(
                      "flex items-start gap-3 rounded-md border border-border px-3 py-2.5",
                      p.problem ? "opacity-60" : "cursor-pointer hover:bg-bg-hover",
                      choice === p.name && "border-border-strong bg-bg-hover",
                    )}
                  >
                    <input
                      type="radio"
                      name="plugin"
                      value={p.name}
                      disabled={!!p.problem}
                      checked={choice === p.name}
                      onChange={() => setPicked(p.name)}
                      className="mt-1 accent-accent"
                    />
                    <span className="flex min-w-0 flex-col gap-0.5">
                      <span className="flex items-baseline gap-2">
                        <span className="text-sm font-medium text-fg">{p.name}</span>
                        {p.version && (
                          <span className="font-mono text-xs text-fg-subtle">{p.version}</span>
                        )}
                      </span>
                      {p.description && (
                        <span className="line-clamp-2 text-xs text-fg-muted">{p.description}</span>
                      )}
                      {p.problem && <span className="text-xs text-warning">{p.problem}</span>}
                    </span>
                  </label>
                ))}
              </fieldset>
            )}
            {error && (
              <p role="alert" className="text-sm text-error">
                {error.message}
              </p>
            )}
          </DialogBody>
          <DialogFooter>
            <Button type="button" onClick={onClose}>
              Cancel
            </Button>
            {found ? (
              <Button type="submit" variant="primary" disabled={!choice || add.isPending}>
                {add.isPending ? "Adding…" : "Add plugin"}
              </Button>
            ) : (
              <Button type="submit" variant="primary" disabled={!repo.trim() || find.isPending}>
                {find.isPending ? "Downloading…" : "Find plugins"}
              </Button>
            )}
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

export function PluginCrumb() {
  const { projectId = "", name = "", item } = useParams();
  // A link back while one of its skills is open.
  if (item) {
    return (
      <Link
        to={pluginPath(projectId, name)}
        className="focus-ring rounded-sm text-fg-muted transition-colors hover:text-fg"
      >
        {name}
      </Link>
    );
  }
  return (
    <span data-tauri-drag-region className="font-medium text-fg">
      {name}
    </span>
  );
}

/** One plugin: what it holds, what never loads, updates and removing it. */
export function PluginPage() {
  const { projectId = "", name = "" } = useParams();
  const navigate = useNavigate();
  const library = usePluginLibrary(projectId);
  const download = useDownloadPlugin(projectId);
  const check = useCheckPluginUpdate(projectId);
  const update = useUpdatePlugin(projectId);
  const remove = useRemovePlugin(projectId);
  const claude = useClaudeCodePlugins(projectId);
  const chat = useClaudeChatPlugins(projectId);
  const [updating, setUpdating] = useState(false);
  const [removing, setRemoving] = useState(false);
  const plugin = library.data?.plugins.find((p) => p.name === name);

  if (library.isPending) {
    return (
      <Page title={name}>
        <Skeleton className="h-40 w-full" />
      </Page>
    );
  }
  if (!plugin) {
    return (
      <Page title={name}>
        <EmptyState
          icon={Puzzle}
          title="No such plugin"
          description={
            <>
              It isn't in the library. <Link to="/plugins">Back to Plugins</Link>
            </>
          }
        />
      </Page>
    );
  }

  const itemAt = (id: string) => pluginItemPath(projectId, plugin.name, id);
  const inClaudeCode = claude.data?.plugins.find((p) => p.name === plugin.name);
  const inChat = chat.data?.find((p) => p.name === plugin.name);
  const failed = (what: string) => (err: Error) =>
    toast(what, { description: err.message, variant: "error" });

  return (
    <Page
      title={plugin.name}
      description={plugin.description ?? undefined}
      actions={
        <div className="flex items-center gap-2">
          <Button
            size="sm"
            disabled={check.isPending}
            onClick={() =>
              check.mutate(plugin.name, {
                onSuccess: () => setUpdating(true),
                onError: failed("Couldn't check for updates"),
              })
            }
          >
            {check.isPending ? "Checking…" : "Check for updates"}
          </Button>
          <Button size="sm" variant="destructive-ghost" onClick={() => setRemoving(true)}>
            Remove
          </Button>
        </div>
      }
    >
      <div className="flex flex-col gap-8">
        <dl className="grid grid-cols-[120px_1fr] gap-x-6 gap-y-2 text-sm">
          <dt className="text-fg-muted">Repository</dt>
          <dd>
            <button
              type="button"
              className="focus-ring font-mono text-xs text-accent hover:underline"
              onClick={() => void ipc.openUrl(`https://github.com/${plugin.repo}`)}
            >
              {plugin.repo}
            </button>
            {plugin.path !== "." && (
              <span className="font-mono text-xs text-fg-subtle"> / {plugin.path}</span>
            )}
          </dd>
          <dt className="text-fg-muted">Pinned to</dt>
          <dd className="font-mono text-xs" title={plugin.commit}>
            {short(plugin.commit)}
            {plugin.version && <span className="text-fg-subtle"> · version {plugin.version}</span>}
          </dd>
        </dl>

        <ClaudeCodeSection
          projectId={projectId}
          plugin={plugin}
          status={claude.data}
          loading={claude.isPending}
        />
        <ClaudeChatSection
          projectId={projectId}
          plugin={plugin}
          state={inChat}
          loading={chat.isPending}
        />

        {!plugin.downloaded ? (
          <div
            role="alert"
            className="flex items-center justify-between gap-4 rounded-md border border-warning/40 bg-warning/5 px-4 py-3 text-sm"
          >
            <span className="flex items-center gap-2 text-fg">
              <CircleAlert className="size-4 text-warning" strokeWidth={1.5} />
              This Mac doesn't have the pinned version yet. Agents that use it won't start until it
              does.
            </span>
            <Button
              size="sm"
              disabled={download.isPending}
              onClick={() =>
                download.mutate(plugin.name, { onError: failed("Couldn't download it") })
              }
            >
              <Download strokeWidth={1.5} />
              {download.isPending ? "Downloading…" : "Download"}
            </Button>
          </div>
        ) : (
          plugin.contents && (
            <>
              <ItemList title="Skills" items={plugin.contents.skills} at={itemAt} />
              <ItemList title="Sub-agents" items={plugin.contents.agents} at={itemAt} />
              <ItemList title="Commands" items={plugin.contents.commands} at={itemAt} />
              <ScriptList scripts={plugin.contents.scripts} />
              <HooksAndServers
                projectId={projectId}
                plugin={plugin}
                notLoaded={plugin.contents.notLoaded}
                extras={plugin.contents.extras}
                state={inClaudeCode}
              />
            </>
          )
        )}
      </div>

      <Dialog open={updating} onOpenChange={setUpdating}>
        <DialogContent className="max-w-3xl">
          <DialogHeader>
            <DialogTitle>Updates to {plugin.name}</DialogTitle>
            <DialogDescription>
              {!check.data || check.data.latest === check.data.current
                ? `It's pinned to the latest commit of ${plugin.repo}.`
                : `${plural(check.data.commits, "commit", "commits")} changed the plugin since ${short(check.data.current)}. Agents use the new version from their next run${inClaudeCode?.on ? ", and Claude Code gets it for new sessions" : ""}${inChat?.on ? ". Its skills are exported again for chat: upload them to claude.ai again" : ""}.`}
            </DialogDescription>
          </DialogHeader>
          {check.data && check.data.latest !== check.data.current && (
            <DialogBody className="flex max-h-[60vh] flex-col gap-2 overflow-y-auto">
              <ChangedScripts
                changed={check.data.changedScripts}
                scripts={plugin.contents?.scripts ?? []}
              />
              {check.data.diff ? (
                <DiffView diff={check.data.diff} />
              ) : (
                <p className="text-sm text-fg-muted">No changes inside the plugin's folder.</p>
              )}
              {check.data.truncated && (
                <p className="text-xs text-fg-subtle">The diff is cut short; it's long.</p>
              )}
            </DialogBody>
          )}
          <DialogFooter>
            <Button onClick={() => setUpdating(false)}>Close</Button>
            {check.data && check.data.latest !== check.data.current && (
              <Button
                variant="primary"
                disabled={update.isPending}
                onClick={() =>
                  update.mutate(
                    { name: plugin.name, commit: check.data!.latest },
                    {
                      onSuccess: () => {
                        setUpdating(false);
                        toast(`Updated ${plugin.name} to ${short(check.data!.latest)}`, {
                          variant: "success",
                        });
                      },
                      onError: failed("Couldn't update it"),
                    },
                  )
                }
              >
                Update to {short(check.data.latest)}
              </Button>
            )}
          </DialogFooter>
        </DialogContent>
      </Dialog>

      <Dialog open={removing} onOpenChange={setRemoving}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Remove {plugin.name}?</DialogTitle>
            <DialogDescription>
              It leaves the library. Agents that use it stop before their next run until it's
              unticked in their Plugins.
              {inClaudeCode?.on &&
                " It's on in your own Claude Code, so DevSpace uninstalls it there first."}
              {inChat?.on &&
                " Its zips for chat are deleted; remove its skills from claude.ai yourself."}
            </DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <Button onClick={() => setRemoving(false)}>Cancel</Button>
            <Button
              variant="destructive"
              disabled={remove.isPending}
              onClick={() =>
                remove.mutate(plugin.name, {
                  onSuccess: () => {
                    toast(`Removed ${plugin.name}`);
                    void navigate("/plugins");
                  },
                  onError: failed("Couldn't remove it"),
                })
              }
            >
              Remove
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </Page>
  );
}

function ItemList({
  title,
  items,
  at,
}: {
  title: string;
  items: PluginItem[];
  /** The item's page, to read how it works. */
  at: (id: string) => string;
}) {
  if (items.length === 0) return null;
  return (
    <section aria-label={title} className="flex flex-col gap-2">
      <h2 className="text-sm font-medium text-fg">
        {title} <span className="text-fg-subtle">{items.length}</span>
      </h2>
      <ul className="divide-y divide-border rounded-md border border-border bg-bg-subtle">
        {items.map((item) => (
          <li key={item.id} className="flex flex-col gap-1 px-4 py-2.5">
            <Link
              to={at(item.id)}
              className="focus-ring self-start rounded-sm font-mono text-[13px] text-fg hover:underline"
            >
              {item.name}
            </Link>
            {item.description && (
              <span className="line-clamp-2 text-sm text-fg-muted">{item.description}</span>
            )}
            {item.warnings.length > 0 && <ItemWarnings warnings={item.warnings} />}
            {item.roles.length > 0 && <ItemRoles roles={item.roles} />}
          </li>
        ))}
      </ul>
    </section>
  );
}

/** A plugin's scripts: what runs each, what its skill says of it, and who ticks it. */
function ScriptList({ scripts }: { scripts: PluginScript[] }) {
  if (scripts.length === 0) return null;
  return (
    <section aria-label="Scripts" className="flex flex-col gap-2">
      <h2 className="text-sm font-medium text-fg">
        Scripts <span className="text-fg-subtle">{scripts.length}</span>
      </h2>
      <p className="text-sm text-fg-muted">
        An agent that ticks one in its Plugins may run it, by its exact path with its interpreter,
        inside its sandbox. DevSpace never runs them.
      </p>
      <ul className="divide-y divide-border rounded-md border border-border bg-bg-subtle">
        {scripts.map((s) => (
          <li key={s.id} className="flex flex-col gap-1 px-4 py-2.5">
            <span className="flex flex-wrap items-baseline gap-2">
              <span className="font-mono text-[13px] text-fg">{s.file}</span>
              <span className="font-mono text-xs text-fg-subtle">
                {s.interpreter} · {s.skill}
              </span>
              {s.test && <Badge>Test</Badge>}
            </span>
            {s.mentions.map((m) => (
              <span key={m} className="line-clamp-2 text-sm text-fg-muted">
                {m}
              </span>
            ))}
            {s.tickedBy.length > 0 && (
              <span className="text-xs text-fg-muted">
                Ticked by <span className="font-mono text-fg">{s.tickedBy.join(", ")}</span>
              </span>
            )}
          </li>
        ))}
      </ul>
    </section>
  );
}

/** The ticked scripts an update changes, called out above its diff. */
function ChangedScripts({ changed, scripts }: { changed: string[]; scripts: PluginScript[] }) {
  const ticked = scripts.filter((s) => changed.includes(s.id) && s.tickedBy.length > 0);
  if (ticked.length === 0) return null;
  return (
    <div
      role="alert"
      aria-label="Ticked scripts that change"
      className="flex flex-col gap-1 rounded-md border border-warning/40 bg-warning/5 px-3 py-2 text-sm"
    >
      <span className="flex items-center gap-2 text-fg">
        <CircleAlert className="size-4 text-warning" strokeWidth={1.5} />
        {ticked.length === 1 ? "A script agents run changes" : "Scripts agents run change"}: read{" "}
        {ticked.length === 1 ? "it" : "them"} in the diff before updating.
      </span>
      <ul className="flex flex-col gap-0.5 pl-6 text-xs">
        {ticked.map((s) => (
          <li key={s.id}>
            <span className="font-mono text-fg">{s.id}</span>{" "}
            <span className="text-fg-muted">ticked by {s.tickedBy.join(", ")}</span>
          </li>
        ))}
      </ul>
    </div>
  );
}

export function ItemWarnings({ warnings }: { warnings: string[] }) {
  return (
    <span className="flex flex-wrap gap-1.5">
      {warnings.map((w) => (
        <Badge key={w} variant="warning">
          {w}
        </Badge>
      ))}
    </span>
  );
}

/** The sub-agents an item's text says it starts. */
export function ItemRoles({ roles }: { roles: SpottedRole[] }) {
  return (
    <p className="text-xs text-fg-muted">
      <Bot className="mr-1.5 inline size-3 align-[-2px]" strokeWidth={1.5} />
      Starts{" "}
      {roles.map((r, i) => (
        <Fragment key={r.name}>
          {i > 0 && ", "}
          <span className="font-mono text-fg">{r.name}</span>
          {r.kind === "builtIn" && <span className="text-fg-subtle"> (Claude Code's)</span>}
          {r.kind === "plugin" && <span className="text-fg-subtle"> (this plugin's)</span>}
        </Fragment>
      ))}
    </p>
  );
}
