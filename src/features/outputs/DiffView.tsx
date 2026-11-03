import { cn } from "@/lib/utils";

/** A unified diff with added, removed and hunk lines coloured. */
export function DiffView({ diff }: { diff: string }) {
  const lines = diff.split("\n");
  return (
    <pre
      aria-label="Diff"
      className="overflow-x-auto rounded-md border border-border bg-bg py-2 font-mono text-[12px] leading-5 select-text"
    >
      {lines.map((line, i) => (
        <div
          key={i}
          className={cn(
            "px-3 whitespace-pre",
            line.startsWith("diff --git") &&
              "mt-3 border-y border-border bg-bg-subtle py-1 font-medium text-fg first:mt-0",
            line.startsWith("@@") && "text-accent",
            line.startsWith("+") && !line.startsWith("+++") && "bg-success/10 text-success",
            line.startsWith("-") && !line.startsWith("---") && "bg-error/10 text-error",
            (line.startsWith("+++") || line.startsWith("---") || line.startsWith("index ")) &&
              "text-fg-subtle",
          )}
        >
          {line || " "}
        </div>
      ))}
    </pre>
  );
}
