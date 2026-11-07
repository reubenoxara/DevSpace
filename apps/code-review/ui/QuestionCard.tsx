import { useId } from "react";
import { Checkbox } from "@/components/ui/checkbox";
import { Textarea } from "@/components/ui/textarea";
import { Markdown } from "@/features/outputs/Markdown";
import type { Question, QuestionState } from "./types";

/** A question from the report: a private answer, and whether to ask it on the PR. */
export function QuestionCard({
  question: q,
  state: s,
  readOnly = false,
  onChange,
}: {
  question: Question;
  state: QuestionState;
  readOnly?: boolean;
  onChange: (next: QuestionState) => void;
}) {
  const id = useId();
  return (
    <article
      aria-label={q.text}
      className="flex flex-col gap-3 rounded-md border border-border bg-bg-subtle p-4"
    >
      <Markdown text={q.text} className="max-w-none [&>*:first-child]:mt-0 [&>*:last-child]:mb-0" />
      <div className="flex flex-col gap-1.5">
        <label htmlFor={`${id}-answer`} className="text-xs font-medium text-fg-muted">
          Answer
        </label>
        <Textarea
          id={`${id}-answer`}
          value={s.answer}
          rows={2}
          readOnly={readOnly}
          placeholder="Private: saved to your discussed notes, for Revise"
          onChange={(e) => onChange({ ...s, answer: e.target.value })}
        />
      </div>
      <label className="flex items-center gap-2 text-sm text-fg">
        <Checkbox
          checked={s.askOnPr}
          disabled={readOnly}
          onCheckedChange={(on) => onChange({ ...s, askOnPr: on === true })}
        />
        Ask on the PR
      </label>
      {s.askOnPr && (
        <Textarea
          aria-label="Question on the PR"
          value={s.prText}
          rows={2}
          readOnly={readOnly}
          placeholder="The question as you'd ask it on the PR"
          onChange={(e) => onChange({ ...s, prText: e.target.value })}
        />
      )}
    </article>
  );
}
