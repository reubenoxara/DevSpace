// Parse a review report, ported from code-review's `ui/report.ts`. The runner's
// report starts with `field: value` lines (`status`, `verdict`) and a blank
// line, then the review as the review-ticket skill writes it. Two sections
// keep a fixed format for this:
//
//   ## Suggested review comments        ## Questions for you
//   `path:line`                         - <question>
//   <comment, one or two lines>           - ask on PR: <the same, for the PR>
//   <blank line>

import { hashId } from "./hash";
import type { ParsedReport, Question, Section, SuggestedComment } from "./types";

const COMMENTS_HEADING = /^suggested review comments$/i;
const QUESTIONS_HEADING = /^questions for (you|the user)$/i;
const REF = /^`([^`\s]+):(\d+)(?:-(\d+))?`\s*(?:[-–:]\s*)?(.*)$/;
const REPLY = /^reply to #?(\d+)\s*$/i;
const FIELD = /^([a-z][a-z0-9_]*):[ \t]*(.*?)\s*$/;

/** The leading `field: value` lines, and the report after them. */
export function splitFields(md: string): { fields: Record<string, string>; body: string } {
  const lines = md.split("\n");
  const fields: Record<string, string> = {};
  let i = 0;
  for (; i < lines.length; i++) {
    const m = FIELD.exec(lines[i]);
    if (!m) break;
    fields[m[1]] = m[2];
  }
  if (i === 0) return { fields, body: md };
  return {
    fields,
    body: lines
      .slice(i)
      .join("\n")
      .replace(/^\s*\n/, ""),
  };
}

export function splitSections(md: string): Section[] {
  const sections: Section[] = [];
  let current: Section = { heading: "", level: 0, body: "" };
  const lines: string[] = [];
  const flush = () => {
    current.body = lines.join("\n").trim();
    if (current.heading || current.body) sections.push(current);
    lines.length = 0;
  };
  for (const line of md.split("\n")) {
    const m = /^(#{1,2}) +(.+?)\s*$/.exec(line);
    if (m) {
      flush();
      current = { heading: m[2], level: m[1].length, body: "" };
    } else {
      lines.push(line);
    }
  }
  flush();
  return sections;
}

type Ref = { path: string; start: number | null; line: number; replyTo: number | null };

export function parseComments(body: string): SuggestedComment[] {
  const comments: SuggestedComment[] = [];
  let ref: Ref | null = null;
  let text: string[] = [];
  const flush = () => {
    const joined = text.join("\n").trim();
    if (ref && joined) {
      comments.push({ id: hashId(ref.path, ref.line, joined), ...ref, body: joined });
    }
    ref = null;
    text = [];
  };
  for (const line of body.split("\n")) {
    const m = REF.exec(line.trim());
    if (m) {
      flush();
      const a = Number(m[2]);
      const b = m[3] ? Number(m[3]) : null;
      const reply = REPLY.exec(m[4]);
      const next: Ref =
        b !== null && b > a
          ? { path: m[1], start: a, line: b, replyTo: null }
          : { path: m[1], start: null, line: a, replyTo: null };
      if (reply) next.replyTo = Number(reply[1]);
      else if (m[4]) text.push(m[4]);
      ref = next;
    } else if (line.trim() === "") {
      // A blank line ends the comment, unless it's inside a code fence.
      if (text.filter((l) => l.trim().startsWith("```")).length % 2 === 1) text.push(line);
      else flush();
    } else if (ref) {
      text.push(line);
    }
  }
  flush();
  return comments;
}

export function parseQuestions(body: string): Question[] {
  const questions: Question[] = [];
  let text: string[] = [];
  let ask: string[] | null = null;
  const flush = () => {
    const t = text.join(" ").replace(/\s+/g, " ").trim();
    if (t) {
      const a = ask ? ask.join(" ").replace(/\s+/g, " ").trim() : "";
      questions.push({ id: hashId(t), text: t, askOnPr: a || null });
    }
    text = [];
    ask = null;
  };
  for (const line of body.split("\n")) {
    const item = /^[-*] +(.*)$/.exec(line) ?? /^\d+\. +(.*)$/.exec(line);
    const askLine = /^\s+[-*] +ask on (?:the )?PR:\s*(.*)$/i.exec(line);
    if (item) {
      flush();
      text.push(item[1]);
    } else if (askLine) {
      ask = [askLine[1]];
    } else if (line.trim() && (text.length || ask)) {
      (ask ?? text).push(line.trim().replace(/^[-*] +/, ""));
    }
  }
  flush();
  return questions;
}

export function parseReport(text: string): ParsedReport {
  const { fields, body: md } = splitFields(text);
  const verdict = fields.verdict || (/^\*\*Verdict:\*\*\s*(.+?)\s*$/m.exec(md)?.[1] ?? "");
  const sections = splitSections(md);
  const comments = sections
    .filter((s) => COMMENTS_HEADING.test(s.heading))
    .flatMap((s) => parseComments(s.body));
  const questions = sections
    .filter((s) => QUESTIONS_HEADING.test(s.heading))
    .flatMap((s) => parseQuestions(s.body));

  // The top half is everything before "# Details" (or the first "---" rule).
  const details = /^(?:---\s*\n+)?# Details\s*$/m.exec(md);
  const top = details ? md.slice(0, details.index) : md;
  const summaryMarkdown = splitSections(top)
    .filter((s) => !COMMENTS_HEADING.test(s.heading) && !QUESTIONS_HEADING.test(s.heading))
    .map((s) => (s.heading ? `${"#".repeat(s.level)} ${s.heading}\n\n${s.body}` : s.body))
    .join("\n\n")
    .replace(/\n---\s*$/, "")
    .trim();

  return { fields, verdict, sections, comments, questions, summaryMarkdown, markdown: md };
}
