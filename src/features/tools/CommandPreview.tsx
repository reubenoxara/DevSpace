import { Fragment } from "react";
import type { CommandPart } from "@/lib/ipc";

/**
 * The command as a shell-like line: `{placeholders}` in blue, groups in
 * brackets to show they're dropped when empty.
 */
export function CommandPreview({ command }: { command: CommandPart[] }) {
  return (
    <code
      aria-label="Command"
      className="block overflow-x-auto rounded-sm border border-border bg-bg px-4 py-3 font-mono text-sm leading-6 whitespace-pre-wrap text-fg select-text"
    >
      <span className="text-fg-subtle select-none">$ </span>
      {command.map((part, i) => (
        <Fragment key={i}>
          {i > 0 && " "}
          {typeof part === "string" ? (
            <Arg value={part} />
          ) : (
            <span className="text-fg-muted">
              <span className="text-fg-subtle">[</span>
              {part.map((arg, j) => (
                <Fragment key={j}>
                  {j > 0 && " "}
                  <Arg value={arg} />
                </Fragment>
              ))}
              <span className="text-fg-subtle">]</span>
            </span>
          )}
        </Fragment>
      ))}
    </code>
  );
}

function Arg({ value }: { value: string }) {
  const parts = value.split(/(\{[A-Za-z][A-Za-z0-9_]*\})/);
  return (
    <>
      {parts.map((p, i) =>
        p.startsWith("{") && p.endsWith("}") ? (
          <span key={i} className="text-accent">
            {p}
          </span>
        ) : (
          p
        ),
      )}
    </>
  );
}
