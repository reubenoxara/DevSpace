import { useState } from "react";
import { Folder, FolderPlus, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardContent,
  CardDescription,
  CardFooter,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import {
  Dialog,
  DialogBody,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Skeleton } from "@/components/ui/skeleton";
import { toast } from "@/components/ui/toast-store";
import { Tooltip } from "@/components/ui/tooltip";
import { IpcError, type Workspace } from "@/lib/ipc";
import { usePickWorkspace, useProjects, useRemoveWorkspace, useWorkspaces } from "@/lib/queries";

export function WorkspacesCard() {
  const workspaces = useWorkspaces();
  const projects = useProjects();
  const pick = usePickWorkspace();
  const [removing, setRemoving] = useState<Workspace | null>(null);

  const projectCount = (id: number) =>
    projects.data?.filter((p) => p.workspaceId === id).length ?? 0;

  const addFolder = () =>
    pick.mutate(undefined, {
      onSuccess: (ws) => ws && toast(`Added ${ws.displayPath}`, { variant: "success" }),
      onError: (err) =>
        toast("Couldn't add that folder", { description: errorMessage(err), variant: "error" }),
    });

  return (
    <Card>
      <CardHeader>
        <CardTitle>Workspace folders</CardTitle>
        <CardDescription>
          Folders DevSpace scans for <code className="font-mono text-fg">devspace.json</code>{" "}
          manifests, up to four folders deep.
        </CardDescription>
      </CardHeader>
      <CardContent>
        {workspaces.isPending ? (
          <Skeleton className="h-12 w-full" />
        ) : workspaces.error ? (
          <p className="text-sm text-error">
            Couldn't load workspace folders: {workspaces.error.message}
          </p>
        ) : workspaces.data.length === 0 ? (
          <div className="rounded-sm border border-dashed border-border px-4 py-6 text-center text-sm text-fg-muted">
            No folders added.
          </div>
        ) : (
          <ul
            aria-label="Workspace folders"
            className="divide-y divide-border rounded-sm border border-border"
          >
            {workspaces.data.map((ws) => {
              const n = projectCount(ws.id);
              return (
                <li key={ws.id} className="flex items-center gap-3 px-3 py-2.5">
                  <Folder className="size-4 shrink-0 text-fg-muted" strokeWidth={1.5} />
                  <span className="min-w-0 flex-1 truncate font-mono text-sm select-text">
                    {ws.displayPath}
                  </span>
                  <span className="shrink-0 text-xs text-fg-muted">
                    {n} {n === 1 ? "manifest" : "manifests"}
                  </span>
                  <Tooltip content="Remove">
                    <Button
                      variant="ghost"
                      size="icon-sm"
                      aria-label={`Remove ${ws.displayPath}`}
                      onClick={() => setRemoving(ws)}
                    >
                      <Trash2 strokeWidth={1.5} />
                    </Button>
                  </Tooltip>
                </li>
              );
            })}
          </ul>
        )}
      </CardContent>
      <CardFooter>
        <span>Removing a folder only stops DevSpace scanning it.</span>
        <Button size="sm" onClick={addFolder} disabled={pick.isPending}>
          <FolderPlus strokeWidth={1.5} />
          Add folder
        </Button>
      </CardFooter>

      <RemoveDialog workspace={removing} onClose={() => setRemoving(null)} />
    </Card>
  );
}

function RemoveDialog({
  workspace,
  onClose,
}: {
  workspace: Workspace | null;
  onClose: () => void;
}) {
  const remove = useRemoveWorkspace();

  const confirm = () => {
    if (!workspace) return;
    remove.mutate(workspace.id, {
      onSuccess: () => {
        toast(`Removed ${workspace.displayPath}`);
        onClose();
      },
      onError: (err) =>
        toast("Couldn't remove that folder", { description: errorMessage(err), variant: "error" }),
    });
  };

  return (
    <Dialog open={workspace !== null} onOpenChange={(open) => !open && onClose()}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Remove workspace folder</DialogTitle>
          <DialogDescription>
            DevSpace stops scanning this folder and its scripts leave the Scripts page. Nothing on disk
            changes.
          </DialogDescription>
        </DialogHeader>
        <DialogBody>
          <code className="block rounded-sm border border-border bg-bg px-3 py-2 font-mono text-sm">
            {workspace?.displayPath}
          </code>
        </DialogBody>
        <DialogFooter>
          <DialogClose asChild>
            <Button>Cancel</Button>
          </DialogClose>
          <Button variant="destructive" onClick={confirm} disabled={remove.isPending}>
            Remove
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

function errorMessage(err: Error): string {
  return err instanceof IpcError && err.error.kind === "invalid"
    ? err.message
    : `Something went wrong: ${err.message}`;
}
