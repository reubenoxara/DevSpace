import { Bot, SquareTerminal } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import type { Tool } from "@/lib/ipc";

export function ToolIcon({ kind }: { kind: Tool["kind"] }) {
  const Icon = kind === "agent" ? Bot : SquareTerminal;
  return (
    <div className="flex size-8 shrink-0 items-center justify-center rounded-sm border border-border bg-bg">
      <Icon className="size-4 text-fg-muted" strokeWidth={1.5} />
    </div>
  );
}

export function ToolBadges({ tool }: { tool: Tool }) {
  return (
    <>
      <Badge>{tool.kind === "agent" ? "Agent" : "Script"}</Badge>
      {tool.interactive && <Badge variant="accent">Interactive</Badge>}
      {tool.confirm && <Badge variant="warning">Asks first</Badge>}
    </>
  );
}
