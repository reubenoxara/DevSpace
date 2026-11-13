// Paths and parsing for a plugin's skill, sub-agent and command pages.

import { pluginPath } from "@/features/agent-editor/model";

/** A skill's, sub-agent's or command's page, from its id (`skills/tdd`). */
export const pluginItemPath = (projectId: string, name: string, id: string) =>
  `${pluginPath(projectId, name)}/${id.split("/").map(encodeURIComponent).join("/")}`;

/** Front matter's `key: value` lines, and the text after it. */
export function splitFrontMatter(text: string): { fields: [string, string][]; body: string } {
  const match = /^---\r?\n([\s\S]*?)\r?\n---\r?\n?/.exec(text);
  if (!match) return { fields: [], body: text };
  const fields: [string, string][] = [];
  for (const line of match[1]!.split(/\r?\n/)) {
    const kv = /^([A-Za-z][\w-]*):\s*(.*)$/.exec(line);
    if (kv) fields.push([kv[1]!, kv[2]!.replace(/^["']|["']$/g, "")]);
    else if (fields.length && /^\s+\S/.test(line)) {
      // A folded value carries on the line before.
      const last = fields[fields.length - 1]!;
      last[1] = `${last[1]} ${line.trim()}`.trim();
    }
  }
  return { fields, body: text.slice(match[0].length) };
}
