import type { ReactNode } from "react";
import { Link } from "react-router";
import { CornerDownRight, ExternalLink, ShieldAlert, TriangleAlert } from "lucide-react";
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
import { StatusDot } from "@/components/ui/status-dot";
import { toast } from "@/components/ui/toast-store";
import { ipc, type Run } from "@/lib/ipc";
import { isEmpty, type Built } from "./review";
import type { DraftResult, ThreadComment } from "./types";

/**
 * What Create draft review would post, with what blocks it. The dialog is the
 * publish tool's confirm: Post writes the draft and runs the tool.
 */
export function DraftReviewDialog({
  open,
  onOpenChange,
  built,
  threads,
  confirm,
  canPost,
  posting,
  run,
  result,
  onPost,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  built: Built;
  threads: Map<number, ThreadComment>;
  /** The publish tool's own warning. */
  confirm: string | null;
  /** Why it can't be posted at all (the tool isn't found), or `null`. */
  canPost: string | null;
  posting: boolean;
  /** The post-review run this dialog started. */
  run: Run | null;
  /** What post-review wrote once the draft was on GitHub. */
  result: DraftResult | null;
  onPost: () => void;
}) {
  const { payload, replies, problems, hits } = built;
  const empty = isEmpty(built);
  const blocked = hits.length > 0 || problems.length > 0 || empty || !!canPost;
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="max-w-2xl">
        <DialogHeader>
          <DialogTitle>Create draft review</DialogTitle>
          <DialogDescription>
            {confirm ??
              "Creates a pending review on the PR with the comments you approved. Only you can see it until you submit it on GitHub."}
          </DialogDescription>
        </DialogHeader>
        <DialogBody className="flex max-h-[60vh] flex-col gap-4 overflow-y-auto">
          {canPost && <Notice tone="error">{canPost}</Notice>}
          {hits.length > 0 && (
            <Notice tone="error" icon={ShieldAlert}>
              <span className="font-medium">
                It mentions Claude, Anthropic or AI where the PR doesn't, or credits them, so it
                can't be posted:
              </span>
              <ul aria-label="Attribution" className="mt-1 flex flex-col gap-0.5 font-mono text-xs">
                {hits.map((h) => (
                  <li key={h}>{h}</li>
                ))}
              </ul>
            </Notice>
          )}
          {problems.length > 0 && (
            <Notice tone="error">
              <ul aria-label="Problems" className="flex flex-col gap-0.5">
                {problems.map((p) => (
                  <li key={p}>{p}</li>
                ))}
              </ul>
            </Notice>
          )}

          {payload.body && (
            <Preview label="Review text">
              <p className="whitespace-pre-wrap">{payload.body}</p>
            </Preview>
          )}
          {replies.map((r) => (
            <Preview
              key={`${r.replyTo}-${r.line}`}
              label={
                <>
                  <CornerDownRight className="size-3" strokeWidth={1.5} />
                  Reply under {threads.get(r.replyTo)?.user ?? `comment ${r.replyTo}`}'s comment ·{" "}
                  {r.path}:{r.line}
                </>
              }
            >
              <p className="whitespace-pre-wrap">{r.body}</p>
            </Preview>
          ))}
          {payload.comments.map((c) => (
            <Preview
              key={`${c.path}:${c.line}:${c.body}`}
              label={`${c.path}:${c.start_line ? `${c.start_line}-` : ""}${c.line}`}
            >
              <p className="whitespace-pre-wrap">{c.body}</p>
            </Preview>
          ))}
          {empty && <p className="text-sm text-fg-muted">Nothing approved yet.</p>}
          {payload.commit_id && (
            <p className="text-xs text-fg-muted">
              On commit <span className="font-mono">{payload.commit_id.slice(0, 7)}</span>, the one
              that was reviewed.
            </p>
          )}

          {run && (
            <div className="flex flex-col gap-1 rounded-sm border border-border bg-bg px-3 py-2 text-sm">
              <span className="flex items-center gap-3">
                <StatusDot status={run.status} />
                <Link to={`/runs/${run.id}`} className="text-accent hover:underline">
                  Open the run
                </Link>
              </span>
              {run.status === "succeeded" && result ? (
                <span className="flex flex-wrap items-center gap-2 text-xs text-fg-muted">
                  Your draft review is on GitHub. Submit it from this page when you're ready.
                  <button
                    type="button"
                    className="focus-ring inline-flex items-center gap-1 rounded-sm text-accent hover:underline"
                    onClick={() =>
                      void ipc.openUrl(result.url).catch((err: Error) =>
                        toast("Couldn't open the review", {
                          description: err.message,
                          variant: "error",
                        }),
                      )
                    }
                  >
                    Open it on GitHub
                    <ExternalLink className="size-4" strokeWidth={1.5} />
                  </button>
                </span>
              ) : (
                <span className="text-xs text-fg-muted">
                  {run.status === "succeeded"
                    ? "Open the run to see what it created."
                    : run.status === "failed" || run.status === "lost"
                      ? "Nothing was posted. Open the run to see why."
                      : "Its link shows on this page once it's done."}
                </span>
              )}
            </div>
          )}
        </DialogBody>
        <DialogFooter>
          <Button onClick={() => onOpenChange(false)}>{run ? "Close" : "Cancel"}</Button>
          {!run && (
            <Button variant="primary" disabled={blocked || posting} onClick={onPost}>
              {posting ? "Posting…" : "Post draft review"}
            </Button>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

function Notice({
  tone,
  icon: Icon = TriangleAlert,
  children,
}: {
  tone: "error" | "warning";
  icon?: typeof TriangleAlert;
  children: ReactNode;
}) {
  return (
    <div
      role="alert"
      className={
        tone === "error"
          ? "flex gap-2 rounded-sm border border-error/40 bg-error/5 px-3 py-2 text-sm text-error"
          : "flex gap-2 rounded-sm border border-warning/40 bg-warning/5 px-3 py-2 text-sm text-warning"
      }
    >
      <Icon className="mt-0.5 size-4 shrink-0" strokeWidth={1.5} />
      <div className="min-w-0">{children}</div>
    </div>
  );
}

function Preview({ label, children }: { label: ReactNode; children: ReactNode }) {
  return (
    <div className="flex flex-col gap-1.5 rounded-sm border border-border bg-bg px-3 py-2 text-sm">
      <span className="flex items-center gap-1 font-mono text-xs text-fg-muted">{label}</span>
      {children}
    </div>
  );
}
