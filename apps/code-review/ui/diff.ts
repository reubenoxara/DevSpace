// Parse a unified diff (`git diff base...head`) and work out where each
// suggested comment can go: GitHub only takes review comments on lines inside
// the diff's hunks, so a comment on any other line is moved to the nearest one.
// Ported from code-review's `ui/diff.ts`.

import type { DiffFile, DiffHunk, Placement, PlacedComment, SuggestedComment } from "./types";

const HUNK = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@(.*)$/;

export function parseDiff(text: string): DiffFile[] {
  const files: DiffFile[] = [];
  let file: DiffFile | null = null;
  let hunk: DiffHunk | null = null;
  let oldNo = 0;
  let newNo = 0;

  // Files with Windows line endings keep a trailing \r on every line.
  for (const line of text.split("\n").map((l) => l.replace(/\r$/, ""))) {
    const start = /^diff --git a\/(.+) b\/(.+)$/.exec(line);
    if (start) {
      file = { path: start[2], oldPath: start[1], status: "modified", binary: false, hunks: [] };
      files.push(file);
      hunk = null;
      continue;
    }
    if (!file) continue;

    const h = HUNK.exec(line);
    if (h) {
      oldNo = Number(h[1]);
      newNo = Number(h[2]);
      hunk = { header: line, rows: [] };
      file.hunks.push(hunk);
      continue;
    }
    if (!hunk) {
      if (line.startsWith("new file mode")) file.status = "added";
      else if (line.startsWith("deleted file mode")) file.status = "deleted";
      else if (line.startsWith("rename from ")) file.status = "renamed";
      else if (line.startsWith("Binary files")) file.binary = true;
      continue;
    }
    if (line.startsWith("+"))
      hunk.rows.push({ kind: "add", old: null, new: newNo++, text: line.slice(1) });
    else if (line.startsWith("-"))
      hunk.rows.push({ kind: "del", old: oldNo++, new: null, text: line.slice(1) });
    else if (line.startsWith(" "))
      hunk.rows.push({ kind: "ctx", old: oldNo++, new: newNo++, text: line.slice(1) });
    // "\ No newline at end of file" and the trailing empty line are skipped.
  }
  return files;
}

/** New-side line number → index of the hunk it's in, for lines GitHub can comment on. */
export function commentableLines(file: DiffFile): Map<number, number> {
  const lines = new Map<number, number>();
  file.hunks.forEach((hunk, i) => {
    for (const row of hunk.rows) if (row.new !== null) lines.set(row.new, i);
  });
  return lines;
}

/** Lines added and removed in a file. */
export function fileStat(file: DiffFile): { added: number; removed: number } {
  let added = 0;
  let removed = 0;
  for (const h of file.hunks) {
    for (const r of h.rows) {
      if (r.kind === "add") added++;
      else if (r.kind === "del") removed++;
    }
  }
  return { added, removed };
}

/** The diff file a report path refers to: an exact match, or a bare name matching one file. */
export function findFile(files: DiffFile[], path: string): DiffFile | null {
  const exact = files.find((f) => f.path === path);
  if (exact) return exact;
  const byName = files.filter((f) => f.path.endsWith("/" + path));
  return byName.length === 1 ? byName[0] : null;
}

function nearest(lines: Iterable<number>, target: number): number | null {
  let best: number | null = null;
  for (const n of lines) {
    if (
      best === null ||
      Math.abs(n - target) < Math.abs(best - target) ||
      (Math.abs(n - target) === Math.abs(best - target) && n < best)
    )
      best = n;
  }
  return best;
}

export function place(comment: SuggestedComment, files: DiffFile[]): PlacedComment {
  const file = findFile(files, comment.path);
  const result = (placement: Placement): PlacedComment => ({
    ...comment,
    diffPath: file?.path ?? null,
    placement,
  });
  if (!file) return result({ kind: "summary", reason: "The file isn't changed in this PR" });

  const lines = commentableLines(file);
  if (lines.size === 0) {
    return result({ kind: "summary", reason: "The file has no lines on the new side of the diff" });
  }

  const { start, line } = comment;
  if (lines.has(line)) {
    const keepStart = start !== null && lines.has(start) && lines.get(start) === lines.get(line);
    return result({ kind: "inline", line, start: keepStart ? start : null });
  }
  // The end of a range isn't in the diff but its start is: comment on the start.
  if (start !== null && lines.has(start))
    return result({ kind: "inline", line: start, start: null });

  return result({ kind: "moved", line: nearest(lines.keys(), line) ?? line, from: line });
}
