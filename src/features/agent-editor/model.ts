import type {
  AgentConnector,
  ConnectorServiceId,
  ConnectorWhen,
  AgentDef,
  AgentInput,
  PluginInfo,
  PluginUse,
  Project,
  RunRefusals,
  SpottedRole,
  VersionFile,
  PairView,
  TestCase,
} from "@/lib/ipc";

/** The only `agents` glob New agent adds folders to (as the runner checks). */
export const NEW_AGENT_PATTERN = "*/agent.json";

/** Whether New agent can add folders to the project. */
export function canAddAgents(project: Project): boolean {
  return project.errors.length === 0 && project.manifest?.agents === NEW_AGENT_PATTERN;
}

/** Lowercase letters, digits and dashes, starting with a letter or digit. */
export function isSlug(s: string): boolean {
  return /^[a-z0-9][a-z0-9-]*$/.test(s);
}

/** `Release notes` → `release-notes`. */
export function slugify(name: string): string {
  return name
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "");
}

const inline = (value: unknown): string => {
  if (Array.isArray(value)) return `[${value.map(inline).join(", ")}]`;
  if (value && typeof value === "object") {
    const entries = Object.entries(value).map(([k, v]) => `${JSON.stringify(k)}: ${inline(v)}`);
    return `{ ${entries.join(", ")} }`;
  }
  return JSON.stringify(value);
};

/**
 * `agent.json` as DevSpace writes it: the main settings always, the optional
 * ones only when set, one per line with arrays and objects inline (the way
 * the bundled agents are written, so saving one unchanged changes nothing).
 */
export function formatAgentJson(def: AgentDef): string {
  const fields: [string, unknown][] = [["name", def.name]];
  if (def.description) fields.push(["description", def.description]);
  if (def.variantOf) fields.push(["variantOf", def.variantOf]);
  if (def.for && (def.for.clients?.length || def.for.repos?.length)) {
    fields.push([
      "for",
      {
        ...(def.for.clients?.length ? { clients: def.for.clients } : {}),
        ...(def.for.repos?.length ? { repos: def.for.repos } : {}),
      },
    ]);
  }
  fields.push(
    ["workspace", def.workspace ?? "readOnly"],
    ["context", { ticket: def.context?.ticket ?? true, images: def.context?.images ?? true }],
  );
  if (def.inputs?.length) fields.push(["inputs", def.inputs.map(inputJson)]);
  fields.push(["permissions", def.permissions ?? "readOnly"]);
  if (def.extraTools?.length) fields.push(["extraTools", def.extraTools]);
  const connectors = connectorEntries(def.connectors ?? {});
  if (connectors.length) fields.push(["connectors", Object.fromEntries(connectors)]);
  if (def.tools?.length) fields.push(["tools", def.tools]);
  if (def.plugins?.length) {
    fields.push([
      "plugins",
      def.plugins.map((p) => ({
        name: p.name,
        ...(p.only ? { only: p.only } : {}),
        ...(p.tools?.length ? { tools: p.tools } : {}),
      })),
    ]);
  }
  if (def.onlyNamedSubagents) fields.push(["onlyNamedSubagents", true]);
  if (def.harness === "pi") fields.push(["harness", "pi"]);
  if (def.model) fields.push(["model", def.model]);
  if (def.effort) fields.push(["effort", def.effort]);
  if (def.account) fields.push(["account", def.account]);
  fields.push(["maxTurns", def.maxTurns ?? 40]);
  if (def.reportFields?.length) fields.push(["reportFields", def.reportFields]);
  if (def.concurrency?.key) {
    fields.push([
      "concurrency",
      {
        key: def.concurrency.key,
        ...(def.concurrency.whenEmpty ? { whenEmpty: def.concurrency.whenEmpty } : {}),
      },
    ]);
  }
  const lines = fields.map(([k, v]) => `  ${JSON.stringify(k)}: ${inline(v)}`);
  return `{\n${lines.join(",\n")}\n}\n`;
}

/** An input as `agent.json` holds it: only what's set. */
function inputJson(i: AgentInput): Record<string, unknown> {
  const out: Record<string, unknown> = { name: i.name, label: i.label, kind: i.kind };
  if (i.description) out.description = i.description;
  if (i.kind === "choice" && i.options?.length) out.options = i.options;
  if (i.required) out.required = true;
  if (i.default && i.kind !== "file") out.default = i.default;
  return out;
}

const RESERVED_INPUTS = ["client", "target", "dry_run"];

/** What's wrong with the inputs, if anything (as the runner checks them). */
export function checkInputs(inputs: AgentInput[]): string | null {
  const seen = new Set<string>();
  for (const i of inputs) {
    if (!/^[a-z][a-z0-9_]{0,39}$/.test(i.name)) {
      return `Input "${i.name}": name it with lowercase letters, digits and _.`;
    }
    if (RESERVED_INPUTS.includes(i.name)) return `Input "${i.name}": that name is taken.`;
    if (seen.has(i.name)) return `Input "${i.name}" is listed twice.`;
    seen.add(i.name);
    if (!i.label.trim()) return `Input "${i.name}" needs a label.`;
    if (i.kind === "choice" && !i.options?.length) {
      return `Input "${i.name}": a choice needs options.`;
    }
    if (i.kind === "choice" && i.default && !i.options?.includes(i.default)) {
      return `Input "${i.name}": its default isn't one of its options.`;
    }
  }
  return null;
}

/** `Release notes` → `release_notes`, for an input's name. */
export function inputName(label: string): string {
  return label
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "_")
    .replace(/^[^a-z]+|_+$/g, "");
}

export function sameConnectors(a: AgentDef, b: AgentDef): boolean {
  return (
    JSON.stringify(connectorEntries(a.connectors ?? {})) ===
    JSON.stringify(connectorEntries(b.connectors ?? {}))
  );
}

export function sameInputs(a: AgentDef, b: AgentDef): boolean {
  return (
    JSON.stringify((a.inputs ?? []).map(inputJson)) ===
    JSON.stringify((b.inputs ?? []).map(inputJson))
  );
}

export function sameTools(a: AgentDef, b: AgentDef): boolean {
  return JSON.stringify(a.tools ?? []) === JSON.stringify(b.tools ?? []);
}

export function samePlugins(a: AgentDef, b: AgentDef): boolean {
  return JSON.stringify(a.plugins ?? []) === JSON.stringify(b.plugins ?? []);
}

export function sameDef(a: AgentDef, b: AgentDef): boolean {
  return formatAgentJson(a) === formatAgentJson(b);
}

/** The connectors' reads, by service, in the order `agent.json` lists them. */
export const CONNECTOR_GROUPS: {
  id: ConnectorServiceId;
  service: string;
  hint: string;
  reads: { id: AgentConnector; label: string }[];
}[] = [
  {
    id: "jira",
    service: "Jira",
    hint: "With the client's Jira login.",
    reads: [
      { id: "jiraIssue", label: "Issues" },
      { id: "jiraSearch", label: "Search" },
      { id: "jiraAttachment", label: "Attachments" },
    ],
  },
  {
    id: "github",
    service: "GitHub",
    hint: "With your gh login, inside the client's repository (REPO_DIR).",
    reads: [
      { id: "githubPr", label: "Pull requests" },
      { id: "githubIssue", label: "Issues" },
      { id: "githubFile", label: "Files" },
      { id: "githubSearch", label: "Code search" },
    ],
  },
  {
    id: "figma",
    service: "Figma",
    hint: "With the client's FIGMA_TOKEN.",
    reads: [
      { id: "figmaFile", label: "Files" },
      { id: "figmaNode", label: "Frames" },
      { id: "figmaImage", label: "Frame images" },
    ],
  },
  {
    id: "confluence",
    service: "Confluence",
    hint: "With the client's Atlassian login.",
    reads: [
      { id: "confluencePage", label: "Pages" },
      { id: "confluenceSearch", label: "Search" },
    ],
  },
  {
    id: "slack",
    service: "Slack",
    hint: "With the client's SLACK_TOKEN (read scopes only).",
    reads: [
      { id: "slackThread", label: "Threads" },
      { id: "slackChannel", label: "Channels" },
    ],
  },
  {
    id: "database",
    service: "Database",
    hint: "With the client's DATABASE_URL (a read-only user).",
    reads: [
      { id: "dbSchema", label: "Schema" },
      { id: "dbQuery", label: "Queries" },
    ],
  },
  {
    id: "sigrid",
    service: "Sigrid",
    hint: "With your SIGRID_TOKEN, for the repo's SIGRID_SYSTEM. Skipped for repos without one.",
    reads: [
      { id: "sigridRatings", label: "Ratings" },
      { id: "sigridChanges", label: "Changed code" },
      { id: "sigridSecurity", label: "Security findings" },
      { id: "sigridReliability", label: "Reliability findings" },
      { id: "sigridDependencies", label: "Vulnerable dependencies" },
      { id: "sigridRefactoring", label: "Refactoring candidates" },
    ],
  },
  {
    id: "google",
    service: "Google",
    hint: "With your read-only Google login, only the Sheets and Docs the ticket links or the client lists (GOOGLE_FILES).",
    reads: [
      { id: "googleSheet", label: "Sheets" },
      { id: "googleDoc", label: "Docs" },
    ],
  },
];

const CONNECTOR_ORDER = CONNECTOR_GROUPS.flatMap((g) => g.reads.map((r) => r.id));

export type ConnectorUses = Partial<Record<AgentConnector, ConnectorWhen>>;

/** Reads that can be fetched before the run, from what the ticket links. */
export const CAN_BE_BEFORE: AgentConnector[] = [
  "jiraIssue",
  "jiraAttachment",
  "githubPr",
  "figmaNode",
  "figmaImage",
  "confluencePage",
  "slackThread",
  "sigridRatings",
  "sigridSecurity",
  "sigridReliability",
  "sigridDependencies",
  "googleSheet",
  "googleDoc",
];

/** Before reads that come from the repo, not the ticket, so they need no ticket. */
export const BEFORE_WITHOUT_TICKET: AgentConnector[] = [
  "sigridRatings",
  "sigridSecurity",
  "sigridReliability",
  "sigridDependencies",
];

/** The reads an agent uses, in the canonical order. */
export function connectorEntries(uses: ConnectorUses): [AgentConnector, ConnectorWhen][] {
  return CONNECTOR_ORDER.flatMap((id) => {
    const when = uses[id];
    return when ? [[id, when] as [AgentConnector, ConnectorWhen]] : [];
  });
}

/** `uses` with `id` off (`null`), Before or During. */
export function setConnector(
  uses: ConnectorUses,
  id: AgentConnector,
  when: ConnectorWhen | null,
): ConnectorUses {
  const next: ConnectorUses = { ...uses };
  if (when) next[id] = when;
  else delete next[id];
  return Object.fromEntries(connectorEntries(next));
}

/** The reads the agent calls during the run. */
export function duringReads(uses: ConnectorUses): AgentConnector[] {
  return connectorEntries(uses)
    .filter(([, w]) => w === "during")
    .map(([id]) => id);
}

/** Every skill, sub-agent and command a downloaded plugin offers, by id. */
export function pluginItemIds(plugin: PluginInfo): string[] {
  const c = plugin.contents;
  return c ? [...c.skills, ...c.agents, ...c.commands].map((i) => i.id) : [];
}

/** `plugins` with `name` used (the whole plugin) or not. */
export function withPlugin(plugins: PluginUse[], name: string, on: boolean): PluginUse[] {
  const rest = plugins.filter((p) => p.name !== name);
  return on ? [...rest, { name }] : rest;
}

/** A plugin's use with its ticked scripts kept, when it has any. */
const withScripts = (use: PluginUse, rest: Omit<PluginUse, "tools">): PluginUse =>
  use.tools?.length ? { ...rest, tools: use.tools } : rest;

/** `plugins` with the whole of `name` used, or only what's ticked (nothing yet). */
export function setPluginEverything(
  plugins: PluginUse[],
  name: string,
  everything: boolean,
): PluginUse[] {
  return plugins.map((p) =>
    p.name !== name
      ? p
      : withScripts(p, everything ? { name: p.name } : { name: p.name, only: [] }),
  );
}

/** `plugins` with one of `plugin`'s scripts ticked or not, in the plugin's order. */
export function togglePluginScript(
  plugins: PluginUse[],
  plugin: PluginInfo,
  id: string,
  on: boolean,
): PluginUse[] {
  return plugins.map((p) => {
    if (p.name !== plugin.name) return p;
    const now = new Set(p.tools ?? []);
    if (on) now.add(id);
    else now.delete(id);
    const order = (plugin.contents?.scripts ?? []).map((s) => s.id);
    const tools = [
      ...order.filter((i) => now.has(i)),
      ...[...now].filter((i) => !order.includes(i)),
    ];
    const rest: PluginUse = p.only ? { name: p.name, only: p.only } : { name: p.name };
    return tools.length ? { ...rest, tools } : rest;
  });
}

/** `plugins` with one item of `name` ticked or not, in the plugin's order. */
export function togglePluginItem(
  plugins: PluginUse[],
  plugin: PluginInfo,
  id: string,
  on: boolean,
): PluginUse[] {
  return plugins.map((p) => {
    if (p.name !== plugin.name) return p;
    const all = pluginItemIds(plugin);
    const now = new Set(p.only ?? all);
    if (on) now.add(id);
    else now.delete(id);
    return withScripts(p, { name: p.name, only: all.filter((i) => now.has(i)) });
  });
}

/** Problems with the form, by field. */
export function checkDef(def: AgentDef): Record<string, string> {
  const errors: Record<string, string> = {};
  if (!def.name.trim()) errors.name = "Give it a name.";
  const inputs = checkInputs(def.inputs ?? []);
  if (inputs) errors.inputs = inputs;
  const turns = def.maxTurns ?? 40;
  if (!Number.isInteger(turns) || turns < 1 || turns > 500) {
    errors.maxTurns = "A whole number from 1 to 500.";
  }
  return errors;
}

export function subagentTemplate(name: string): string {
  return `---
name: ${name}
description: What this sub-agent does, so the agent knows when to hand work to it.
tools: Read, Grep, Glob
---

You are a sub-agent of a larger agent. …
`;
}

/**
 * A named sub-agent for a role a plugin skill starts, e.g. the security-audit
 * skill's `research` agent: named after the role, described as the skill
 * describes it, with every tool the agent has until `tools:` narrows it.
 */
export function roleSubagentTemplate(role: SpottedRole, skill: string): string {
  const description = (
    role.description ?? `The ${role.name} agent the ${skill} skill hands work to.`
  ).replace(/\s+/g, " ");
  return `---
name: ${roleFileName(role.name)}
description: ${description}
---

You are the \`${role.name}\` agent the ${skill} skill hands work to. Do the task the agent gives you, within what it asks, and return what it asks for.
`;
}

/** A sub-agent's file name for a role: lowercase, `-` between words. */
export function roleFileName(role: string): string {
  return role
    .replace(/^.*:/, "")
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "");
}

/**
 * The roles the ticked items of the agent's plugins start that nothing
 * defines yet: neither Claude Code nor the plugin, nor one of the agent's own
 * sub-agents (`subagents`, by file name). Each once, with the skill naming it.
 */
export function rolesToName(
  plugins: PluginInfo[],
  uses: PluginUse[],
  subagents: string[],
): { role: SpottedRole; item: string; defined: boolean }[] {
  const out: { role: SpottedRole; item: string; defined: boolean }[] = [];
  for (const use of uses) {
    const c = plugins.find((p) => p.name === use.name)?.contents;
    if (!c) continue;
    for (const item of [...c.skills, ...c.agents, ...c.commands]) {
      if (use.only && !use.only.includes(item.id)) continue;
      for (const role of item.roles) {
        if (role.kind !== "unnamed") continue;
        const file = roleFileName(role.name);
        if (!file || out.some((r) => roleFileName(r.role.name) === file)) continue;
        out.push({ role, item: item.name, defined: subagents.includes(file) });
      }
    }
  }
  return out;
}

/** The languages a custom tool may be written in, by extension. */
export const TOOL_EXTENSIONS = ["sh", "bash", "zsh", "js", "mjs", "cjs", "py", "rb", "pl"];

/** A connector's page is in Settings › Connectors: logins and test reads are the user's, not an agent's. */
export { connectorPath } from "@/features/settings/connectors/paths";

export const toolPath = (projectId: string, file: string) =>
  `/agents/${encodeURIComponent(projectId)}/tools/${encodeURIComponent(file)}`;

/** `tools` with `file` ticked or not, kept in name order. */
export function toggleTool(tools: string[], file: string, on: boolean): string[] {
  const next = new Set(tools);
  if (on) next.add(file);
  else next.delete(file);
  return [...next].sort();
}

/** `routes` → `routes.sh`; `null` when it isn't a tool's file name. */
export function toolFile(name: string): string | null {
  const file = name.includes(".") ? name : `${name}.sh`;
  const dot = file.lastIndexOf(".");
  const stem = file.slice(0, dot);
  return isSlug(stem) && TOOL_EXTENSIONS.includes(file.slice(dot + 1)) ? file : null;
}

const SHEBANGS: Record<string, string> = {
  js: "#!/usr/bin/env node",
  mjs: "#!/usr/bin/env node",
  cjs: "#!/usr/bin/env node",
  py: "#!/usr/bin/env python3",
  rb: "#!/usr/bin/env ruby",
  pl: "#!/usr/bin/env perl",
  bash: "#!/bin/bash",
  zsh: "#!/bin/zsh",
};

export function toolTemplate(file: string): string {
  const ext = file.slice(file.lastIndexOf(".") + 1);
  const shebang = SHEBANGS[ext] ?? "#!/bin/sh";
  const c = ["js", "mjs", "cjs"].includes(ext) ? "//" : "#";
  const body =
    c === "//"
      ? 'console.log("…");'
      : ext === "py"
        ? 'print("…")'
        : ext === "rb"
          ? 'puts "…"'
          : ext === "pl"
            ? 'print "…\\n";'
            : 'set -eu\necho "…"';
  return `${shebang}
${c} description: What this tool does, so the agent knows when to use it.
${c} usage: <argument>
${c} It runs in the agent's sandbox: it can read the worktree, not secrets.

${body}
`;
}

export function skillTemplate(name: string): string {
  return `---
name: ${name}
description: When the agent should use this skill.
---

# ${name}

…
`;
}

type Op = { kind: " " | "-" | "+"; line: string; a: number; b: number };

/** Line-by-line edit script; whole-file replacement past ~4M comparisons. */
function diffLines(a: string[], b: string[]): Op[] {
  const n = a.length;
  const m = b.length;
  if (n * m > 4_000_000) {
    return [
      ...a.map((line, i) => ({ kind: "-" as const, line, a: i, b: 0 })),
      ...b.map((line, j) => ({ kind: "+" as const, line, a: n, b: j })),
    ];
  }
  // lcs[i][j]: the longest common subsequence of a[i..] and b[j..].
  const lcs = Array.from({ length: n + 1 }, () => new Uint32Array(m + 1));
  for (let i = n - 1; i >= 0; i--) {
    for (let j = m - 1; j >= 0; j--) {
      lcs[i][j] = a[i] === b[j] ? lcs[i + 1][j + 1] + 1 : Math.max(lcs[i + 1][j], lcs[i][j + 1]);
    }
  }
  const ops: Op[] = [];
  let i = 0;
  let j = 0;
  while (i < n || j < m) {
    if (i < n && j < m && a[i] === b[j]) {
      ops.push({ kind: " ", line: a[i], a: i++, b: j++ });
    } else if (i < n && (j === m || lcs[i + 1][j] >= lcs[i][j + 1])) {
      // Removed lines before added ones, as git shows them.
      ops.push({ kind: "-", line: a[i], a: i++, b: j });
    } else {
      ops.push({ kind: "+", line: b[j], a: i, b: j++ });
    }
  }
  return ops;
}

const splitLines = (text: string | null) =>
  text === null || text === "" ? [] : text.replace(/\n$/, "").split("\n");

/**
 * A unified diff of one file, with three lines of context, in the shape
 * `DiffView` colours. `null` is a file that doesn't exist on that side.
 */
export function unifiedDiff(path: string, before: string | null, after: string | null): string {
  const ops = diffLines(splitLines(before), splitLines(after));
  const out = [
    `diff --git a/${path} b/${path}`,
    `--- ${before === null ? "/dev/null" : `a/${path}`}`,
    `+++ ${after === null ? "/dev/null" : `b/${path}`}`,
  ];
  const changed = ops.map((o, k) => (o.kind !== " " ? k : -1)).filter((k) => k >= 0);
  let k = 0;
  while (k < changed.length) {
    const start = Math.max(0, changed[k] - 3);
    let end = Math.min(ops.length, changed[k] + 4);
    while (k + 1 < changed.length && changed[k + 1] - 3 <= end) {
      k++;
      end = Math.min(ops.length, changed[k] + 4);
    }
    const hunk = ops.slice(start, end);
    const aLen = hunk.filter((o) => o.kind !== "+").length;
    const bLen = hunk.filter((o) => o.kind !== "-").length;
    const aStart = aLen ? hunk[0].a + 1 : hunk[0].a;
    const bStart = bLen ? hunk[0].b + 1 : hunk[0].b;
    out.push(`@@ -${aStart},${aLen} +${bStart},${bLen} @@`);
    for (const o of hunk) out.push(`${o.kind}${o.line}`);
    k++;
  }
  return out.join("\n");
}

export const pluginPath = (projectId: string, name: string) =>
  `/agents/${encodeURIComponent(projectId)}/plugins/${encodeURIComponent(name)}`;

export const shortCommit = (commit: string) => commit.slice(0, 7);

export const plural = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;

/**
 * The sub-agent roles a plugin's items start that it doesn't define itself
 * and Claude Code doesn't have: ones for the agent to fill. Each once.
 */
export function pluginRoles(plugin: PluginInfo): SpottedRole[] {
  const c = plugin.contents;
  if (!c) return [];
  const out: SpottedRole[] = [];
  for (const item of [...c.skills, ...c.agents, ...c.commands]) {
    for (const role of item.roles) {
      const file = roleFileName(role.name);
      if (role.kind !== "unnamed" || !file) continue;
      if (!out.some((r) => roleFileName(r.name) === file)) out.push(role);
    }
  }
  return out;
}

/** "1 skill · 2 scripts · 2 roles": tests aren't counted as scripts. */
export function pluginCounts(plugin: PluginInfo): string {
  const c = plugin.contents;
  if (!c) return "";
  const scripts = c.scripts.filter((s) => !s.test).length;
  const roles = pluginRoles(plugin).length;
  return [
    c.skills.length && plural(c.skills.length, "skill", "skills"),
    c.agents.length && plural(c.agents.length, "sub-agent", "sub-agents"),
    c.commands.length && plural(c.commands.length, "command", "commands"),
    scripts && plural(scripts, "script", "scripts"),
    roles && plural(roles, "role", "roles"),
  ]
    .filter(Boolean)
    .join(" · ");
}

/**
 * Each role the agent's plugins start, with the agent's sub-agent that fills
 * it (by file name), or `null` when none does yet.
 */
export function pluginRoleSlots(
  plugin: PluginInfo | undefined,
  use: PluginUse,
  subagents: string[],
): { role: SpottedRole; item: string; filledBy: string | null }[] {
  const c = plugin?.contents;
  if (!c) return [];
  const out: { role: SpottedRole; item: string; filledBy: string | null }[] = [];
  for (const item of [...c.skills, ...c.agents, ...c.commands]) {
    if (use.only && !use.only.includes(item.id)) continue;
    for (const role of item.roles) {
      const file = roleFileName(role.name);
      if (role.kind !== "unnamed" || !file) continue;
      if (out.some((r) => roleFileName(r.role.name) === file)) continue;
      out.push({ role, item: item.name, filledBy: subagents.includes(file) ? file : null });
    }
  }
  return out;
}

/** The agent's own files, which a version can put back. */
export const OWN_FILE = (path: string) =>
  path === "agent.json" ||
  path === "SKILL.md" ||
  path.startsWith("subagents/") ||
  path.startsWith("skills/");

/** A unified diff of two versions' files, every file that differs. */
export function versionsDiff(before: VersionFile[], after: VersionFile[]): string {
  const paths = [...new Set([...before, ...after].map((f) => f.path))].sort();
  const text = (files: VersionFile[], p: string) => files.find((f) => f.path === p)?.text ?? null;
  return paths
    .filter((p) => text(before, p) !== text(after, p))
    .map((p) => unifiedDiff(p, text(before, p), text(after, p)))
    .join("\n");
}

/**
 * An `agent.json` read as text (a version's, say) as the full settings the
 * form works with: what it leaves out takes the runner's defaults, and the
 * old list form of `connectors` reads as During.
 */
export function defFromJson(text: string): AgentDef {
  const j = JSON.parse(text) as Partial<AgentDef> & { connectors?: unknown };
  const connectors: ConnectorUses = Array.isArray(j.connectors)
    ? Object.fromEntries((j.connectors as AgentConnector[]).map((c) => [c, "during"]))
    : ((j.connectors as ConnectorUses | undefined) ?? {});
  return {
    name: j.name ?? "",
    description: j.description ?? null,
    ...(j.variantOf ? { variantOf: j.variantOf } : {}),
    workspace: j.workspace ?? "readOnly",
    context: { ticket: j.context?.ticket ?? true, images: j.context?.images ?? true },
    inputs: j.inputs ?? [],
    permissions: j.permissions ?? "readOnly",
    extraTools: j.extraTools ?? [],
    connectors,
    tools: j.tools ?? [],
    plugins: j.plugins ?? [],
    ...(j.onlyNamedSubagents ? { onlyNamedSubagents: true } : {}),
    ...(j.harness === "pi" ? { harness: "pi" as const } : {}),
    model: j.model ?? null,
    effort: j.effort ?? null,
    maxTurns: j.maxTurns ?? 40,
    account: j.account ?? null,
    reportFields: j.reportFields ?? [],
  };
}

/** The next free test id: `t1`, `t2`… */
export function nextTestId(tests: TestCase[]): string {
  let n = tests.length + 1;
  while (tests.some((t) => t.id === `t${n}`)) n += 1;
  return `t${n}`;
}

/** A comparison's results, agent by agent. */
export type AgentResult = {
  agentId: string;
  total: number;
  finished: number;
  failed: number;
  waiting: number;
  rated: number;
  averageRating: number | null;
  fieldsMatched: number;
  fieldsChecked: number;
  cost: number;
  averageCost: number | null;
  averageSeconds: number | null;
  refusals: number;
};

const DONE = ["succeeded", "failed", "cancelled", "lost"];

export function agentResults(pairs: PairView[]): AgentResult[] {
  const ids = [...new Set(pairs.map((p) => p.agentId))];
  return ids.map((agentId) => {
    const own = pairs.filter((p) => p.agentId === agentId);
    const done = own.filter((p) => DONE.includes(p.status));
    const ratings = own.map((p) => p.rating).filter((r): r is number => r != null);
    const costs = own.map((p) => p.costUsd).filter((c): c is number => c != null);
    const seconds = own
      .filter((p) => p.startedAt && p.endedAt)
      .map((p) => (Date.parse(p.endedAt!) - Date.parse(p.startedAt!)) / 1000);
    const avg = (xs: number[]) => (xs.length ? xs.reduce((a, b) => a + b, 0) / xs.length : null);
    return {
      agentId,
      total: own.length,
      finished: done.filter((p) => p.status === "succeeded").length,
      failed: done.filter((p) => p.status !== "succeeded").length,
      waiting: own.length - done.length,
      rated: ratings.length,
      averageRating: avg(ratings),
      fieldsMatched: own.reduce((n, p) => n + p.fields.filter((f) => f.matches).length, 0),
      fieldsChecked: own.reduce((n, p) => n + p.fields.length, 0),
      cost: costs.reduce((a, b) => a + b, 0),
      averageCost: avg(costs),
      averageSeconds: avg(seconds),
      refusals: own.reduce((n, p) => n + p.refusals, 0),
    };
  });
}

/** A stable shuffle for blind review: the same order every time for a test. */
export function blindOrder<T extends { agentId: string }>(seed: string, items: T[]): T[] {
  const hash = (s: string) => {
    let h = 2166136261;
    for (let i = 0; i < s.length; i++) h = Math.imul(h ^ s.charCodeAt(i), 16777619);
    return h >>> 0;
  };
  return [...items].sort((a, b) => hash(seed + a.agentId) - hash(seed + b.agentId));
}

export const evaluationPath = (projectId: string, id: string) =>
  `/agents/${encodeURIComponent(projectId)}/evaluations/${encodeURIComponent(id)}`;

/** How many calls a run had refused, counting each time a command was tried. */
export function refusedCount(refusals: RunRefusals | null | undefined): number {
  return (refusals?.refused ?? []).reduce((n, r) => n + r.count, 0);
}
