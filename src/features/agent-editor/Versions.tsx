import { useId, useState } from "react";
import { Link, useNavigate } from "react-router";
import { Copy, History } from "lucide-react";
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
import { Skeleton } from "@/components/ui/skeleton";
import { toast } from "@/components/ui/toast-store";
import { DiffView } from "@/features/outputs/DiffView";
import { formatRelative } from "@/features/runs/format";
import { ipc, type VersionFile } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { OWN_FILE, isSlug, slugify, versionsDiff } from "./model";
import { useAgentVersions, useDuplicateAgent } from "./queries";

/**
 * The Agent tab's Versions: every saved or run version, with its runs; one
 * compared with the agent as it is now, or put back as unsaved changes.
 */
export function VersionsPanel({
  projectId,
  agentId,
  onRestore,
}: {
  projectId: string;
  agentId: string;
  /** Puts a version's own files into the editor, to review and save. */
  onRestore: (files: VersionFile[]) => void;
}) {
  const versions = useAgentVersions(projectId, agentId);
  const [comparing, setComparing] = useState<{ hash: string; diff: string } | null>(null);

  if (versions.isPending) return <Skeleton className="h-40 w-full" />;
  if (versions.error) {
    return (
      <p className="text-sm text-error">Couldn't read the versions: {versions.error.message}</p>
    );
  }
  const { current, versions: list } = versions.data;
  if (list.length === 0) {
    return (
      <EmptyState
        icon={History}
        title="No versions yet"
        description="Each save and each run keeps one."
      />
    );
  }

  const files = (hash: string) => ipc.agentVersionFiles(agentId, hash);
  const compare = async (hash: string) => {
    try {
      const [then, now] = await Promise.all([files(hash), files(current)]);
      setComparing({ hash, diff: versionsDiff(then, now) });
    } catch (err) {
      toast("Couldn't compare", { description: (err as Error).message, variant: "error" });
    }
  };
  const restore = async (hash: string) => {
    try {
      onRestore((await files(hash)).filter((f) => OWN_FILE(f.path)));
      toast(`Version ${hash} is in the editor`, {
        description: "Review and save to keep it. Tools and plugins stay as they are.",
      });
    } catch (err) {
      toast("Couldn't restore it", { description: (err as Error).message, variant: "error" });
    }
  };

  return (
    <section aria-label="Versions" className="flex max-w-[760px] flex-col gap-4">
      <p className="text-sm text-fg-muted">
        A version is everything that decides how the agent behaves: its files, the tools it ticks
        and the commits its plugins are pinned to. Each save and each run keeps one, so results can
        be compared version by version.
      </p>
      <ul className="divide-y divide-border rounded-md border border-border bg-bg-subtle">
        {list.map((v) => (
          <li key={v.hash} className="flex items-center gap-4 px-4 py-2.5">
            <div className="flex min-w-0 flex-1 flex-col gap-0.5">
              <span className="flex items-center gap-2">
                <span className="font-mono text-[13px] text-fg">{v.hash}</span>
                {v.hash === current && <Badge variant="success">Current</Badge>}
              </span>
              <span className="text-xs text-fg-muted">
                {formatRelative(v.createdAt)} ·{" "}
                {v.runs.length ? (
                  <Link to={`/runs/${v.runs[0]}`}>
                    {v.runs.length} {v.runs.length === 1 ? "run" : "runs"}
                  </Link>
                ) : (
                  "no runs"
                )}
              </span>
            </div>
            {v.hash !== current && (
              <span className="flex shrink-0 gap-2">
                <Button size="sm" onClick={() => void compare(v.hash)}>
                  Compare with current
                </Button>
                <Button size="sm" variant="ghost" onClick={() => void restore(v.hash)}>
                  Restore
                </Button>
              </span>
            )}
          </li>
        ))}
      </ul>
      <Dialog open={!!comparing} onOpenChange={(open) => !open && setComparing(null)}>
        <DialogContent className="max-w-3xl">
          <DialogHeader>
            <DialogTitle>Version {comparing?.hash} → current</DialogTitle>
            <DialogDescription>What changed since that version, file by file.</DialogDescription>
          </DialogHeader>
          <DialogBody className="max-h-[60vh] overflow-y-auto">
            {comparing?.diff ? (
              <DiffView diff={comparing.diff} />
            ) : (
              <p className="text-sm text-fg-muted">No differences.</p>
            )}
          </DialogBody>
          <DialogFooter>
            <Button onClick={() => setComparing(null)}>Close</Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </section>
  );
}

/** Duplicate as variant, from the agent's Settings. */
export function DuplicateAgent({
  projectId,
  agentId,
  name,
  taken,
}: {
  projectId: string;
  agentId: string;
  name: string;
  /** Ids already used. */
  taken: string[];
}) {
  const [open, setOpen] = useState(false);
  return (
    <section
      aria-label="Variants"
      className="flex max-w-[640px] flex-col gap-2 border-t border-border pt-6"
    >
      <h3 className="text-sm font-medium text-fg">Try a variant</h3>
      <p className="text-sm text-fg-muted">
        A copy of this agent beside it, to try another model, skill or plugins without changing this
        one. Evaluate compares them, and the winner can be put back here.
      </p>
      <div>
        <Button size="sm" onClick={() => setOpen(true)}>
          <Copy strokeWidth={1.5} />
          Duplicate as variant
        </Button>
      </div>
      {open && (
        <DuplicateDialog
          projectId={projectId}
          agentId={agentId}
          name={name}
          taken={taken}
          onClose={() => setOpen(false)}
        />
      )}
    </section>
  );
}

function DuplicateDialog({
  projectId,
  agentId,
  name,
  taken,
  onClose,
}: {
  projectId: string;
  agentId: string;
  name: string;
  taken: string[];
  onClose: () => void;
}) {
  const navigate = useNavigate();
  const duplicate = useDuplicateAgent(projectId);
  const labelId = useId();
  const idId = useId();
  const [label, setLabel] = useState("");
  const [id, setId] = useState<string | null>(null);
  const newId = id ?? (label ? `${agentId}-${slugify(label)}` : "");
  const error = !newId
    ? null
    : !isSlug(newId) || newId === "tools"
      ? "Lowercase letters, digits and dashes."
      : taken.includes(newId)
        ? "There's already an agent with this id."
        : null;

  const submit = () =>
    duplicate.mutate(
      { agentId, newId, name: `${name} (${label.trim()})` },
      {
        onSuccess: () => {
          onClose();
          void navigate(
            `/agents/${encodeURIComponent(projectId)}/${encodeURIComponent(newId)}?tab=agent`,
          );
        },
      },
    );

  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            if (label.trim() && newId && !error) submit();
          }}
        >
          <DialogHeader>
            <DialogTitle>Duplicate {name} as a variant</DialogTitle>
            <DialogDescription>
              Its settings, skill, sub-agents and extra skills are copied; its runs and reports
              aren't.
            </DialogDescription>
          </DialogHeader>
          <DialogBody className="flex flex-col gap-4">
            <div className="flex flex-col gap-1.5">
              <label htmlFor={labelId} className="text-sm font-medium text-fg">
                What it tries
              </label>
              <Input
                id={labelId}
                autoFocus
                placeholder="Opus"
                value={label}
                onChange={(e) => setLabel(e.target.value)}
              />
            </div>
            <div className="flex flex-col gap-1.5">
              <label htmlFor={idId} className="text-sm font-medium text-fg">
                Id
              </label>
              <Input
                id={idId}
                value={newId}
                onChange={(e) => setId(e.target.value)}
                className={cn("font-mono", error && "border-error/60")}
              />
              {error && <p className="text-xs text-error">{error}</p>}
            </div>
            {duplicate.error && (
              <p role="alert" className="text-sm text-error">
                {duplicate.error.message}
              </p>
            )}
          </DialogBody>
          <DialogFooter>
            <Button type="button" onClick={onClose}>
              Cancel
            </Button>
            <Button
              type="submit"
              variant="primary"
              disabled={!label.trim() || !newId || !!error || duplicate.isPending}
            >
              Duplicate
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
