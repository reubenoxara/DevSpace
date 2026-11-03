import { useState, type KeyboardEvent } from "react";
import { X } from "lucide-react";
import { cn } from "@/lib/utils";

/**
 * Several short values, e.g. ticket keys. Enter, comma or space adds what's
 * typed; Backspace in the empty box removes the last one; pasting a list splits it.
 */
export function TagInput({
  id,
  value,
  onChange,
  placeholder,
  invalid,
  "aria-describedby": describedBy,
}: {
  id?: string;
  value: string[];
  onChange: (value: string[]) => void;
  placeholder?: string;
  invalid?: boolean;
  "aria-describedby"?: string;
}) {
  const [draft, setDraft] = useState("");

  const add = (text: string) => {
    const parts = text
      .split(/[\s,]+/)
      .map((p) => p.trim())
      .filter((p) => p && !value.includes(p));
    if (parts.length) onChange([...value, ...parts]);
    setDraft("");
  };

  const onKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key === "Enter" || e.key === "," || e.key === " ") {
      if (draft.trim()) {
        e.preventDefault();
        add(draft);
      } else if (e.key !== "Enter") {
        e.preventDefault();
      }
    } else if (e.key === "Backspace" && !draft && value.length) {
      onChange(value.slice(0, -1));
    }
  };

  return (
    <div
      className={cn(
        "flex min-h-8 w-full flex-wrap items-center gap-1 rounded-sm border border-border bg-bg px-1.5 py-1 transition-colors focus-within:shadow-[0_0_0_2px_var(--bg),0_0_0_4px_var(--accent)] hover:border-border-strong",
        invalid && "border-error/60",
      )}
    >
      {value.map((tag) => (
        <span
          key={tag}
          className="inline-flex h-6 items-center gap-1 rounded-[4px] border border-border bg-bg-hover pr-1 pl-2 font-mono text-xs text-fg"
        >
          {tag}
          <button
            type="button"
            aria-label={`Remove ${tag}`}
            onClick={() => onChange(value.filter((v) => v !== tag))}
            className="rounded-sm text-fg-muted hover:text-fg"
          >
            <X className="size-3" strokeWidth={2} />
          </button>
        </span>
      ))}
      <input
        id={id}
        value={draft}
        onChange={(e) => setDraft(e.target.value)}
        onKeyDown={onKeyDown}
        onBlur={() => draft.trim() && add(draft)}
        onPaste={(e) => {
          const text = e.clipboardData.getData("text");
          if (/[\s,]/.test(text.trim())) {
            e.preventDefault();
            add(text);
          }
        }}
        placeholder={value.length ? undefined : placeholder}
        aria-invalid={invalid || undefined}
        aria-describedby={describedBy}
        className="h-6 min-w-24 flex-1 bg-transparent px-1 text-sm text-fg outline-none placeholder:text-fg-subtle"
      />
    </div>
  );
}
