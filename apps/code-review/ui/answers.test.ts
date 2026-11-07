import { describe, expect, it } from "vitest";
import { ANSWERS_END, ANSWERS_START, answeredCount, splitNotes, writeAnswers } from "./answers";
import { emptyState } from "./names";
import type { Question, ReviewState } from "./types";

const QUESTIONS: Question[] = [
  { id: "q1", text: "Was the CDN plan dropped?", askOnPr: null },
  { id: "q2", text: "Which one does the client want?", askOnPr: null },
];

const answered = (answers: Record<string, string>): ReviewState => ({
  ...emptyState(),
  questions: Object.fromEntries(
    Object.entries(answers).map(([id, answer]) => [id, { answer, askOnPr: false, prText: "" }]),
  ),
});

describe("writeAnswers", () => {
  it("adds the answered questions in a marked block after the notes", () => {
    const text = writeAnswers(
      "Agreed with Sam: keep the exclusions.",
      QUESTIONS,
      answered({ q1: "Yes,\n\ndropped in May.", q2: "  " }),
    );
    expect(text).toBe(
      [
        "Agreed with Sam: keep the exclusions.",
        "",
        ANSWERS_START,
        "- Q: Was the CDN plan dropped?",
        "  A: Yes, dropped in May.",
        ANSWERS_END,
        "",
      ].join("\n"),
    );
    expect(answeredCount(QUESTIONS, answered({ q1: "Yes", q2: "  " }))).toBe(1);
  });

  it("replaces the block and keeps what's around it", () => {
    const first = writeAnswers("Top note.", QUESTIONS, answered({ q1: "Yes" }));
    const withTail = `${first}\nA note under it.\n`;
    const next = writeAnswers(withTail, QUESTIONS, answered({ q2: "The second" }));
    expect(next).toContain("Top note.");
    expect(next).toContain("A note under it.");
    expect(next).toContain("- Q: Which one does the client want?\n  A: The second");
    expect(next).not.toContain("Was the CDN plan dropped?");
    expect(next.split(ANSWERS_START)).toHaveLength(2);
  });

  it("removes the block when nothing is answered, and leaves no notes empty", () => {
    const first = writeAnswers("", QUESTIONS, answered({ q1: "Yes" }));
    expect(first.startsWith(ANSWERS_START)).toBe(true);
    expect(writeAnswers(first, QUESTIONS, answered({}))).toBe("");
    expect(writeAnswers("Just notes", QUESTIONS, answered({}))).toBe("Just notes\n");
  });

  it("splits the notes from the block", () => {
    const text = writeAnswers("My notes.", QUESTIONS, answered({ q1: "Yes" }));
    const { notes, block } = splitNotes(text);
    expect(notes).toBe("My notes.");
    expect(block).toContain("A: Yes");
    expect(splitNotes("Only notes\n")).toEqual({ notes: "Only notes", block: null });
  });
});
