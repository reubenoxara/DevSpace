import type { CommentState, PlacedComment } from "./types";

/** The line a comment sits on in the diff, after any move the user confirmed. */
export function lineOf(c: PlacedComment, s: CommentState): number | null {
  return s.line ?? (c.placement.kind === "summary" ? null : c.placement.line);
}

/** A moved comment whose line the user hasn't confirmed can't be approved yet. */
export function needsConfirm(c: PlacedComment, s: CommentState): boolean {
  return c.replyTo === null && c.placement.kind === "moved" && s.line === undefined;
}
