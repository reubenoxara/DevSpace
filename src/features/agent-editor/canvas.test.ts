import { describe, expect, it } from "vitest";
import { makeAgentFiles, makeCustomTool, makePlugin } from "@/test/fixtures";
import { canvasLayout, chipRows, draggableTools, subagentTools, withSubagentTool } from "./canvas";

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
