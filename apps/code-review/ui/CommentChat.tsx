import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { CornerDownRight, MessageSquare, RotateCcw, Send, Square } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Textarea } from "@/components/ui/textarea";
import { ipc, type AppSummary, type ChatEvent } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { Markdown } from "@/features/outputs/Markdown";
import { appKeys, useAppFile, useWriteAppFile } from "@/apps/kit/queries";
import {
  chatDir,
  chatPath,
  chatPrompt,
  commentRef,
  emptyChat,
  parseChat,
  type ChatFile,
  type ChatMessage,
} from "./chat";
import { AGENT_ID, VOICE_GUIDE, type ReportName } from "./names";
import type { PlacedComment, PullRequest, ThreadComment } from "./types";

/** "2 messages" beside a comment's Ask, read from its chat file. */
export function ChatCount({
  app,
  name,
  commentId,
}: {
  app: AppSummary;
  name: string;
  commentId: string;
}) {
  const file = useAppFile(app, chatPath(name, commentId));
  const n = parseChat(file.data?.text).messages.length;
  if (n === 0) return null;
  return (
    <span className="text-xs text-fg-muted">
      {n} message{n === 1 ? "" : "s"}
    </span>
  );
}

type Turn = { question: string; answer: string };

/**
 * A right-hand sheet over the report: a chat with Claude about one suggested
 * comment. It only answers questions; DevSpace runs it read-only and saves it
 * in the App's data folder.
 */
export function CommentChat({
  app,
  info,
  comment: c,
  body,
  conversation = [],
  pr,
  client,
  account,
  open,
  onOpenChange,
}: {
  app: AppSummary;
  info: ReportName;
  comment: PlacedComment;
  /** The comment as it stands now: the user's edit, else the report's. */
  body: string;
  /** For a reply: the whole thread it goes in, oldest first. */
  conversation?: ThreadComment[];
  pr: PullRequest | null;
  /** The client repo and Claude account the review's last run used. */
  client: string | null;
  account: string | null;
  open: boolean;
  onOpenChange: (open: boolean) => void;
}) {
  const path = chatPath(info.name, c.id);
  const queryClient = useQueryClient();
  const file = useAppFile(app, path, open);
  const saved = parseChat(file.data?.text);
  const write = useWriteAppFile(app);
  const [draft, setDraft] = useState("");
  const [turn, setTurn] = useState<Turn | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [confirmNew, setConfirmNew] = useState(false);
  const running = turn !== null;
  const scroller = useRef<HTMLDivElement>(null);

  const messages = saved.messages.length + (turn ? 2 : 0);
  useEffect(() => {
    const el = scroller.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [messages, turn?.answer, error]);

  /** What DevSpace saved once the turn ended, without reading the file again. */
  const record = (added: ChatMessage[]) => {
    queryClient.setQueryData(
      appKeys.file(app, path),
      (old: { text: string; version: string } | null | undefined) => {
        const chat: ChatFile = parseChat(old?.text);
        return {
          text: JSON.stringify({ ...chat, messages: [...chat.messages, ...added] }),
          version: old?.version ?? "",
        };
      },
    );
    void queryClient.invalidateQueries({ queryKey: appKeys.files(app, chatDir(info.name)) });
  };

  const send = () => {
    const question = draft.trim();
    if (!question || running) return;
    setDraft("");
    setError(null);
    setTurn({ question, answer: "" });
    const at = new Date().toISOString();
    const onEvent = (event: ChatEvent) => {
      if (event.kind === "text") {
        setTurn((t) => (t ? { ...t, answer: t.answer + event.delta } : t));
        return;
      }
      const now = new Date().toISOString();
      if (event.kind === "done") {
        record([
          { role: "user", text: question, at },
          { role: "assistant", text: event.text, at: now },
        ]);
      } else {
        record([{ role: "user", text: question, at }]);
        setError(event.message);
      }
      setTurn(null);
    };
    ipc
      .appChatSend(
        app.projectId,
        app.id,
        AGENT_ID,
        path,
        {
          reportName: info.name,
          prompt: chatPrompt({ comment: c, body, conversation, info, pr }),
          client,
          account,
          voiceGuide: VOICE_GUIDE,
        },
        question,
        onEvent,
      )
      .catch((err: unknown) => {
        setTurn(null);
        setDraft(question);
        setError(err instanceof Error ? err.message : String(err));
      });
  };

  const stop = () => {
    ipc.appChatStop(app.projectId, app.id, path).catch((err: unknown) => {
      setError(err instanceof Error ? err.message : String(err));
    });
  };

  const onKeyDown = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
      e.preventDefault();
      send();
    }
  };

  const newChat = () => {
    write
      .mutateAsync({ path, text: JSON.stringify(emptyChat(), null, 2) + "\n", version: null })
      .then(() => {
        setError(null);
        setConfirmNew(false);
      })
      .catch((err: unknown) => setError(err instanceof Error ? err.message : String(err)));
  };

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent
        aria-label="Ask about this comment"
        className="top-0 right-0 left-auto flex h-full max-w-xl translate-x-0 translate-y-0 flex-col rounded-none border-0 border-l"
      >
        <DialogHeader className="border-b border-border pr-12">
          <DialogTitle className="flex items-center gap-2 text-lg">
            <MessageSquare className="size-4" strokeWidth={1.5} />
            Ask about this comment
          </DialogTitle>
          <DialogDescription>
            Claude answers questions about the comment and the code. It reads the review and the
            PR&apos;s code, and never changes the comment or any file. Wording it suggests for the
            PR follows your review voice.
          </DialogDescription>
        </DialogHeader>

        <div
          ref={scroller}
          className="flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto px-6 py-4"
        >
          <section
            aria-label="The comment"
            className="flex flex-col gap-2 rounded-md border border-border bg-bg p-3 text-sm"
          >
            <span className="font-mono text-xs text-fg">{commentRef(c)}</span>
            {c.replyTo !== null && conversation.length > 0 && (
              <div className="flex flex-col gap-1 text-[13px] text-fg-muted">
                {conversation.map((t) => (
                  <p key={t.id} className="flex items-start gap-1.5">
                    <CornerDownRight className="mt-0.5 size-3.5 shrink-0" strokeWidth={1.5} />
                    <span>
                      <span className="font-medium text-fg">
                        {pr?.viewer && t.user === pr.viewer ? "You" : t.user}
                      </span>
                      : {t.body.length > 200 ? `${t.body.slice(0, 200)}…` : t.body}
                    </span>
                  </p>
                ))}
              </div>
            )}
            <Markdown
              text={body}
              className="max-w-none [&>*:first-child]:mt-0 [&>*:last-child]:mb-0"
            />
          </section>

          {file.isPending && open ? (
            <p className="text-sm text-fg-muted">Loading the chat…</p>
          ) : (
            saved.messages.length === 0 &&
            !turn && (
              <p className="text-sm text-fg-muted">
                Ask why it matters, whether it&apos;s right, or how the code handles it.
              </p>
            )
          )}

          <ol aria-label="Messages" className="flex flex-col gap-4">
            {saved.messages.map((m, i) => (
              <Message key={i} role={m.role} text={m.text} />
            ))}
            {turn && (
              <>
                <Message role="user" text={turn.question} />
                <Message role="assistant" text={turn.answer} streaming />
              </>
            )}
          </ol>

          {error && (
            <p
              role="alert"
              className="rounded-sm border border-error/40 bg-error/5 px-3 py-2 text-[13px] text-error"
            >
              {error}
            </p>
          )}
        </div>

        <div className="flex flex-col gap-2 border-t border-border px-6 py-4">
          {confirmNew ? (
            <div
              role="group"
              aria-label="Start a new chat"
              className="flex flex-wrap items-center gap-2 text-[13px]"
            >
              <span className="text-fg-muted">Clear this chat and start again?</span>
              <Button size="sm" variant="destructive" onClick={newChat} disabled={write.isPending}>
                Clear chat
              </Button>
              <Button size="sm" variant="ghost" onClick={() => setConfirmNew(false)}>
                Cancel
              </Button>
            </div>
          ) : (
            <Textarea
              aria-label="Question"
              value={draft}
              rows={3}
              placeholder="Ask about this comment. Enter sends, Shift+Enter for a new line."
              onChange={(e) => setDraft(e.target.value)}
              onKeyDown={onKeyDown}
              autoFocus
            />
          )}
        </div>
        <DialogFooter className="justify-between rounded-none">
          <Button
            size="sm"
            variant="ghost"
            disabled={running || confirmNew || saved.messages.length === 0}
            onClick={() => setConfirmNew(true)}
          >
            <RotateCcw strokeWidth={1.5} />
            New chat
          </Button>
          {running ? (
            <Button size="sm" onClick={stop}>
              <Square strokeWidth={1.5} />
              Stop
            </Button>
          ) : (
            <Button
              size="sm"
              variant="primary"
              disabled={!draft.trim() || confirmNew}
              onClick={send}
            >
              <Send strokeWidth={1.5} />
              Send
            </Button>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

function Message({
  role,
  text,
  streaming = false,
}: {
  role: "user" | "assistant";
  text: string;
  streaming?: boolean;
}) {
  if (role === "user") {
    return (
      <li aria-label="You" className="flex justify-end">
        <p className="max-w-[85%] rounded-md bg-bg-hover px-3 py-2 text-sm whitespace-pre-wrap text-fg select-text">
          {text}
        </p>
      </li>
    );
  }
  return (
    <li aria-label="Claude" aria-busy={streaming || undefined} className="flex flex-col gap-1">
      {text ? (
        <Markdown
          text={text}
          className={cn("max-w-none [&>*:first-child]:mt-0 [&>*:last-child]:mb-0")}
        />
      ) : (
        <p className="text-sm text-fg-muted motion-safe:animate-pulse">Thinking…</p>
      )}
    </li>
  );
}
