import { describe, expect, it } from "vitest";
import { makeAgentFiles } from "@/test/fixtures";
import {
  checkDef,
  checkInputs,
  formatAgentJson,
  inputName,
  slugify,
  setConnector,
  toolFile,
  toolTemplate,
  unifiedDiff,
} from "./model";
import bugTriage from "../../../agents/bug-triage/agent.json?raw";

describe("agent.json", () => {
  it("writes the bundled Bug triage back exactly as it is", () => {
    expect(formatAgentJson(JSON.parse(bugTriage))).toBe(bugTriage);
    expect(formatAgentJson(makeAgentFiles().def!)).toBe(makeAgentFiles().files[0].text);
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
