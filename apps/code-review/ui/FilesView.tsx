import { Fragment, useState, type ReactNode } from "react";
import { ChevronDown, ChevronRight, FileDiff } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Card } from "@/components/ui/card";
import { EmptyState } from "@/components/ui/empty-state";
import { cn } from "@/lib/utils";
import { fileStat } from "./diff";
import type { DiffFile, PlacedComment } from "./types";

const ROW_TONE = {
  add: "bg-success/10",
  del: "bg-error/10",
  ctx: "",
} as const;

const SIGN = { add: "+", del: "-", ctx: " " } as const;

const fileAnchor = (prefix: string, path: string) => `${prefix}-${path.replace(/[^\w-]/g, "_")}`;

/**
 * A diff GitHub-style: the files with their counts, then each file's hunks
 * with old and new line numbers, and comments under the lines they're on.
 */
export function FilesView({
  files,
  comments = [],
  lineOf,
  renderComment,
  anchor = "file",
  empty = "No diff was saved for this PR.",
}: {
  files: DiffFile[];
  /** Comments on the diff's files, not replies. */
  comments?: PlacedComment[];
  lineOf?: (c: PlacedComment) => number | null;
  renderComment?: (c: PlacedComment) => ReactNode;
  anchor?: string;
  empty?: string;
}) {
  const [collapsed, setCollapsed] = useState<Set<string>>(new Set());
  if (files.length === 0) {
    return <EmptyState icon={FileDiff} title="No changes" description={empty} />;
  }
  const toggle = (path: string) =>
    setCollapsed((prev) => {
      const next = new Set(prev);
      if (next.has(path)) next.delete(path);
      else next.add(path);
      return next;
    });

  return (
    <div className="flex flex-col gap-4">
      <Card>
        <ul aria-label="Changed files" className="divide-y divide-border">
          {files.map((f) => {
            const stat = fileStat(f);
            const count = comments.filter((c) => c.diffPath === f.path).length;
            return (
              <li key={f.path}>
                <button
                  type="button"
                  className="focus-ring flex w-full items-center gap-3 px-4 py-1.5 text-left text-[13px] hover:bg-bg-hover"
                  onClick={() =>
                    document
                      .getElementById(fileAnchor(anchor, f.path))
                      ?.scrollIntoView({ block: "start" })
                  }
                >
                  <span className="min-w-0 flex-1 truncate font-mono text-xs text-fg">
                    {f.path}
                  </span>
                  {count > 0 && (
                    <span className="text-xs text-fg-muted">
                      {count} comment{count === 1 ? "" : "s"}
                    </span>
                  )}
                  <Stat {...stat} />
                </button>
              </li>
            );
          })}
        </ul>
      </Card>

      {files.map((f) => {
        const here = comments.filter((c) => c.diffPath === f.path);
        const atLine = new Map<number, PlacedComment[]>();
        const notes: PlacedComment[] = [];
        for (const c of here) {
          const line = lineOf?.(c) ?? null;
          if (line === null) notes.push(c);
          else atLine.set(line, [...(atLine.get(line) ?? []), c]);
        }
        const open = !collapsed.has(f.path);
        return (
          <section
            key={f.path}
            id={fileAnchor(anchor, f.path)}
            aria-label={f.path}
            className="scroll-mt-4 overflow-hidden rounded-md border border-border"
          >
            <header className="flex items-center gap-2 border-b border-border bg-bg-subtle px-3 py-2">
              <button
                type="button"
                aria-label={open ? `Hide ${f.path}` : `Show ${f.path}`}
                aria-expanded={open}
                onClick={() => toggle(f.path)}
                className="focus-ring rounded-sm p-0.5 text-fg-muted hover:bg-bg-hover hover:text-fg"
              >
                {open ? (
                  <ChevronDown className="size-4" strokeWidth={1.5} />
                ) : (
                  <ChevronRight className="size-4" strokeWidth={1.5} />
                )}
              </button>
              <span className="min-w-0 flex-1 truncate font-mono text-xs text-fg">
                {f.status === "renamed" && f.oldPath !== f.path ? `${f.oldPath} → ` : ""}
                {f.path}
              </span>
              {f.status !== "modified" && <Badge>{f.status}</Badge>}
              {here.length > 0 && (
                <Badge>
                  {here.length} comment{here.length === 1 ? "" : "s"}
                </Badge>
              )}
              <Stat {...fileStat(f)} />
            </header>
            {open && (
              <>
                {notes.length > 0 && renderComment && (
                  <div className="flex flex-col gap-3 border-b border-border bg-bg p-3">
                    <p className="text-xs text-fg-muted">
                      No changed lines to put these on. Approved ones go in the review text.
                    </p>
                    {notes.map((c) => (
                      <Fragment key={c.id}>{renderComment(c)}</Fragment>
                    ))}
                  </div>
                )}
                {f.binary ? (
                  <p className="bg-bg px-4 py-3 text-sm text-fg-muted">Binary file</p>
                ) : (
                  <div className="overflow-x-auto bg-bg">
                    <table className="w-full border-collapse font-mono text-[12px] leading-5">
                      <colgroup>
                        <col className="w-12" />
                        <col className="w-12" />
                        <col />
                      </colgroup>
                      <tbody>
                        {f.hunks.map((h, hi) => (
                          <Fragment key={hi}>
                            <tr className="bg-accent/5 text-fg-muted">
                              <td colSpan={2} />
                              <td className="px-3 py-1 whitespace-pre">{h.header}</td>
                            </tr>
                            {h.rows.map((r, ri) => {
                              const cs = r.new !== null ? (atLine.get(r.new) ?? []) : [];
                              return (
                                <Fragment key={ri}>
                                  <tr className={cn(ROW_TONE[r.kind])} data-kind={r.kind}>
                                    <td className="px-2 text-right text-fg-subtle select-none">
                                      {r.old ?? ""}
                                    </td>
                                    <td className="px-2 text-right text-fg-subtle select-none">
                                      {r.new ?? ""}
                                    </td>
                                    <td
                                      className={cn(
                                        "px-3 whitespace-pre select-text",
                                        r.kind === "add" && "text-success",
                                        r.kind === "del" && "text-error",
                                        r.kind === "ctx" && "text-fg",
                                      )}
                                    >
                                      {SIGN[r.kind]}
                                      {r.text}
                                    </td>
                                  </tr>
                                  {cs.length > 0 && renderComment && (
                                    <tr>
                                      <td colSpan={3} className="border-y border-border bg-bg p-3">
                                        <div className="flex max-w-3xl flex-col gap-3">
                                          {cs.map((c) => (
                                            <Fragment key={c.id}>{renderComment(c)}</Fragment>
                                          ))}
                                        </div>
                                      </td>
                                    </tr>
                                  )}
                                </Fragment>
                              );
                            })}
                          </Fragment>
                        ))}
                      </tbody>
                    </table>
                  </div>
                )}
              </>
            )}
          </section>
        );
      })}
    </div>
  );
}

function Stat({ added, removed }: { added: number; removed: number }) {
  return (
    <span className="shrink-0 font-mono text-xs">
      <span className="text-success">+{added}</span> <span className="text-error">−{removed}</span>
    </span>
  );
}
