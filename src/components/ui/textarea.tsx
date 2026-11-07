import type { ComponentProps } from "react";
import { cn } from "@/lib/utils";

export function Textarea({ className, ...props }: ComponentProps<"textarea">) {
  return (
    <textarea
      className={cn(
        "focus-ring min-h-16 w-full rounded-sm border border-border bg-bg px-2.5 py-1.5 text-sm leading-5 text-fg transition-colors placeholder:text-fg-subtle hover:border-border-strong disabled:cursor-not-allowed disabled:opacity-50",
        className,
      )}
      {...props}
    />
  );
}
