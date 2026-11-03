import { FolderOpen } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Skeleton } from "@/components/ui/skeleton";
import type { Worktree } from "@/lib/ipc";
import { DiffView } from "./DiffView";
import { show } from "./util";
import { useWorktreeDiff } from "./queries";

/** A worktree's branch, how far it is from its base, and its diff. Read only. */
export function WorktreeViewer({ projectId, tree }: { projectId: string; tree: Worktree }) {
  const diff = useWorktreeDiff(projectId, tree.id);

  return (
    <article aria-label={tree.name} className="flex flex-col gap-4">
      <header className="flex items-start justify-between gap-4 border-b border-border pb-4">
        <div className="flex min-w-0 flex-col gap-1">
          <h3 className="truncate font-mono text-sm font-medium text-fg">{tree.name}</h3>
          <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-fg-muted">
            {tree.ticket && <Badge className="font-mono">{tree.ticket}</Badge>}
            <span className="font-mono">{tree.branch ?? `detached at ${tree.head}`}</span>
            {tree.base && (
              <span>
                {tree.ahead ?? "?"} {tree.ahead === 1 ? "commit" : "commits"} ahead of{" "}
                <span className="font-mono">{tree.base}</span>
              </span>
            )}
            {tree.uncommitted > 0 && (
              <span className="text-warning">{tree.uncommitted} uncommitted</span>
            )}
          </div>
        </div>
        <Button
          variant="ghost"
          size="sm"
          onClick={() => show(projectId, "worktree", tree.id, "finder")}
        >
          <FolderOpen strokeWidth={1.5} />
          Show in Finder
        </Button>
      </header>

      {tree.error ? (
        <p className="text-sm text-error">{tree.error}</p>
      ) : diff.isPending ? (
        <Skeleton className="h-64 w-full" />
      ) : diff.error ? (
        <p className="text-sm text-error">Couldn't read the diff: {diff.error.message}</p>
      ) : !diff.data.base ? (
        <p className="text-sm text-fg-muted">
          No base branch found (no <span className="font-mono">origin/HEAD</span>,{" "}
          <span className="font-mono">main</span> or <span className="font-mono">master</span>), so
          there's nothing to compare with.
        </p>
      ) : diff.data.files.length === 0 ? (
        <p className="text-sm text-fg-muted">
          No changes from <span className="font-mono">{diff.data.base}</span>.
        </p>
      ) : (
        <>
          <p className="text-xs text-fg-subtle">
            Changes since it left <span className="font-mono">{diff.data.base}</span>, including
            uncommitted ones. New files that aren't committed aren't shown.
          </p>
          <ul aria-label="Changed files" className="flex flex-col rounded-md border border-border">
            {diff.data.files.map((f) => (
              <li
                key={f.path}
                className="flex items-center justify-between gap-4 border-b border-border px-3 py-1.5 font-mono text-xs last:border-b-0"
              >
                <span className="truncate text-fg">{f.path}</span>
                {f.added === null ? (
                  <span className="text-fg-subtle">binary</span>
                ) : (
                  <span className="shrink-0">
                    <span className="text-success">+{f.added}</span>{" "}
                    <span className="text-error">−{f.removed}</span>
                  </span>
                )}
              </li>
            ))}
          </ul>
          <DiffView diff={diff.data.diff} />
          {diff.data.truncated && (
            <p className="text-xs text-fg-subtle">The diff is cut off after 1 MB.</p>
          )}
        </>
      )}
    </article>
  );
}
