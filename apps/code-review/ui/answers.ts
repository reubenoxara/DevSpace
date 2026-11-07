// The discussed notes (`discussed/<name>.md` in the App's data folder): the
// user's own notes, then the answered questions in a marked block that's
// replaced on every save. Ported from code-review's `ui/state.ts`.

import type { Question, ReviewState } from "./types";

export const ANSWERS_START = "<!-- code review answers: written by DevSpace, change them there -->";
export const ANSWERS_END = "<!-- /code review answers -->";

/** The notes outside the answers block, and the block itself (`null` when there isn't one). */
export function splitNotes(text: string): { notes: string; block: string | null } {
  const start = text.indexOf(ANSWERS_START);
  const end = text.indexOf(ANSWERS_END);
  if (start === -1 || end < start) return { notes: text.trim(), block: null };
  const notes = (text.slice(0, start) + text.slice(end + ANSWERS_END.length))
    .replace(/\n{3,}/g, "\n\n")
    .trim();
  return { notes, block: text.slice(start, end + ANSWERS_END.length) };
}

/**
 * The notes with the answered questions written into the marked block,
 * replacing the block that was there. Text outside the block is kept.
 */
export function writeAnswers(existing: string, questions: Question[], state: ReviewState): string {
  const answered = questions
    .map((q) => ({ q, answer: state.questions[q.id]?.answer.trim() ?? "" }))
    .filter((a) => a.answer);
  const block = answered.length
    ? [
        ANSWERS_START,
        ...answered.map(({ q, answer }) => `- Q: ${q.text}\n  A: ${answer.replace(/\n+/g, " ")}`),
        ANSWERS_END,
      ].join("\n")
    : "";

  const start = existing.indexOf(ANSWERS_START);
  const end = existing.indexOf(ANSWERS_END);
  let next: string;
  if (start !== -1 && end > start) {
    next = existing.slice(0, start) + block + existing.slice(end + ANSWERS_END.length);
  } else {
    next = block
      ? existing.replace(/\s*$/, existing.trim() ? "\n\n" : "") + block + "\n"
      : existing;
  }
  next = next.replace(/\n{3,}/g, "\n\n");
  return next.trim() ? next.replace(/\s*$/, "\n") : "";
}

/** How many questions have an answer. */
export function answeredCount(questions: Question[], state: ReviewState): number {
  return questions.filter((q) => state.questions[q.id]?.answer.trim()).length;
}
