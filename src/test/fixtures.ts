import type { AgentSession, Manifest, Param, Project, Run, Tool, Workspace } from "@/lib/ipc";

export function makeRun(overrides: Partial<Run> = {}): Run {
  return {
    id: "19a4b2c3d4e-7f3a",
    projectId: "jira-pickup",
    toolId: "pickup",
    toolName: "Pick up tickets",
    trigger: "manual",
    status: "running",
    inputs: { params: { client: "FP_BAU" }, env: { DRY_RUN: true } },
    client: "FP_BAU",
    argv: ["./agent-pickup.sh", "FP_BAU"],
    cwd: "/Users/test/Workspace/oxara/Agents/jira-pickup",
    exitCode: null,
    error: null,
    interactive: false,
    logPath: "/Users/test/Library/Application Support/DevSpace/runs/19a4b2c3d4e-7f3a/output.log",
    createdAt: new Date(Date.now() - 65_000).toISOString(),
    startedAt: new Date(Date.now() - 64_000).toISOString(),
    endedAt: null,
    scheduleId: null,
    ...overrides,
  };
}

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
    worktrees: null,
    agentLogs: null,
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

/** A finished session with sub-agents, from a pickup run an hour ago. */
export function makeAgentSession(overrides: Partial<AgentSession> = {}): AgentSession {
  return {
    id: "logs/acme__shop-PXM-1817-20261104-0910.jsonl",
    ticket: "PXM-1817",
    startedAt: new Date(Date.now() - 3_600_000).toISOString(),
    endedAt: new Date(Date.now() - 3_600_000 + 134_000).toISOString(),
    runId: "19a4b2c3d4e-7f3a",
    finished: true,
    isError: false,
    costUsd: 2.3104,
    turns: 41,
    agents: 3,
    modelCalls: 57,
    peakContext: 84_210,
    refusals: 0,
    rateLimited: false,
    ...overrides,
  };
}
