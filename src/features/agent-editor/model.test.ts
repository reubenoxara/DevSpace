import { describe, expect, it } from "vitest";
import { makeAgentFiles } from "@/test/fixtures";
import { makePlugin } from "@/test/fixtures";
import {
  checkDef,
  checkInputs,
  formatAgentJson,
  inputName,
  pluginCounts,
  setPluginEverything,
  togglePluginItem,
  togglePluginScript,
  slugify,
  setConnector,
  toolFile,
  toolTemplate,
  unifiedDiff,
} from "./model";
import bugTriage from "../../../agents/bug-triage/agent.json?raw";
import securityAuditor from "../../../agents/security-auditor/agent.json?raw";

describe("agent.json", () => {
  it("writes the bundled Bug triage back exactly as it is", () => {
    expect(formatAgentJson(JSON.parse(bugTriage))).toBe(bugTriage);
    expect(formatAgentJson(makeAgentFiles().def!)).toBe(makeAgentFiles().files[0].text);
  });

  it("writes who it's for after its description, and nothing when it's for every client", () => {
    const def = makeAgentFiles().def!;
    const text = formatAgentJson({ ...def, for: { clients: ["Chill"], repos: [] } });
    expect(text).toContain('  "for": { "clients": ["Chill"] },\n');
    expect(JSON.parse(text).for).toEqual({ clients: ["Chill"] });
    expect(formatAgentJson({ ...def, for: { clients: [], repos: [] } })).not.toContain('"for"');
  });

  it("writes Security Auditor, with its plugin's ticked scripts, back exactly as it is", () => {
    expect(formatAgentJson(JSON.parse(securityAuditor))).toBe(securityAuditor);
  });

  it("adds optional settings only when they're set", () => {
    const def = { ...makeAgentFiles().def!, model: "opus", extraTools: ["Bash(composer:*)"] };
    const text = formatAgentJson(def);
    expect(text).toContain('  "extraTools": ["Bash(composer:*)"],\n  "model": "opus",\n');
    expect(text).not.toContain("effort");
    expect(JSON.parse(text)).toMatchObject({ model: "opus", maxTurns: 40 });
  });

  it("keeps connectors in one order, and leaves them out when there are none", () => {
    const uses = setConnector({ figmaImage: "during" }, "jiraIssue", "before");
    expect(Object.keys(uses)).toEqual(["jiraIssue", "figmaImage"]);
    expect(setConnector(uses, "jiraIssue", null)).toEqual({ figmaImage: "during" });
    expect(formatAgentJson({ ...makeAgentFiles().def!, connectors: uses })).toContain(
      '  "connectors": { "jiraIssue": "before", "figmaImage": "during" },\n',
    );
    expect(formatAgentJson({ ...makeAgentFiles().def!, connectors: {} })).not.toContain(
      "connectors",
    );
  });

  it("checks the name and max turns", () => {
    const def = makeAgentFiles().def!;
    expect(checkDef(def)).toEqual({});
    expect(Object.keys(checkDef({ ...def, name: " ", maxTurns: 0 }))).toEqual(["name", "maxTurns"]);
    expect(checkDef({ ...def, maxTurns: NaN }).maxTurns).toBeDefined();
  });

  it("names tools and starts them with the right #! line", () => {
    expect(toolFile("routes")).toBe("routes.sh");
    expect(toolFile("list-pages.js")).toBe("list-pages.js");
    expect(toolFile("Routes")).toBeNull();
    expect(toolFile("x.exe")).toBeNull();
    expect(toolTemplate("routes.sh")).toMatch(/^#!\/bin\/sh\n# description: /);
    expect(toolTemplate("pages.js")).toMatch(/^#!\/usr\/bin\/env node\n\/\/ description: /);
    expect(toolTemplate("x.py")).toContain("#!/usr/bin/env python3");
  });

  it("writes inputs with only what's set, and checks them", () => {
    const def = {
      ...makeAgentFiles().def!,
      inputs: [
        { name: "notes", label: "Notes", kind: "longText" as const },
        {
          name: "focus",
          label: "Focus",
          kind: "choice" as const,
          options: ["web", "api"],
          required: true,
          default: "web",
        },
      ],
    };
    expect(formatAgentJson(def)).toContain(
      '  "inputs": [{ "name": "notes", "label": "Notes", "kind": "longText" }, { "name": "focus", "label": "Focus", "kind": "choice", "options": ["web", "api"], "required": true, "default": "web" }],\n  "permissions"',
    );
    expect(checkInputs(def.inputs)).toBeNull();
    expect(checkInputs([{ name: "Notes", label: "N", kind: "text" }])).toMatch(/lowercase/);
    expect(checkInputs([{ name: "client", label: "C", kind: "text" }])).toMatch(/taken/);
    expect(checkInputs([{ name: "c", label: "C", kind: "choice" }])).toMatch(/options/);
    expect(
      checkDef({ ...def, inputs: [{ name: "a b", label: "x", kind: "text" }] }).inputs,
    ).toBeDefined();
    expect(inputName("Release notes (v2)")).toBe("release_notes_v2");
  });

  it("makes ids from names", () => {
    expect(slugify("Release notes (v2)")).toBe("release-notes-v2");
  });
});

describe("unifiedDiff", () => {
  it("shows changed lines with three lines of context", () => {
    const before = ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j"].join("\n") + "\n";
    const after = before.replace("e\n", "E\n");
    expect(unifiedDiff("x.md", before, after).split("\n")).toEqual([
      "diff --git a/x.md b/x.md",
      "--- a/x.md",
      "+++ b/x.md",
      "@@ -2,7 +2,7 @@",
      " b",
      " c",
      " d",
      "-e",
      "+E",
      " f",
      " g",
      " h",
    ]);
  });

  it("shows new and removed files whole", () => {
    expect(unifiedDiff("n.md", null, "one\ntwo\n")).toContain(
      "--- /dev/null\n+++ b/n.md\n@@ -0,0 +1,2 @@\n+one\n+two",
    );
    expect(unifiedDiff("n.md", "one\n", null)).toContain("+++ /dev/null\n@@ -1,1 +0,0 @@\n-one");
  });
});

describe("a plugin's scripts", () => {
  const kit = makePlugin();

  it("ticks scripts in the plugin's order, and keeps them through other changes", () => {
    let uses = togglePluginScript([{ name: "kit" }], kit, "skills/tdd/check.test.cjs", true);
    uses = togglePluginScript(uses, kit, "skills/tdd/check.cjs", true);
    expect(uses).toEqual([
      { name: "kit", tools: ["skills/tdd/check.cjs", "skills/tdd/check.test.cjs"] },
    ]);
    uses = togglePluginItem(uses, kit, "skills/babysit", false);
    expect(uses[0].tools).toHaveLength(2);
    uses = setPluginEverything(uses, "kit", true);
    expect(uses[0]).toEqual({
      name: "kit",
      tools: ["skills/tdd/check.cjs", "skills/tdd/check.test.cjs"],
    });
    uses = togglePluginScript(uses, kit, "skills/tdd/check.cjs", false);
    uses = togglePluginScript(uses, kit, "skills/tdd/check.test.cjs", false);
    expect(uses).toEqual([{ name: "kit" }]);
  });

  it("counts scripts but not tests, and roles to fill", () => {
    expect(pluginCounts(kit)).toBe("2 skills · 1 sub-agent · 1 script");
    const withRoles = makePlugin();
    withRoles.contents!.skills[0].roles = [
      { name: "research", description: null, kind: "unnamed" },
      { name: "Explore", description: null, kind: "builtIn" },
    ];
    withRoles.contents!.skills[1].roles = [
      { name: "research", description: null, kind: "unnamed" },
    ];
    expect(pluginCounts(withRoles)).toBe("2 skills · 1 sub-agent · 1 script · 1 role");
  });
});
