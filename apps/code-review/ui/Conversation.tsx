import type { ReactNode } from "react";
import { MessagesSquare } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Card } from "@/components/ui/card";
import { EmptyState } from "@/components/ui/empty-state";
import { formatDateTime, formatRelative } from "@/features/runs/format";
import { Markdown } from "@/features/outputs/Markdown";
import type { PullRequest, ThreadComment } from "./types";

type Entry =
  | { kind: "comment"; at: string; author: string; body: string }
  | { kind: "review"; at: string; author: string; body: string; state: string }
  | { kind: "thread"; at: string; comments: ThreadComment[] };

/** The PR's description and conversation, as the runner saved them. */
export function Conversation({ pr }: { pr: PullRequest | null }) {
  if (!pr) {
    return (
      <EmptyState
        icon={MessagesSquare}
        title="No PR data saved"
        description="The runner saves the PR with its conversation when it reviews it."
      />
    );
  }

  // Review threads: each top comment with its replies, in order.
  const threads = new Map<number, ThreadComment[]>();
  const all = [...(pr.review_threads ?? [])].sort((a, b) =>
    a.created_at.localeCompare(b.created_at),
  );
  const rootOf = new Map<number, number>();
  for (const c of all) {
    const root =
      c.in_reply_to_id !== null ? (rootOf.get(c.in_reply_to_id) ?? c.in_reply_to_id) : c.id;
    rootOf.set(c.id, root);
    threads.set(root, [...(threads.get(root) ?? []), c]);
  }

  const entries: Entry[] = [
    ...(pr.comments ?? []).map((c): Entry => ({
      kind: "comment",
      at: c.createdAt,
      author: c.author?.login ?? "someone",
      body: c.body,
    })),
    ...(pr.reviews ?? [])
      .filter((r) => r.body.trim() || r.state !== "COMMENTED")
      .map((r): Entry => ({
        kind: "review",
        at: r.submittedAt ?? "",
        author: r.author?.login ?? "someone",
        body: r.body,
        state: r.state,
      })),
    ...[...threads.values()].map((comments): Entry => ({
      kind: "thread",
      at: comments[0].created_at,
      comments,
    })),
  ].sort((a, b) => a.at.localeCompare(b.at));

  return (
    <div className="flex max-w-3xl flex-col gap-4">
      <Card className="p-4">
        <div className="mb-2 flex items-center gap-2 text-[13px]">
          <span className="font-medium text-fg">{pr.author?.login ?? "The author"}</span>
          <span className="text-fg-muted">opened it</span>
        </div>
        {pr.body.trim() ? (
          <Markdown text={pr.body} className="max-w-none" />
        ) : (
          <p className="text-sm text-fg-subtle">No description.</p>
        )}
      </Card>
      {entries.length === 0 && (
        <p className="text-sm text-fg-muted">No comments or reviews on the PR yet.</p>
      )}
      {entries.map((e, i) =>
        e.kind === "thread" ? (
          <Card key={i} className="flex flex-col gap-3 p-4">
            <span className="font-mono text-xs text-fg-muted">
              {e.comments[0].path}
              {(e.comments[0].line ?? e.comments[0].original_line)
                ? `:${e.comments[0].line ?? e.comments[0].original_line}`
                : ""}
            </span>
            {e.comments.map((c) => (
              <div key={c.id} className="flex flex-col gap-1">
                <Byline author={c.user} at={c.created_at} extra={<IdBadge id={c.id} />} />
                <Markdown text={c.body} className="max-w-none" />
              </div>
            ))}
          </Card>
        ) : (
          <Card key={i} className="flex flex-col gap-1 p-4">
            <Byline
              author={e.author}
              at={e.at}
              extra={e.kind === "review" ? <Badge>{reviewLabel(e.state)}</Badge> : undefined}
            />
            {e.body.trim() && <Markdown text={e.body} className="max-w-none" />}
          </Card>
        ),
      )}
    </div>
  );
}

function reviewLabel(state: string): string {
  const s = state.toLowerCase().replace(/_/g, " ");
  return s.charAt(0).toUpperCase() + s.slice(1);
}

function IdBadge({ id }: { id: number }) {
  return <span className="font-mono text-xs text-fg-subtle">#{id}</span>;
}

function Byline({ author, at, extra }: { author: string; at: string; extra?: ReactNode }) {
  return (
    <div className="flex items-center gap-2 text-[13px]">
      <span className="font-medium text-fg">{author}</span>
      {at && (
        <span className="text-fg-muted" title={formatDateTime(at)}>
          {formatRelative(at)}
        </span>
      )}
      {extra}
    </div>
  );
}
