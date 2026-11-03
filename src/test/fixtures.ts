import type { Manifest, Param, Project, Tool, Workspace } from "@/lib/ipc";

export function makeWorkspace(overrides: Partial<Workspace> = {}): Workspace {
  return {
    id: 1,
    path: "/Users/test/Workspace/oxara",
    displayPath: "~/Workspace/oxara",
    addedAt: "2026-11-03T10:00:00.000Z",
    ...overrides,
  };
}

export function makeParam(overrides: Partial<Param> & Pick<Param, "name" | "type">): Param {
  return {
    label: null,
    description: null,
    required: false,
    multiple: false,
    default: null,
    options: [],
    flag: null,
    glob: null,
    placeholder: null,
    ...overrides,
  };
}

export function makeTool(overrides: Partial<Tool> = {}): Tool {
  return {
    id: "pickup",
    name: "Pick up tickets",
    kind: "agent",
    description: "Picks up your To Do tickets.",
    command: ["./agent-pickup.sh", "{client}", "{tickets}"],
    cwd: null,
    params: [
      makeParam({ name: "client", type: "client", label: "Client", required: true }),
      makeParam({ name: "tickets", type: "string", label: "Tickets", multiple: true }),
    ],
    env: [makeParam({ name: "DRY_RUN", type: "boolean", label: "Dry run" })],
    setEnv: {},
    interactive: false,
    confirm: null,
    ...overrides,
  };
}

export function makeManifest(overrides: Partial<Manifest> = {}): Manifest {
  return {
    $schema: null,
    id: "jira-pickup",
    root: "../../Agents/jira-pickup",
    name: "Jira pickup",
    description: null,
    tools: [makeTool()],
    clients: ["clients/*.env"],
    configFiles: [],
    outputs: [],
    services: [],
    private: ["accounts"],
    ...overrides,
  };
}

export function makeProject(overrides: Partial<Project> = {}): Project {
  const manifest = overrides.manifest === undefined ? makeManifest() : overrides.manifest;
  return {
    id: manifest?.id ?? "/broken.devspace.json",
    name: manifest?.name ?? "broken",
    manifestPath: "/Users/test/Workspace/oxara/DevSpace/manifests/jira-pickup.devspace.json",
    displayManifestPath: "~/Workspace/oxara/DevSpace/manifests/jira-pickup.devspace.json",
    dir: "/Users/test/Workspace/oxara/Agents/jira-pickup",
    displayDir: "~/Workspace/oxara/Agents/jira-pickup",
    workspaceId: 1,
    errors: [],
    clients: ["FP_BAU", "CHILL_FE_CMS"],
    ...overrides,
    manifest,
  };
}
