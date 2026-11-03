import type { ReactNode } from "react";
import type { LucideIcon } from "lucide-react";
import { cn } from "@/lib/utils";

export function EmptyState({
  icon: Icon,
  title,
  description,
  action,
  className,
}: {
  icon: LucideIcon;
  title: string;
  description: ReactNode;
  action?: ReactNode;
  className?: string;
}) {
  return (
    <div
      className={cn(
        "flex flex-col items-center justify-center gap-4 rounded-md border border-border bg-bg-subtle px-6 py-16 text-center",
        className,
      )}
    >
      <div className="flex size-10 items-center justify-center rounded-md border border-border bg-bg">
        <Icon className="size-5 text-fg-muted" strokeWidth={1.5} />
      </div>
      <div className="flex max-w-sm flex-col gap-1">
        <h3 className="text-base font-medium text-fg">{title}</h3>
        <p className="text-sm text-fg-muted">{description}</p>
      </div>
      {action}
    </div>
  );
}
