import type { AgentDef, LastRun, PluginInfo, SpottedRole, ToolInfo } from "@/lib/ipc";
import { CONNECTOR_GROUPS, duringReads, pluginItemIds, pluginRoleSlots } from "./model";

/** What a box opens in the side panel: a panel name or a file path. */
export type CanvasTarget =
  "settings" | "plugins" | "tools" | "inputs" | "connectors" | "guardrails" | string;

export type BoxKind =
  | "ticket"
  | "images"
  | "input"
  | "connector"
  | "repo"
  | "agent"
  | "skill"
  | "subagent"
  | "extraSkill"
  | "plugin"
  | "pluginScript"
  | "role"
  | "customTool"
  | "tools"
  | "report"
  | "commits";

export type Box = {
  key: string;
  kind: BoxKind;
  label: string;
  detail: string | null;
  target: CanvasTarget;
  x: number;
  y: number;
  w: number;
  h: number;
  /** A sub-agent's file, where dropping a tool adds it. */
  dropPath?: string;
  /** Tools that can be dragged onto a sub-agent (the Tools box). */
  chips?: string[];
  /** A place for something the agent doesn't have yet, drawn dashed. */
  empty?: boolean;
  /** Drawn indented under the part it belongs to (a plugin's scripts and roles). */
  child?: boolean;
  /** A role no sub-agent fills yet, which Add sub-agent fills. */
  role?: { role: SpottedRole; item: string };
};

/**
 * `in`: into the agent; `part`: the agent (or a plugin) to a part; `out`: out
 * of the agent; `fills`: a plugin's role to the sub-agent that fills it.
 */
export type Link = { from: string; to: string; kind: "in" | "part" | "out" | "fills" };

export type CanvasLayout = {
  boxes: Box[];
  links: Link[];
  frame: { x: number; y: number; w: number; h: number };
  width: number;
  height: number;
};

const BOX_W = 220;
const BOX_H = 60;
const GAP = 16;
const IN_X = 0;
const AGENT_X = 290;
const PART_X = AGENT_X + 28;
const PART_W = BOX_W - 28;
const OUT_X = 600;
const TOP = 44;
/** How far a plugin's scripts and roles sit in from it. */
const CHILD_INDENT = 20;
/** Room under a role no sub-agent fills, for its Add sub-agent button. */
const ROLE_ACTION = 28;

/** A chip's width in the Tools box: 11 px mono text, padding and border. */
const chipWidth = (tool: string) => tool.replace("mcp__devspace__", "").length * 6.7 + 14;
const CHIP_ROW = 24;

/** How many rows the chips need in a box of `width`, packed left to right. */
export function chipRows(chips: string[], width: number): number {
  const inner = width - 24;
  let rows = chips.length ? 1 : 0;
  let used = 0;
  for (const c of chips) {
    const w = Math.min(chipWidth(c), inner);
    if (used > 0 && used + 4 + w > inner) {
      rows += 1;
      used = w;
    } else {
      used += (used > 0 ? 4 : 0) + w;
    }
  }
  return rows;
}

const BASE_TOOLS = ["Read", "Grep", "Glob", "Bash"];
const EDIT_TOOLS = ["Edit", "Write"];

const INPUT_KIND: Record<AgentDef["inputs"][number]["kind"], string> = {
  text: "Text",
  longText: "Notes",
  choice: "A choice",
  file: "A file",
};

const WORKSPACE_DETAIL: Record<AgentDef["workspace"], string> = {
  none: "No repository",
  readOnly: "Read-only worktree",
  ticket: "Its own branch",
  pullRequest: "A pull request",
};

/** A sub-agent's `tools:` from its front matter; `null` when it has every tool. */
export function subagentTools(text: string): string[] | null {
  const fm = /^---\n([\s\S]*?)\n---/.exec(text);
  const line = fm?.[1].split("\n").find((l) => l.startsWith("tools:"));
  if (!line) return null;
  return line
    .slice("tools:".length)
    .split(",")
    .map((t) => t.trim())
    .filter(Boolean);
}

/**
 * A sub-agent's text with `tool` added to its `tools:`. One with no `tools:`
 * already has every tool, so it's left as it is (`null`).
 */
export function withSubagentTool(text: string, tool: string): string | null {
  const tools = subagentTools(text);
  if (tools === null || tools.includes(tool)) return null;
  return text.replace(/^(---\n[\s\S]*?)^tools:.*$/m, `$1tools: ${[...tools, tool].join(", ")}`);
}

/** The tools that can be dragged onto a sub-agent. */
export function draggableTools(def: AgentDef): string[] {
  return [
    ...BASE_TOOLS,
    ...(def.permissions === "edit" ? EDIT_TOOLS : []),
    ...duringReads(def.connectors).map((c) => `mcp__devspace__${connectorTool(c)}`),
  ];
}

function connectorTool(id: string): string {
  return id.replace(/[A-Z]/g, (c) => `_${c.toLowerCase()}`);
}

function pluginDetail(def: AgentDef, name: string, plugin: PluginInfo | undefined): string {
  const use = def.plugins.find((p) => p.name === name);
  if (!plugin) return "Not in the library";
  if (!plugin.downloaded) return "Not downloaded";
  if (!use?.only) return "Everything";
  const all = pluginItemIds(plugin).length;
  return `${use.only.length} of ${all}`;
}

/**
 * The canvas for an agent, from its settings and files: what goes in on the
 * left, the agent and its parts inside the guardrails, what comes out on the
 * right.
 */
export function canvasLayout(
  def: AgentDef,
  paths: string[],
  textOf: (path: string) => string,
  library: PluginInfo[],
  toolLibrary: ToolInfo[] = [],
  /** Per service id, how many repos are set up for it of how many. */
  readiness: Record<string, { ready: number; total: number }> = {},
): CanvasLayout {
  const boxes: Box[] = [];
  const links: Link[] = [];
  const box = (b: Omit<Box, "w" | "h"> & { w?: number; h?: number }) =>
    boxes.push({ w: BOX_W, h: BOX_H, ...b });

  // What goes in.
  const inputs: Omit<Box, "x" | "y" | "w" | "h">[] = [];
  if (def.context.ticket) {
    inputs.push({
      key: "ticket",
      kind: "ticket",
      label: "Ticket",
      detail: "Fetched from Jira",
      target: "settings",
    });
    if (def.context.images) {
      inputs.push({
        key: "images",
        kind: "images",
        label: "Images",
        detail: "The ticket's screenshots",
        target: "settings",
      });
    }
  }
  for (const input of def.inputs) {
    inputs.push({
      key: `input-${input.name}`,
      kind: "input",
      label: input.label || input.name,
      detail: `${INPUT_KIND[input.kind]}${input.required ? ", required" : ""} · from you`,
      target: "inputs",
    });
  }
  if (def.inputs.length === 0) {
    inputs.push({
      key: "inputs-none",
      kind: "input",
      label: "Inputs",
      detail: "None yet: add notes, a choice or a file",
      target: "inputs",
      empty: true,
    });
  }
  for (const group of CONNECTOR_GROUPS) {
    const ticked = group.reads
      .filter((r) => def.connectors[r.id])
      .map((r) => ({
        ...r,
        label: def.connectors[r.id] === "before" ? `${r.label} (before)` : r.label,
      }));
    if (ticked.length) {
      const r = readiness[group.id];
      inputs.push({
        key: `connector-${group.service}`,
        kind: "connector",
        label: `${group.service} reads`,
        detail:
          ticked.map((r) => r.label).join(" · ") +
          (r && r.total > 0 ? ` · ${r.ready} of ${r.total} repos` : ""),
        target: "connectors",
      });
    }
  }
  if (def.workspace !== "none") {
    inputs.push({
      key: "repo",
      kind: "repo",
      label: "Repository",
      detail: WORKSPACE_DETAIL[def.workspace],
      target: "settings",
    });
  }
  inputs.forEach((b, i) => {
    box({ ...b, x: IN_X, y: TOP + i * (BOX_H + GAP) });
    links.push({ from: b.key, to: "agent", kind: "in" });
  });

  // The agent and its parts.
  box({
    key: "agent",
    kind: "agent",
    label: def.name || "Untitled agent",
    detail: [
      def.harness === "pi" ? "pi" : null,
      def.model ?? "Default model",
      def.effort,
      `${def.maxTurns} turns`,
    ]
      .filter(Boolean)
      .join(" · "),
    target: "settings",
    x: AGENT_X,
    y: TOP,
  });
  const parts: (Omit<Box, "x" | "y" | "w" | "h"> & { parent?: string })[] = [
    { key: "SKILL.md", kind: "skill", label: "Skill", detail: "SKILL.md", target: "SKILL.md" },
  ];
  for (const path of paths.filter((p) => p.startsWith("subagents/")).sort()) {
    const tools = subagentTools(textOf(path));
    parts.push({
      key: path,
      kind: "subagent",
      label: path.slice("subagents/".length, -".md".length),
      detail: tools === null ? "Every tool" : tools.join(", ") || "No tools",
      target: path,
      dropPath: path,
    });
  }
  for (const path of paths.filter((p) => p.startsWith("skills/")).sort()) {
    parts.push({
      key: path,
      kind: "extraSkill",
      label: path.slice("skills/".length, -".md".length),
      detail: "Extra skill",
      target: path,
    });
  }
  for (const file of def.tools) {
    const tool = toolLibrary.find((t) => t.file === file);
    parts.push({
      key: `tool-${file}`,
      kind: "customTool",
      label: file,
      detail: !tool ? "Not in the library" : (tool.description ?? "Custom tool"),
      target: "tools",
    });
  }
  const subagentNames = paths
    .filter((p) => p.startsWith("subagents/"))
    .map((p) => p.slice("subagents/".length, -".md".length));
  // Under each plugin: the scripts it ticked, then the roles its skills start,
  // each joined to the sub-agent that fills it.
  const fills: Link[] = [];
  for (const use of def.plugins) {
    const plugin = library.find((p) => p.name === use.name);
    const key = `plugin-${use.name}`;
    parts.push({
      key,
      kind: "plugin",
      label: use.name,
      detail: pluginDetail(def, use.name, plugin),
      target: "plugins",
    });
    for (const id of use.tools ?? []) {
      const script = plugin?.contents?.scripts.find((s) => s.id === id);
      parts.push({
        key: `script-${use.name}/${id}`,
        kind: "pluginScript",
        label: id.split("/").pop() ?? id,
        detail: script
          ? `${script.interpreter} · ${script.skill}`
          : plugin?.contents
            ? "Not in the plugin any more"
            : "Script",
        target: "plugins",
        child: true,
        parent: key,
      });
    }
    for (const slot of pluginRoleSlots(plugin, use, subagentNames)) {
      const roleKey = `role-${use.name}/${slot.role.name}`;
      parts.push({
        key: roleKey,
        kind: "role",
        label: slot.role.name,
        detail: slot.filledBy
          ? `Filled by subagents/${slot.filledBy}.md`
          : "No sub-agent fills it yet",
        target: slot.filledBy ? `subagents/${slot.filledBy}.md` : "plugins",
        child: true,
        parent: key,
        ...(slot.filledBy ? {} : { empty: true, role: { role: slot.role, item: slot.item } }),
      });
      if (slot.filledBy) {
        fills.push({ from: roleKey, to: `subagents/${slot.filledBy}.md`, kind: "fills" });
      }
    }
  }
  const extra = def.extraTools.length;
  parts.push({
    key: "tools",
    kind: "tools",
    label: "Tools",
    detail: `${def.permissions === "edit" ? "Read and edit" : "Read-only"}${extra ? ` · ${extra} extra` : ""}`,
    target: "settings",
    chips: draggableTools(def),
  });
  let y = TOP + BOX_H + 24;
  for (const { parent, ...p } of parts) {
    const h = p.chips
      ? BOX_H + 4 + chipRows(p.chips, PART_W) * CHIP_ROW
      : p.role
        ? BOX_H + ROLE_ACTION
        : BOX_H;
    const indent = p.child ? CHILD_INDENT : 0;
    box({ ...p, x: PART_X + indent, y, w: PART_W - indent, h });
    links.push({ from: parent ?? "agent", to: p.key, kind: "part" });
    y += h + 12;
  }
  links.push(...fills);
  const frame = { x: AGENT_X - 20, y: 8, w: BOX_W + 40, h: y - 8 + 8 };

  // What comes out.
  const outputs: Omit<Box, "x" | "y" | "w" | "h">[] = [
    {
      key: "report",
      kind: "report",
      label: "Report",
      detail: def.reportFields.length ? `Starts with ${def.reportFields.join(", ")}` : "Markdown",
      target: "settings",
    },
  ];
  if (def.workspace === "ticket") {
    outputs.push({
      key: "commits",
      kind: "commits",
      label: "Commits",
      detail: "On its own branch, never pushed",
      target: "settings",
    });
  }
  outputs.forEach((b, i) => {
    box({ ...b, x: OUT_X, y: TOP + i * (BOX_H + GAP) });
    links.push({ from: "agent", to: b.key, kind: "out" });
  });

  const bottom = Math.max(frame.y + frame.h, ...boxes.map((b) => b.y + b.h));
  return { boxes, links, frame, width: OUT_X + BOX_W + 2, height: bottom + 8 };
}

/** How a box was used in the last run: `null` for boxes it doesn't apply to. */
export type BoxUse = { calls: number; refused: number };

const BASE_TOOL_NAMES = ["Read", "Grep", "Glob", "Bash", "Edit", "Write", "MultiEdit", "LS"];

/** What the last run used of `box`, from its counts by key. */
export function boxUse(box: Box, run: LastRun): BoxUse | null {
  const sum = (match: (key: string) => boolean): BoxUse =>
    run.uses
      .filter((u) => match(u.key))
      .reduce((a, u) => ({ calls: a.calls + u.calls, refused: a.refused + u.refused }), {
        calls: 0,
        refused: 0,
      });
  switch (box.kind) {
    case "connector": {
      const group = CONNECTOR_GROUPS.find((g) => box.key === `connector-${g.service}`);
      const tools = (group?.reads ?? []).map((r) => `mcp:${connectorTool(r.id)}`);
      return sum((k) => tools.includes(k));
    }
    case "tools":
      return sum((k) => BASE_TOOL_NAMES.some((t) => k === `tool:${t}`));
    case "customTool":
      return sum((k) => k === `file:${box.label}`);
    case "pluginScript":
      return sum((k) => k === `script:${box.key.slice("script-".length)}`);
    case "subagent":
      return sum((k) => k === `subagent:devspace-agent:${box.label}`);
    case "extraSkill":
      return sum((k) => k === `skill:devspace-agent:${box.label}`);
    case "plugin":
      return sum(
        (k) => k.startsWith(`skill:${box.label}:`) || k.startsWith(`subagent:${box.label}:`),
      );
    default:
      return null;
  }
}
