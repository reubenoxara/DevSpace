import { useId, useState } from "react";
import { Link, useNavigate, useParams } from "react-router";
import { ChevronRight, CircleAlert, Plus, SquareTerminal } from "lucide-react";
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
import { CodeEditor } from "@/features/config/CodeEditor";
import { DiffView } from "@/features/outputs/DiffView";
import { IpcError, type Project, type ToolInfo } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { TOOL_EXTENSIONS, toolFile, toolPath, toolTemplate, unifiedDiff } from "./model";
import { useSaveTool, useToolLibrary } from "./queries";

const agentLink = (projectId: string, id: string) =>
  `/agents/${encodeURIComponent(projectId)}/${encodeURIComponent(id)}?tab=agent`;

/** The custom tools on the Agents page. */
export function ToolsSection({ project }: { project: Project }) {
  const library = useToolLibrary(project.id);
  const tools = library.data?.tools ?? [];

  return (
    <section aria-label="Tools" className="flex flex-col gap-3">
      <header className="flex items-end justify-between gap-4">
        <div className="flex flex-col gap-1">
          <h2 className="text-base font-semibold tracking-tight">Tools</h2>
          <p className="text-sm text-fg-muted">
            Scripts agents run with Bash, each allowed by its exact path
            {library.data && (
              <>
                , kept in <span className="font-mono text-xs">{library.data.displayDir}</span>
              </>
            )}
            . They run in the agent's sandbox.
          </p>
        </div>
        <NewToolButton projectId={project.id} existing={tools.map((t) => t.file)} />
      </header>
      {library.isPending ? (
        <Skeleton className="h-14 w-full" />
      ) : library.error ? (
        <p className="text-sm text-error">Couldn't read the tools: {library.error.message}</p>
      ) : tools.length === 0 ? (
        <p className="text-sm text-fg-muted">No tools yet.</p>
      ) : (
        <ul className="divide-y divide-border overflow-hidden rounded-md border border-border bg-bg-subtle">
          {tools.map((t) => (
            <li key={t.file}>
              <Link
                to={toolPath(project.id, t.file)}
                className="focus-ring group flex items-center gap-4 px-4 py-3 transition-colors hover:bg-bg-hover"
              >
                <div className="flex size-8 shrink-0 items-center justify-center rounded-sm border border-border bg-bg">
                  <SquareTerminal className="size-4 text-fg-muted" strokeWidth={1.5} />
                </div>
                <div className="flex min-w-0 flex-1 flex-col">
                  <span className="font-mono text-sm text-fg">{t.file}</span>
                  <span className="truncate text-sm text-fg-muted">
                    {t.description ?? "No description: add a description: comment at the top."}
                  </span>
                </div>
                <div className="flex shrink-0 items-center gap-2">
                  {t.problem && <Badge variant="warning">No #! line</Badge>}
                  <span className="text-xs text-fg-muted">
                    {t.usedBy.length
                      ? `${t.usedBy.length} ${t.usedBy.length === 1 ? "agent" : "agents"}`
                      : "Unused"}
                  </span>
                </div>
                <ChevronRight
                  className="size-4 shrink-0 text-fg-subtle transition-colors group-hover:text-fg"
                  strokeWidth={1.5}
                />
              </Link>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

function NewToolButton({ projectId, existing }: { projectId: string; existing: string[] }) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <Button size="sm" onClick={() => setOpen(true)}>
        <Plus strokeWidth={1.5} />
        New tool
      </Button>
      {open && (
        <NewToolDialog projectId={projectId} existing={existing} onClose={() => setOpen(false)} />
      )}
    </>
  );
}

function NewToolDialog({
  projectId,
  existing,
  onClose,
}: {
  projectId: string;
  existing: string[];
  onClose: () => void;
}) {
  const navigate = useNavigate();
  const save = useSaveTool(projectId);
  const inputId = useId();
  const [name, setName] = useState("");
  const file = toolFile(name.trim());
  const error = !name.trim()
    ? null
    : !file
      ? `Lowercase letters, digits and dashes, then .${TOOL_EXTENSIONS.join(", .")} (.sh when left out).`
      : existing.includes(file)
        ? "There's already a tool with this name."
        : null;

  const submit = () => {
    if (!file || error) return;
    save.mutate(
      { file, version: "missing", text: toolTemplate(file) },
      {
        onSuccess: () => {
          onClose();
          void navigate(toolPath(projectId, file));
        },
      },
    );
  };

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
            <DialogTitle>New tool</DialogTitle>
            <DialogDescription>
              A script any agent can tick. It starts from a template with the right #! line and a
              description and usage for the agent to read.
            </DialogDescription>
          </DialogHeader>
          <DialogBody className="flex flex-col gap-1.5">
            <label htmlFor={inputId} className="text-sm font-medium text-fg">
              Name
            </label>
            <Input
              id={inputId}
              autoFocus
              placeholder="list-routes.sh"
              value={name}
              onChange={(e) => setName(e.target.value)}
              className={cn("font-mono", error && "border-error/60")}
            />
            <p className={cn("text-xs", error ? "text-error" : "text-fg-muted")}>
              {error ?? "Shell, Node, Python, Ruby or Perl, by its extension."}
            </p>
            {save.error && (
              <p role="alert" className="text-sm text-error">
                {save.error.message}
              </p>
            )}
          </DialogBody>
          <DialogFooter>
            <Button type="button" onClick={onClose}>
              Cancel
            </Button>
            <Button type="submit" variant="primary" disabled={!file || !!error || save.isPending}>
              Create tool
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

export function CustomToolCrumb() {
  const { file } = useParams();
  return (
    <span data-tauri-drag-region className="font-mono font-medium text-fg">
      {file}
    </span>
  );
}

/** One tool: its script, who uses it, saving with a diff, and deleting it. */
export function CustomToolPage() {
  const { projectId = "", file = "" } = useParams();
  const library = useToolLibrary(projectId);
  const tool = library.data?.tools.find((t) => t.file === file);

  if (library.isPending) {
    return (
      <Page title={file}>
        <Skeleton className="h-96 w-full" />
      </Page>
    );
  }
  if (!tool) {
    return (
      <Page title={file}>
        <EmptyState
          icon={SquareTerminal}
          title="No such tool"
          description={
            <>
              It isn't in the library. <Link to="/agents">Back to Agents</Link>
            </>
          }
        />
      </Page>
    );
  }
  // A new read (after a save) starts the editor afresh.
  return <ToolEditor key={tool.version} projectId={projectId} tool={tool} />;
}

function ToolEditor({ projectId, tool }: { projectId: string; tool: ToolInfo }) {
  const navigate = useNavigate();
  const save = useSaveTool(projectId);
  const [text, setText] = useState(tool.text);
  const [reviewing, setReviewing] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const changed = text !== tool.text;
  const path = `tools/${tool.file}`;

  const failed = (what: string) => (err: Error) =>
    toast(what, {
      description:
        err instanceof IpcError && err.error.kind === "conflict"
          ? "It changed on disk since it was opened. Reload the page and try again."
          : err.message,
      variant: "error",
    });

  return (
    <Page
      title={tool.file}
      description={tool.description ?? undefined}
      actions={
        <Button size="sm" variant="destructive-ghost" onClick={() => setDeleting(true)}>
          Delete
        </Button>
      }
    >
      <div className="flex flex-col gap-6">
        <dl className="grid grid-cols-[120px_1fr] gap-x-6 gap-y-2 text-sm">
          <dt className="text-fg-muted">Usage</dt>
          <dd className="font-mono text-xs">
            {tool.usage ? `${tool.file} ${tool.usage}` : "No usage: comment at the top"}
          </dd>
          <dt className="text-fg-muted">Used by</dt>
          <dd>
            {tool.usedBy.length ? (
              <span className="flex flex-wrap gap-2">
                {tool.usedBy.map((id) => (
                  <Link key={id} to={agentLink(projectId, id)} className="font-mono text-xs">
                    {id}
                  </Link>
                ))}
              </span>
            ) : (
              <span className="text-fg-muted">No agent yet. Tick it under an agent's Tools.</span>
            )}
          </dd>
        </dl>
        {tool.problem && (
          <p
            role="alert"
            className="flex items-center gap-2 rounded-md border border-warning/40 bg-warning/5 px-4 py-3 text-sm"
          >
            <CircleAlert className="size-4 text-warning" strokeWidth={1.5} />
            {tool.problem}
          </p>
        )}
        <p className="text-sm text-fg-muted">
          The agent runs it with Bash by its full path, and reads the description: and usage:
          comments at the top to know when and how. It runs in the agent's sandbox: it can read the
          worktree but not secrets, and write only to the worktree.
        </p>
        <CodeEditor
          value={tool.text}
          onChange={setText}
          label={path}
          language="code"
          className="min-h-96"
        />
        <div className="flex h-12 items-center justify-between gap-4 border-t border-border pt-3">
          <span className="text-xs text-fg-subtle">{changed ? "Unsaved changes" : "Saved"}</span>
          <div className="flex items-center gap-2">
            {changed && (
              <Button variant="ghost" onClick={() => setText(tool.text)}>
                Discard
              </Button>
            )}
            <Button
              variant="primary"
              disabled={!changed || save.isPending}
              onClick={() => setReviewing(true)}
            >
              Review and save
            </Button>
          </div>
        </div>
      </div>

      <Dialog open={reviewing} onOpenChange={setReviewing}>
        <DialogContent className="max-w-3xl">
          <DialogHeader>
            <DialogTitle>Save {tool.file}?</DialogTitle>
            <DialogDescription>
              {tool.usedBy.length
                ? `${tool.usedBy.join(", ")} use${tool.usedBy.length === 1 ? "s" : ""} it from the next run.`
                : "No agent uses it yet."}
            </DialogDescription>
          </DialogHeader>
          <DialogBody className="max-h-[60vh] overflow-y-auto">
            <DiffView diff={unifiedDiff(path, tool.text, text)} />
          </DialogBody>
          <DialogFooter>
            <Button onClick={() => setReviewing(false)}>Cancel</Button>
            <Button
              variant="primary"
              disabled={save.isPending}
              onClick={() =>
                save.mutate(
                  { file: tool.file, version: tool.version, text },
                  {
                    onSuccess: () => toast(`Saved ${tool.file}`, { variant: "success" }),
                    onError: failed("Couldn't save it"),
                    onSettled: () => setReviewing(false),
                  },
                )
              }
            >
              Save
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      <Dialog open={deleting} onOpenChange={setDeleting}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Delete {tool.file}?</DialogTitle>
            <DialogDescription>
              {tool.usedBy.length
                ? `${tool.usedBy.join(", ")} still tick${tool.usedBy.length === 1 ? "s" : ""} it, and won't start until it's unticked.`
                : "No agent uses it."}
            </DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <Button onClick={() => setDeleting(false)}>Cancel</Button>
            <Button
              variant="destructive"
              disabled={save.isPending}
              onClick={() =>
                save.mutate(
                  { file: tool.file, version: tool.version, text: null },
                  {
                    onSuccess: () => {
                      toast(`Deleted ${tool.file}`);
                      void navigate("/agents");
                    },
                    onError: failed("Couldn't delete it"),
                  },
                )
              }
            >
              Delete
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </Page>
  );
}
