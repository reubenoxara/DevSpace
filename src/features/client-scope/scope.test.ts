import { describe, expect, it } from "vitest";
import type { ClientSummary } from "@/lib/ipc";
import { makeManifest, makeParam, makeProject, makeTool } from "@/test/fixtures";
import {
  describeScope,
  missingNames,
  scopeAllows,
  scopedProject,
  shownFor,
  toggleScope,
} from "./scope";

const clients = [
  { name: "Chill", repos: [{ name: "Chill_Backend" }, { name: "Chill_Frontend" }] },
  { name: "Fortnum", repos: [{ name: "FP_BAU" }] },
] as unknown as ClientSummary[];

describe("client scope", () => {
  it("allows a client's repos and repos named on their own, ignoring case", () => {
    const scope = { clients: ["chill"], repos: ["fp_bau"] };
    expect(scopeAllows(scope, "Chill_Backend", "Chill")).toBe(true);
    expect(scopeAllows(scope, "FP_BAU", "Fortnum")).toBe(true);
    expect(scopeAllows(scope, "FP_WEB", "Fortnum")).toBe(false);
    // Outside DevSpace's clients, only when named.
    expect(scopeAllows({ clients: ["Chill"] }, "OLD_ONE", null)).toBe(false);
    // No mark, or an empty one: every client.
    expect(scopeAllows(undefined, "FP_WEB", "Fortnum")).toBe(true);
    expect(scopeAllows({ clients: [], repos: [] }, "FP_WEB", "Fortnum")).toBe(true);
  });

  it("narrows a marked tool's pickers to its repos", () => {
    const tool = makeTool({
      params: [makeParam({ name: "client", type: "client" })],
      for: { clients: ["Chill"] },
    });
    const project = makeProject({
      manifest: makeManifest({ tools: [tool] }),
      clients: ["Chill_Backend", "FP_BAU", "OLD_ONE"],
      clientOptions: [
        { name: "Chill_Backend", group: "Chill" },
        { name: "FP_BAU", group: "Fortnum" },
        { name: "OLD_ONE", group: null },
      ],
    });
    expect(scopedProject(project, tool).clients).toEqual(["Chill_Backend"]);
    expect(scopedProject(project, { ...tool, for: undefined })).toBe(project);
  });

  it("filters lists to what's for a client and what's for every client", () => {
    expect(shownFor({ clients: ["Chill"] }, "chill", clients)).toBe(true);
    expect(shownFor({ repos: ["FP_BAU"] }, "Fortnum", clients)).toBe(true);
    expect(shownFor({ repos: ["FP_BAU"] }, "Chill", clients)).toBe(false);
    expect(shownFor(undefined, "Chill", clients)).toBe(true);
    expect(shownFor({ clients: ["Chill"] }, null, clients)).toBe(true);
  });

  it("ticks and unticks names, and says who it's for", () => {
    let scope = toggleScope(null, "clients", "Chill", true);
    scope = toggleScope(scope, "repos", "FP_BAU", true);
    expect(scope).toEqual({ clients: ["Chill"], repos: ["FP_BAU"] });
    expect(describeScope(scope)).toBe("Chill and FP_BAU");
    expect(
      toggleScope(toggleScope(scope, "clients", "chill", false), "repos", "FP_BAU", false),
    ).toBe(null);
    expect(describeScope(null)).toBe("every client");
  });

  it("flags names no longer in DevSpace's clients", () => {
    expect(missingNames({ clients: ["Chill", "Gone"], repos: ["FP_BAU", "Old"] }, clients)).toEqual(
      ["Gone", "Old"],
    );
  });
});
