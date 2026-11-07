import { useId, useLayoutEffect, useMemo, useRef, useState, type DragEvent } from "react";
import { Link } from "react-router";
import {
  Bot,
  BookOpen,
  FileText,
  GitBranch,
  GitCommitHorizontal,
  Image,
  MessageSquareText,
  Lock,
  Plug,
  Puzzle,
  SquareTerminal,
  Ticket,
  UserPlus,
  UserRound,
  Users,
  Wrench,
  type LucideIcon,
} from "lucide-react";
import { Switch } from "@/components/ui/switch";
import { sessionPath } from "@/features/agents/format";
import { formatRelative } from "@/features/runs/format";
import type { AgentDef, LastRun, SpottedRole } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import {
  boxUse,
  canvasLayout,
  type Box,
  type BoxKind,
  type BoxUse,
  type CanvasTarget,
} from "./canvas";
import { useAgentLastRun, useConnectorLibrary, usePluginLibrary, useToolLibrary } from "./queries";

const ICONS: Record<BoxKind, LucideIcon> = {
  ticket: Ticket,
  images: Image,
  input: MessageSquareText,
  connector: Plug,
  repo: GitBranch,
  agent: Bot,
  skill: FileText,
  subagent: Users,
  extraSkill: BookOpen,
  plugin: Puzzle,
  pluginScript: SquareTerminal,
  role: UserRound,
  customTool: SquareTerminal,
  tools: Wrench,
  report: FileText,
  commits: GitCommitHorizontal,
};

const TOOL_TYPE = "application/x-devspace-tool";

/**
 * The Agent tab's overview: what goes in, the agent and its parts inside
 * the guardrails, and what comes out, drawn from the agent's own files.
 * Clicking a box opens its editor; dragging a tool onto a sub-agent gives it
 * that tool. A plugin's ticked scripts and the roles its skills start sit
 * under it, each role joined to the sub-agent that fills it.
 */
export function AgentCanvas({
  projectId,
  agentId,
  def,
  paths,
  textOf,
  changed,
  current,
  onOpen,
  onAddTool,
  onAddRole,
}: {
  projectId: string;
  agentId: string;
  def: AgentDef;
  paths: string[];
  textOf: (path: string) => string;
  changed: Set<string>;
  /** The open box's key, or `guardrails`. */
  current: string | null;
  onOpen: (key: string, target: CanvasTarget) => void;
  onAddTool: (path: string, tool: string) => void;
  /** Adds a sub-agent for a role no sub-agent fills, from its description. */
  onAddRole: (role: { role: SpottedRole; item: string }) => void;
}) {
  const library = usePluginLibrary(projectId);
  const tools = useToolLibrary(projectId);
  const connectors = useConnectorLibrary(projectId);
  const layout = useMemo(() => {
    const readiness = Object.fromEntries(
      (connectors.data ?? []).map((c) => [
        c.id,
        { ready: c.clients.filter((x) => x.ready).length, total: c.clients.length },
      ]),
    );
    return canvasLayout(
      def,
      paths,
      textOf,
      library.data?.plugins ?? [],
      tools.data?.tools ?? [],
      readiness,
    );
  }, [def, paths, textOf, library.data, tools.data, connectors.data]);
  const byKey = new Map(layout.boxes.map((b) => [b.key, b]));
  const { frame } = layout;
  // Shrink to fit the column (down to 70%), rather than cut off what comes out.
  const outer = useRef<HTMLDivElement>(null);
  const [room, setRoom] = useState<number | null>(null);
  useLayoutEffect(() => {
    const el = outer.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(([entry]) => setRoom(entry.contentRect.width));
    observer.observe(el);
    return () => observer.disconnect();
  }, []);
  const scale = room ? Math.max(0.7, Math.min(1, room / layout.width)) : 1;
  const last = useAgentLastRun(projectId, agentId);
  const [showRun, setShowRun] = useState(true);
  const run = showRun ? (last.data ?? null) : null;

  return (
    <div className="flex flex-col gap-2">
      {last.data && (
        <LastRunStrip projectId={projectId} run={last.data} shown={showRun} onShow={setShowRun} />
      )}
      <div ref={outer} className="overflow-auto rounded-md border border-border bg-bg p-6">
        <div style={{ width: layout.width * scale, height: layout.height * scale }}>
          <div
            role="group"
            aria-label="Agent canvas"
            className="relative origin-top-left"
            style={{ width: layout.width, height: layout.height, transform: `scale(${scale})` }}
          >
            <svg
              width={layout.width}
              height={layout.height}
              className="absolute inset-0"
              aria-hidden
            >
              {layout.links.map((link) => {
                const a = byKey.get(link.from);
                const b = byKey.get(link.to);
                if (!a || !b) return null;
                return (
                  <path
                    key={`${link.from}-${link.to}`}
                    d={linkPath(link.kind, a, b)}
                    fill="none"
                    stroke={link.kind === "fills" ? "var(--fg-subtle)" : "var(--border-strong)"}
                    strokeDasharray={link.kind === "fills" ? "3 3" : undefined}
                    strokeWidth={1}
                  />
                );
              })}
            </svg>
            <button
              type="button"
              onClick={() => onOpen("guardrails", "guardrails")}
              aria-pressed={current === "guardrails"}
              className={cn(
                "focus-ring absolute rounded-lg border border-dashed border-border-strong text-left transition-colors hover:border-fg-muted",
                current === "guardrails" && "border-fg",
              )}
              style={{ left: frame.x, top: frame.y, width: frame.w, height: frame.h }}
            >
              <span className="absolute -top-px left-3 flex -translate-y-1/2 items-center gap-1.5 bg-bg px-1.5 text-xs text-fg-muted">
                <Lock className="size-3" strokeWidth={1.5} />
                Guardrails
              </span>
              <span className="sr-only">Guardrails</span>
            </button>
            {layout.boxes.map((b) => (
              <CanvasBox
                key={b.key}
                box={b}
                current={current === b.key}
                changed={
                  ["settings", "plugins", "tools", "inputs", "connectors"].includes(b.target)
                    ? false
                    : changed.has(b.target)
                }
                onOpen={() => onOpen(b.key, b.target)}
                use={run ? boxUse(b, run) : null}
                onAddTool={onAddTool}
                onAddRole={onAddRole}
              />
            ))}
          </div>
        </div>
      </div>
    </div>
  );
}

function describeUse(use: BoxUse): string {
  if (!use.calls) return "not used in the last run";
  const times = `${use.calls} time${use.calls === 1 ? "" : "s"}`;
  return `used ${times} in the last run${use.refused ? `, ${use.refused} refused` : ""}`;
}

/** The latest run's summary above the canvas, and whether to show it on the boxes. */
function LastRunStrip({
  projectId,
  run,
  shown,
  onShow,
}: {
  projectId: string;
  run: LastRun;
  shown: boolean;
  onShow: (on: boolean) => void;
}) {
  const id = useId();
  const refused = run.uses.reduce((n, u) => n + u.refused, 0);
  const parts = [
    run.startedAt ? formatRelative(run.startedAt) : null,
    !run.finished ? "still running" : run.isError ? "ended with an error" : null,
    run.costUsd != null ? `$${run.costUsd.toFixed(2)}` : null,
    run.turns != null ? `${run.turns} turns` : null,
    refused ? `${refused} refused` : null,
  ].filter(Boolean);
  return (
    <div
      role="group"
      aria-label="Last run"
      className="flex flex-wrap items-center gap-3 text-xs text-fg-muted"
    >
      <span className="flex items-center gap-2">
        <Switch id={id} checked={shown} onCheckedChange={onShow} />
        <label htmlFor={id} className="text-fg">
          Show the last run
        </label>
      </span>
      <span className={cn(refused > 0 && "text-error")}>{parts.join(" · ")}</span>
      <span className="flex items-center gap-3">
        {run.runId && <Link to={`/runs/${run.runId}`}>Open run</Link>}
        <Link to={sessionPath(projectId, run.sessionId)}>Agent view</Link>
      </span>
    </div>
  );
}

function linkPath(kind: "in" | "part" | "out" | "fills", a: Box, b: Box): string {
  if (kind === "fills") {
    // Out of the role's right edge and into the sub-agent's, inside the frame.
    const x1 = a.x + a.w;
    const x2 = b.x + b.w;
    const y1 = a.y + a.h / 2;
    const y2 = b.y + b.h / 2;
    const out = Math.max(x1, x2) + 14;
    return `M ${x1} ${y1} C ${out} ${y1}, ${out} ${y2}, ${x2} ${y2}`;
  }
  if (kind === "part") {
    // From the agent's left edge down to the part.
    const x = a.x + 12;
    const y = b.y + b.h / 2;
    return `M ${x} ${a.y + a.h} V ${y} H ${b.x}`;
  }
  const x1 = a.x + a.w;
  const y1 = a.y + a.h / 2;
  const x2 = b.x;
  const y2 = b.y + b.h / 2;
  const mid = (x1 + x2) / 2;
  return `M ${x1} ${y1} C ${mid} ${y1}, ${mid} ${y2}, ${x2} ${y2}`;
}

function CanvasBox({
  box,
  current,
  changed,
  use,
  onOpen,
  onAddTool,
  onAddRole,
}: {
  box: Box;
  current: boolean;
  changed: boolean;
  /** What the last run used of it, when that's shown. */
  use: BoxUse | null;
  onOpen: () => void;
  onAddTool: (path: string, tool: string) => void;
  onAddRole: (role: { role: SpottedRole; item: string }) => void;
}) {
  const [over, setOver] = useState(false);
  const Icon = ICONS[box.kind];
  const drop = box.dropPath
    ? {
        onDragOver: (e: DragEvent) => {
          if (!e.dataTransfer.types.includes(TOOL_TYPE)) return;
          e.preventDefault();
          e.dataTransfer.dropEffect = "copy";
          setOver(true);
        },
        onDragLeave: () => setOver(false),
        onDrop: (e: DragEvent) => {
          e.preventDefault();
          setOver(false);
          const tool = e.dataTransfer.getData(TOOL_TYPE);
          if (tool && box.dropPath) onAddTool(box.dropPath, tool);
        },
      }
    : {};

  return (
    <div
      className={cn(
        "absolute flex flex-col rounded-md border bg-bg-subtle transition-colors",
        box.kind === "agent" ? "border-border-strong" : "border-border",
        box.empty && "border-dashed bg-transparent text-fg-muted",
        box.role && "border-warning/60",
        current && "border-fg",
        over && "border-accent bg-accent/10",
        use?.calls === 0 && "opacity-50",
        !!use?.refused && "border-error/60",
      )}
      style={{ left: box.x, top: box.y, width: box.w, height: box.h }}
      {...drop}
    >
      <button
        type="button"
        onClick={onOpen}
        aria-pressed={current}
        aria-label={`${box.label}${box.detail ? `: ${box.detail}` : ""}${use ? ` (${describeUse(use)})` : ""}`}
        className="focus-ring flex h-[58px] w-full shrink-0 flex-col justify-center gap-1 rounded-md px-3 text-left transition-colors hover:bg-bg-hover"
      >
        <span className="flex w-full items-center gap-2 leading-5">
          <Icon className="size-3.5 shrink-0 text-fg-muted" strokeWidth={1.5} />
          <span
            className={cn(
              "truncate text-sm font-medium",
              box.kind !== "agent" && "font-mono text-[13px]",
            )}
            title={box.label}
          >
            {box.label}
          </span>
          {changed && (
            <span
              aria-label="Unsaved"
              className="ml-auto size-1.5 shrink-0 rounded-full bg-warning"
            />
          )}
          {use && (
            <span
              className={cn(
                "shrink-0 font-mono text-[11px]",
                !changed && "ml-auto",
                use.refused ? "text-error" : use.calls ? "text-fg-muted" : "text-fg-subtle",
              )}
              title={describeUse(use)}
            >
              {use.calls ? `${use.calls}x` : "unused"}
              {use.refused ? ` · ${use.refused} refused` : ""}
            </span>
          )}
        </span>
        {box.detail && (
          <span className="truncate text-xs leading-4 text-fg-muted" title={box.detail}>
            {box.detail}
          </span>
        )}
      </button>
      {box.role && (
        <div className="flex px-3 pb-2">
          <button
            type="button"
            onClick={() => box.role && onAddRole(box.role)}
            className="focus-ring flex h-6 items-center gap-1 rounded-sm border border-border bg-bg px-2 text-xs text-fg transition-colors hover:border-border-strong hover:bg-bg-hover"
            aria-label={`Add sub-agent for ${box.label}`}
          >
            <UserPlus className="size-3.5" strokeWidth={1.5} />
            Add sub-agent
          </button>
        </div>
      )}
      {box.chips && (
        <div className="flex flex-wrap gap-1 px-3 pb-2">
          {box.chips.map((tool) => (
            <span
              key={tool}
              draggable
              onDragStart={(e) => {
                e.dataTransfer.setData(TOOL_TYPE, tool);
                e.dataTransfer.effectAllowed = "copy";
              }}
              title={`Drag onto a sub-agent to give it ${tool}`}
              className="h-5 max-w-full cursor-grab truncate rounded-sm border border-border bg-bg px-1.5 font-mono text-[11px] leading-[18px] text-fg-muted hover:border-border-strong hover:text-fg"
            >
              {tool.replace("mcp__devspace__", "")}
            </span>
          ))}
        </div>
      )}
    </div>
  );
}
