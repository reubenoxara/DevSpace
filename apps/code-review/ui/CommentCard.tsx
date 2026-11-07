import { useState, type ReactNode } from "react";
import {
  Check,
  CornerDownRight,
  MessageSquare,
  Pencil,
  SkipForward,
  TriangleAlert,
  Undo2,
} from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Textarea } from "@/components/ui/textarea";
import { cn } from "@/lib/utils";
import { Markdown } from "@/features/outputs/Markdown";
import { lineOf, needsConfirm } from "./placement";
import type { CommentState, PlacedComment, ThreadComment } from "./types";

const STATUS_BADGE = {
  pending: { label: "Pending", variant: "default" },
  approved: { label: "Approved", variant: "success" },
  skipped: { label: "Skipped", variant: "default" },
} as const;

/** A suggested comment with Approve, Edit, Skip, Undo and Ask. */
export function CommentCard({
  comment: c,
  state: s,
  conversation = [],
  viewer = null,
  lines,
  showPlacement = true,
  readOnly = false,
  onChange,
  onAsk,
  chatHint,
}: {
  comment: PlacedComment;
  state: CommentState;
  /** For a reply: the whole thread it goes in, oldest first. */
  conversation?: ThreadComment[];
  /** The user's GitHub login, so their own comments read "you". */
  viewer?: string | null;
  /** The changed lines it can go on, for a moved comment. */
  lines?: number[];
  showPlacement?: boolean;
  readOnly?: boolean;
  onChange: (next: CommentState) => void;
  /** Opens a chat with Claude about the comment. */
  onAsk?: () => void;
  /** How much of a chat there is, e.g. "2 messages". */
  chatHint?: ReactNode;
}) {
  const [editing, setEditing] = useState<string | null>(null);
  const [picked, setPicked] = useState<number | null>(null);
  const body = s.body ?? c.body;
  const line = lineOf(c, s);
  const ref = `${c.path}:${c.start ? `${c.start}-` : ""}${c.line}`;
  const badge = STATUS_BADGE[s.status];
  const reply = c.replyTo !== null;
  const blocked = needsConfirm(c, s);

  return (
    <article
      aria-label={`Comment on ${ref}`}
      className={cn(
        "flex flex-col gap-3 rounded-md border bg-bg-subtle p-4 font-sans text-sm whitespace-normal",
        s.status === "approved" ? "border-success/40" : "border-border",
        s.status === "skipped" && "opacity-60",
      )}
    >
      <header className="flex flex-wrap items-center gap-2">
        <span className="font-mono text-xs text-fg">{ref}</span>
        {reply ? (
          <Badge variant="accent">
            <CornerDownRight className="size-3" strokeWidth={1.5} />
            Reply in an existing thread
          </Badge>
        ) : (
          showPlacement &&
          line !== null &&
          line !== c.line && <span className="text-xs text-fg-muted">→ line {line}</span>
        )}
        {s.body !== undefined && <Badge>Edited</Badge>}
        <Badge variant={badge.variant} className="ml-auto">
          {badge.label}
        </Badge>
      </header>

      {reply && (
        <section
          aria-label="The conversation"
          className="flex flex-col gap-2 rounded-sm border-l-2 border-border-strong bg-bg px-3 py-2 text-[13px] text-fg-muted"
        >
          {conversation.length === 0 ? (
            `Replying to comment ${c.replyTo}, which isn't in the PR data saved with this review.`
          ) : (
            <>
              {(conversation[0].thread_resolved || conversation[0].thread_outdated) && (
                <div className="flex gap-1.5">
                  {conversation[0].thread_resolved && <Badge>Resolved</Badge>}
                  {conversation[0].thread_outdated && <Badge>Outdated</Badge>}
                </div>
              )}
              {conversation.map((t) => (
                <p key={t.id} className={cn(t.id === c.replyTo && "text-fg")}>
                  <span className="font-medium text-fg">
                    {viewer && t.user === viewer ? "You" : t.user}
                  </span>
                  : {t.body.length > 400 ? `${t.body.slice(0, 400)}…` : t.body}
                </p>
              ))}
            </>
          )}
        </section>
      )}

      {showPlacement && !reply && c.placement.kind === "moved" && (
        <div className="flex flex-wrap items-center gap-2 rounded-sm border border-warning/40 bg-warning/5 px-3 py-2 text-[13px] text-warning">
          <TriangleAlert className="size-4 shrink-0" strokeWidth={1.5} />
          <span>Line {c.placement.from} isn't in the diff. Put it on line</span>
          <Select
            value={String(picked ?? line ?? "")}
            onValueChange={(v) => setPicked(Number(v))}
            disabled={readOnly}
          >
            <SelectTrigger aria-label="Line to comment on" className="h-7 w-24 font-mono">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {(lines ?? []).map((n) => (
                <SelectItem key={n} value={String(n)}>
                  <span className="font-mono">{n}</span>
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
          {!readOnly && (
            <Button
              size="sm"
              onClick={() => {
                const confirmed = picked ?? line;
                if (confirmed !== null) onChange({ ...s, line: confirmed });
                setPicked(null);
              }}
            >
              {s.line === undefined ? "Confirm" : "Update"}
            </Button>
          )}
          {s.line !== undefined && (
            <span className="inline-flex items-center gap-1 text-success">
              <Check className="size-3.5" strokeWidth={1.5} /> Confirmed
            </span>
          )}
        </div>
      )}
      {showPlacement && !reply && c.placement.kind === "summary" && (
        <p className="rounded-sm border border-warning/40 bg-warning/5 px-3 py-2 text-[13px] text-warning">
          {c.placement.reason}: it'll go in the review text.
        </p>
      )}

      {editing !== null ? (
        <div className="flex flex-col gap-2">
          <Textarea
            aria-label="Comment"
            value={editing}
            rows={4}
            onChange={(e) => setEditing(e.target.value)}
            autoFocus
          />
          <div className="flex items-center gap-2">
            <Button
              size="sm"
              variant="primary"
              onClick={() => {
                onChange({ ...s, body: editing === c.body ? undefined : editing });
                setEditing(null);
              }}
            >
              Save
            </Button>
            <Button size="sm" variant="ghost" onClick={() => setEditing(null)}>
              Cancel
            </Button>
            {s.body !== undefined && (
              <Button
                size="sm"
                variant="ghost"
                onClick={() => {
                  onChange({ ...s, body: undefined });
                  setEditing(null);
                }}
              >
                Use the original
              </Button>
            )}
          </div>
        </div>
      ) : (
        <Markdown text={body} className="max-w-none [&>*:first-child]:mt-0 [&>*:last-child]:mb-0" />
      )}

      {!readOnly && editing === null && (
        <footer className="flex flex-wrap items-center gap-2">
          {s.status !== "approved" && (
            <Button
              size="sm"
              variant="primary"
              disabled={blocked}
              title={blocked ? "Confirm the line first" : undefined}
              onClick={() => onChange({ ...s, status: "approved" })}
            >
              <Check strokeWidth={1.5} />
              Approve
            </Button>
          )}
          <Button size="sm" onClick={() => setEditing(body)}>
            <Pencil strokeWidth={1.5} />
            Edit
          </Button>
          {s.status !== "skipped" && (
            <Button size="sm" variant="ghost" onClick={() => onChange({ ...s, status: "skipped" })}>
              <SkipForward strokeWidth={1.5} />
              Skip
            </Button>
          )}
          {s.status !== "pending" && (
            <Button size="sm" variant="ghost" onClick={() => onChange({ ...s, status: "pending" })}>
              <Undo2 strokeWidth={1.5} />
              Undo
            </Button>
          )}
          {onAsk && (
            <Button size="sm" variant="ghost" onClick={onAsk}>
              <MessageSquare strokeWidth={1.5} />
              Ask
            </Button>
          )}
          {chatHint}
        </footer>
      )}
    </article>
  );
}
