import { describe, expect, it } from "vitest";
import { makeAgentFiles, makeCustomTool, makePlugin } from "@/test/fixtures";
import {
  boxUse,
  canvasLayout,
  chipRows,
  draggableTools,
  subagentTools,
  withSubagentTool,
} from "./canvas";

const def = makeAgentFiles().def!;

describe("canvas layout", () => {
  it("draws Bug triage: the ticket in, the agent and its parts, the report out", () => {
    const layout = canvasLayout(def, ["SKILL.md"], () => "", []);
    const keys = layout.boxes.map((b) => b.key);
    expect(keys).toEqual([
      "ticket",
      "images",
      "inputs-none",
      "repo",
      "agent",
      "SKILL.md",
      "tools",
      "report",
    ]);
    // With no inputs, a dashed place for them still shows, so they're easy to find.
    expect(layout.boxes.find((b) => b.key === "inputs-none")).toMatchObject({
      empty: true,
      target: "inputs",
    });
    const report = layout.boxes.find((b) => b.key === "report")!;
    expect(report.detail).toBe("Starts with size, cause");
    // The guardrails frame holds the agent and every part.
    const inside = layout.boxes.filter((b) => ["agent", "SKILL.md", "tools"].includes(b.key));
    for (const b of inside) {
      expect(b.x).toBeGreaterThanOrEqual(layout.frame.x);
      expect(b.y + b.h).toBeLessThanOrEqual(layout.frame.y + layout.frame.h);
    }
    for (const b of layout.boxes.filter((b) => ["ticket", "report"].includes(b.key))) {
      expect(b.x + b.w <= layout.frame.x || b.x >= layout.frame.x + layout.frame.w).toBe(true);
    }
  });

  it("shows connectors, sub-agents, extra skills, plugins and commits", () => {
    const layout = canvasLayout(
      {
        ...def,
        workspace: "ticket",
        permissions: "edit",
        connectors: { jiraIssue: "before", figmaImage: "during", figmaNode: "during" },
        plugins: [{ name: "kit", only: ["skills/tdd"] }, { name: "gone" }],
        tools: ["routes.sh", "gone.sh"],
        inputs: [{ name: "notes", label: "Notes", kind: "longText", required: true }],
      },
      ["SKILL.md", "subagents/checker.md", "skills/house-style.md"],
      (p) => (p === "subagents/checker.md" ? "---\nname: checker\ntools: Read, Grep\n---\n" : ""),
      [makePlugin()],
      [makeCustomTool()],
    );
    const detail = (key: string) => layout.boxes.find((b) => b.key === key)?.detail;
    expect(detail("connector-Jira")).toBe("Issues (before)");
    expect(detail("input-notes")).toBe("Notes, required · from you");
    expect(detail("connector-Figma")).toBe("Frames · Frame images");
    expect(detail("subagents/checker.md")).toBe("Read, Grep");
    expect(detail("skills/house-style.md")).toBe("Extra skill");
    expect(detail("tool-routes.sh")).toBe("Lists the routes the app defines.");
    expect(detail("tool-gone.sh")).toBe("Not in the library");
    expect(detail("plugin-kit")).toBe("1 of 3");
    expect(detail("plugin-gone")).toBe("Not in the library");
    expect(detail("commits")).toBe("On its own branch, never pushed");
    expect(layout.boxes.find((b) => b.key === "subagents/checker.md")?.dropPath).toBe(
      "subagents/checker.md",
    );
    expect(layout.links).toContainEqual({ from: "connector-Jira", to: "agent", kind: "in" });
  });
});

describe("a plugin's scripts and roles", () => {
  const plugin = makePlugin({
    name: "security-audit-skill",
    contents: {
      ...makePlugin().contents!,
      skills: [
        {
          id: "skills/tdd",
          name: "tdd",
          description: null,
          warnings: [],
          roles: [
            { name: "research", description: "Explores the source", kind: "unnamed" },
            { name: "general", description: null, kind: "unnamed" },
            { name: "Explore", description: null, kind: "builtIn" },
          ],
        },
      ],
    },
  });

  it("draws ticked scripts as tools under the plugin, and joins each role to its sub-agent", () => {
    const layout = canvasLayout(
      {
        ...def,
        plugins: [{ name: "security-audit-skill", tools: ["skills/tdd/check.cjs"] }],
      },
      ["SKILL.md", "subagents/research.md"],
      () => "",
      [plugin],
    );
    const box = (key: string) => layout.boxes.find((b) => b.key === key);
    const pluginBox = box("plugin-security-audit-skill")!;
    const script = box("script-security-audit-skill/skills/tdd/check.cjs")!;
    expect(script).toMatchObject({ kind: "pluginScript", label: "check.cjs", child: true });
    expect(script.detail).toBe("node · tdd");
    expect(script.x).toBeGreaterThan(pluginBox.x);
    expect(script.y).toBeGreaterThan(pluginBox.y);
    expect(layout.links).toContainEqual({
      from: "plugin-security-audit-skill",
      to: "script-security-audit-skill/skills/tdd/check.cjs",
      kind: "part",
    });

    // research is filled by the agent's own sub-agent; general isn't yet;
    // Claude Code's Explore isn't a slot.
    const research = box("role-security-audit-skill/research")!;
    expect(research.detail).toBe("Filled by subagents/research.md");
    expect(research.target).toBe("subagents/research.md");
    expect(research.empty).toBeUndefined();
    expect(layout.links).toContainEqual({
      from: "role-security-audit-skill/research",
      to: "subagents/research.md",
      kind: "fills",
    });
    const general = box("role-security-audit-skill/general")!;
    expect(general).toMatchObject({ empty: true, detail: "No sub-agent fills it yet" });
    expect(general.role).toEqual({
      role: { name: "general", description: null, kind: "unnamed" },
      item: "tdd",
    });
    expect(general.h).toBeGreaterThan(research.h);
    expect(box("role-security-audit-skill/Explore")).toBeUndefined();
    // Still inside the guardrails.
    for (const b of [script, research, general]) {
      expect(b.y + b.h).toBeLessThanOrEqual(layout.frame.y + layout.frame.h);
    }

    const use = boxUse(script, {
      sessionId: "s",
      runId: null,
      startedAt: null,
      finished: true,
      isError: false,
      costUsd: null,
      turns: null,
      uses: [{ key: "script:security-audit-skill/skills/tdd/check.cjs", calls: 2, refused: 0 }],
    });
    expect(use).toEqual({ calls: 2, refused: 0 });
  });

  it("flags a ticked script the plugin no longer has", () => {
    const layout = canvasLayout(
      { ...def, plugins: [{ name: "security-audit-skill", tools: ["skills/tdd/gone.cjs"] }] },
      ["SKILL.md"],
      () => "",
      [plugin],
    );
    expect(
      layout.boxes.find((b) => b.key === "script-security-audit-skill/skills/tdd/gone.cjs")?.detail,
    ).toBe("Not in the plugin any more");
  });
});

describe("the Tools box", () => {
  it("grows to fit its chips, so they never spill onto other boxes", () => {
    expect(chipRows(["Read", "Grep", "Glob", "Bash"], 192)).toBe(2);
    expect(chipRows([], 192)).toBe(0);
    const many = draggableTools({
      ...def,
      connectors: { jiraIssue: "during", jiraAttachment: "during", githubPr: "during" },
    });
    expect(chipRows(many, 192)).toBeGreaterThanOrEqual(3);
    const small = canvasLayout(def, [], () => "", []).boxes.find((b) => b.key === "tools")!;
    const big = canvasLayout(
      { ...def, connectors: { jiraIssue: "during", jiraAttachment: "during", githubPr: "during" } },
      [],
      () => "",
      [],
    ).boxes.find((b) => b.key === "tools")!;
    expect(big.h).toBeGreaterThan(small.h);
  });
});

describe("sub-agents' tools", () => {
  it("reads and adds tools in the front matter", () => {
    const text = "---\nname: checker\ntools: Read, Grep\n---\n\nCheck.\n";
    expect(subagentTools(text)).toEqual(["Read", "Grep"]);
    expect(withSubagentTool(text, "Glob")).toBe(
      "---\nname: checker\ntools: Read, Grep, Glob\n---\n\nCheck.\n",
    );
    expect(withSubagentTool(text, "Read")).toBeNull();
    // No tools line: it already has every tool.
    expect(subagentTools("---\nname: x\n---\n")).toBeNull();
    expect(withSubagentTool("---\nname: x\n---\n", "Read")).toBeNull();
  });

  it("offers the agent's own tools and connector reads to drag", () => {
    expect(
      draggableTools({ ...def, connectors: { githubPr: "during", jiraIssue: "before" } }),
    ).toEqual(["Read", "Grep", "Glob", "Bash", "mcp__devspace__github_pr"]);
    expect(draggableTools({ ...def, permissions: "edit" })).toContain("Edit");
  });
});

describe("the last run on the canvas", () => {
  it("counts each box's use, and leaves boxes it can't apply to alone", () => {
    const layout = canvasLayout(
      {
        ...def,
        connectors: { jiraIssue: "during", jiraSearch: "during" },
        tools: ["routes.sh"],
        plugins: [{ name: "pstack" }],
      },
      ["SKILL.md", "subagents/checker.md", "skills/style.md"],
      () => "",
      [],
      [],
    );
    const run = {
      sessionId: "bug-triage/out/logs/x.jsonl",
      runId: "r1",
      startedAt: null,
      finished: true,
      isError: false,
      costUsd: 0.48,
      turns: 18,
      uses: [
        { key: "tool:Read", calls: 7, refused: 0 },
        { key: "tool:Bash", calls: 3, refused: 1 },
        { key: "mcp:jira_issue", calls: 2, refused: 0 },
        { key: "file:routes.sh", calls: 1, refused: 0 },
        { key: "skill:pstack:interrogate", calls: 1, refused: 0 },
        { key: "subagent:pstack:poteto-agent", calls: 1, refused: 0 },
        { key: "subagent:devspace-agent:checker", calls: 2, refused: 0 },
      ],
    };
    const use = (key: string) =>
      boxUse(
        layout.boxes.find((b) => b.key === key)!,
        run,
      );
    expect(use("tools")).toEqual({ calls: 10, refused: 1 });
    expect(use("connector-Jira")).toEqual({ calls: 2, refused: 0 });
    expect(use("tool-routes.sh")).toEqual({ calls: 1, refused: 0 });
    expect(use("plugin-pstack")).toEqual({ calls: 2, refused: 0 });
    expect(use("subagents/checker.md")).toEqual({ calls: 2, refused: 0 });
    expect(use("skills/style.md")).toEqual({ calls: 0, refused: 0 });
    expect(use("ticket")).toBeNull();
    expect(use("SKILL.md")).toBeNull();
  });
});
