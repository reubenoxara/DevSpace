import { describe, expect, it } from "vitest";
import { conversationOf } from "./threads";
import type { ThreadComment } from "./types";

const comment = (id: number, reply: number | null, user: string, at: string): ThreadComment => ({
  id,
  in_reply_to_id: reply,
  user,
  path: "web/a.tsx",
  line: 860,
  original_line: 860,
  side: "RIGHT",
  diff_hunk: null,
  body: `comment ${id}`,
  created_at: at,
});

describe("conversationOf", () => {
  const all = [
    comment(3, 1, "reuben", "2026-11-03T10:00:00Z"),
    comment(1, null, "reuben", "2026-11-01T10:00:00Z"),
    comment(2, 1, "aaron", "2026-11-02T10:00:00Z"),
    comment(9, null, "someone", "2026-11-01T09:00:00Z"),
  ];

  it("gives the whole thread oldest first, from any comment in it", () => {
    for (const id of [1, 2, 3]) {
      expect(conversationOf(all, id).map((c) => c.id)).toEqual([1, 2, 3]);
    }
    expect(conversationOf(all, 9).map((c) => c.id)).toEqual([9]);
  });

  it("is empty for a comment that isn't saved", () => {
    expect(conversationOf(all, 42)).toEqual([]);
  });
});
