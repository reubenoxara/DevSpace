// A chat about one suggested comment: its file in the App's data folder and
// the opening context Claude gets. DevSpace runs and saves the chat
// (`appChatSend`); the App only reads the file and builds the context.
import type { PullRequest, PlacedComment, ThreadComment } from "./types";
import type { ReportName } from "./names";

export interface ChatMessage {
  role: "user" | "assistant";
  text: string;
  at: string;
}

/** `chats/<name>/<commentId>.json`, as DevSpace writes it. */
export interface ChatFile {
  sessionId: string | null;
  account: string | null;
  messages: ChatMessage[];
}

export const chatDir = (name: string) => `chats/${name}`;
export const chatPath = (name: string, commentId: string) => `${chatDir(name)}/${commentId}.json`;

export function emptyChat(): ChatFile {
  return { sessionId: null, account: null, messages: [] };
}

/** A chat file's text; an empty chat when there's none or it can't be read. */
export function parseChat(text: string | null | undefined): ChatFile {
  if (!text) return emptyChat();
  try {
    const raw = JSON.parse(text) as Partial<ChatFile> | null;
    if (!raw || typeof raw !== "object") return emptyChat();
    return {
      sessionId: typeof raw.sessionId === "string" ? raw.sessionId : null,
      account: typeof raw.account === "string" ? raw.account : null,
      messages: (Array.isArray(raw.messages) ? raw.messages : []).filter(
        (m): m is ChatMessage =>
          !!m &&
          (m.role === "user" || m.role === "assistant") &&
          typeof m.text === "string" &&
          typeof m.at === "string",
      ),
    };
  } catch {
    return emptyChat();
  }
}

/** `path:line`, or `path:start-end`. */
export function commentRef(c: Pick<PlacedComment, "path" | "start" | "line">): string {
  return `${c.path}:${c.start ? `${c.start}-` : ""}${c.line}`;
}

/**
 * What Claude is told when a chat opens: the comment, the whole thread it goes in,
 * the PR and the ticket, and where the review's files are.
 */
export function chatPrompt({
  comment: c,
  body,
  conversation = [],
  info,
  pr,
}: {
  comment: PlacedComment;
  /** The comment as it stands now: the user's edit, else the report's. */
  body: string;
  /** For a reply: the whole thread it goes in, oldest first. */
  conversation?: ThreadComment[];
  info: ReportName;
  pr: PullRequest | null;
}): string {
  const lines = [
    `I'm reviewing pull request #${pr?.number || info.pr}${pr?.title ? ` "${pr.title}"` : ""} in ${info.slug}${
      info.noTicket ? "" : `, for ticket ${info.key}`
    }. DevSpace's code review suggested this comment on ${commentRef(c)}${
      body !== c.body ? " (I've edited it)" : ""
    }:`,
    "",
    body
      .split("\n")
      .map((l) => `> ${l}`)
      .join("\n"),
  ];
  if (c.replyTo !== null) {
    if (conversation.length === 0) {
      lines.push(
        "",
        `It's a reply in an existing review thread, to comment ${c.replyTo}, which isn't in the PR's saved threads.`,
      );
    } else {
      const first = conversation[0];
      const status = [
        first.thread_resolved ? "resolved" : null,
        first.thread_outdated ? "outdated" : null,
      ].filter(Boolean);
      lines.push(
        "",
        `It's a reply in this review thread${first.path ? ` on ${first.path}${first.line ? `:${first.line}` : ""}` : ""}${
          status.length ? ` (${status.join(", ")})` : ""
        }, oldest first:`,
      );
      for (const t of conversation) {
        const who = pr?.viewer && t.user === pr.viewer ? `me (${t.user})` : t.user;
        lines.push(
          "",
          `${who}:`,
          t.body
            .split("\n")
            .map((l) => `> ${l}`)
            .join("\n"),
        );
        if (t.images?.length) {
          lines.push(`(Its images, downloaded for you to open with Read: ${t.images.join(", ")})`);
        }
      }
    }
  }
  lines.push(
    "",
    `The PR's diff is pulls/${info.name}.diff and the full review is reports/${info.name}.md, in the agent's out folder.`,
  );
  return lines.join("\n");
}
