import type { ComponentProps } from "react";
import { Switch as SwitchPrimitive } from "radix-ui";
import { cn } from "@/lib/utils";

export function Switch({ className, ...props }: ComponentProps<typeof SwitchPrimitive.Root>) {
  return (
    <SwitchPrimitive.Root
      className={cn(
        "focus-ring inline-flex h-5 w-9 shrink-0 items-center rounded-full border border-border bg-bg-hover transition-colors disabled:opacity-50 data-[state=checked]:border-fg data-[state=checked]:bg-fg",
        className,
      )}
      {...props}
    >
      <SwitchPrimitive.Thumb className="block size-4 translate-x-px rounded-full bg-fg-muted transition-transform data-[state=checked]:translate-x-[17px] data-[state=checked]:bg-bg" />
    </SwitchPrimitive.Root>
  );
}
