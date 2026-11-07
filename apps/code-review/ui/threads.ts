import type { ThreadComment } from "./types";

/**
 * The whole review thread a comment is in: its first comment and every
 * reply under it, oldest first. Empty when the comment isn't in the PR's
 * saved threads.
 */
export function conversationOf(all: ThreadComment[], id: number): ThreadComment[] {
  const byId = new Map(all.map((c) => [c.id, c]));
  let root = byId.get(id);
  const seen = new Set<number>();
  while (root && root.in_reply_to_id !== null && byId.has(root.in_reply_to_id)) {
    if (seen.has(root.id)) break;
    seen.add(root.id);
    root = byId.get(root.in_reply_to_id);
  }
  if (!root) return [];
  const ids = new Set([root.id]);
  for (let grew = true; grew;) {
    grew = false;
    for (const c of all) {
      if (c.in_reply_to_id !== null && ids.has(c.in_reply_to_id) && !ids.has(c.id)) {
        ids.add(c.id);
        grew = true;
      }
    }
  }
  return all
    .filter((c) => ids.has(c.id))
    .sort((a, b) => a.created_at.localeCompare(b.created_at) || a.id - b.id);
}
