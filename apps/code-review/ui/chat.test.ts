import { describe, expect, it } from "vitest";
import { chatPrompt } from "./chat";
import { parseReportName } from "./names";
import type { PlacedComment, PullRequest, ThreadComment } from "./types";
import { NAME, PULL } from "./testing";

const thread = (
  id: number,
  reply: number | null,
  user: string,
  extra: Partial<ThreadComment> = {},
): ThreadComment => ({
  id,
  in_reply_to_id: reply,
  user,
  path: "web/a.tsx",
  line: 860,
  original_line: 860,
  side: "RIGHT",
  diff_hunk: null,
  body: `comment ${id}`,
  created_at: `2026-11-0${id % 9}T10:00:00Z`,
  ...extra,
});

describe("chatPrompt", () => {
  it("opens a reply's chat with the whole thread, its status and its images", () => {
    const comment: PlacedComment = {
      id: "c1",
      path: "web/a.tsx",
      start: null,
      line: 860,
      body: "ticket says the pill shows - can we keep it?",
      replyTo: 2,
      diffPath: "web/a.tsx",
      placement: { kind: "inline", line: 860, start: null },
    };
    const pr: PullRequest = { ...PULL, viewer: "reuben" };
    const prompt = chatPrompt({
      comment,
      body: comment.body,
      conversation: [
        thread(1, null, "reuben", { thread_outdated: true }),
        thread(2, 1, "aaron", { images: ["/out/pulls/x-images/thread-2-1.png"] }),
      ],
      info: parseReportName(NAME)!,
      pr,
    });
    expect(prompt).toContain("It's a reply in this review thread on web/a.tsx:860 (outdated)");
    expect(prompt).toContain("me (reuben):\n> comment 1");
    expect(prompt).toContain("aaron:\n> comment 2");
    expect(prompt).toContain(
      "(Its images, downloaded for you to open with Read: /out/pulls/x-images/thread-2-1.png)",
    );
  });
});
