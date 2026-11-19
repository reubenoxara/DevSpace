/**
 * Builders for test data (`makeRun`, `makeProject`, `makeTool`…), each a valid default with
 * overrides. Use them with `ipc-mock` and `renderApp()` from `render.tsx`.
 */
import type {
  AppSummary,
  HomeSummary,
  NeedsYou,
  ScheduleView,
  AgentFiles,
  PluginInfo,
  ToolInfo,
  AgentSession,
  AgentView,
  CallView,
  Manifest,
  Param,
  Project,
  Run,
  SessionView,
  Tool,
  Workspace,
} from "@/lib/ipc";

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
    reportStatus: null,
    account: null,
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
    envFromClients: [],
    interactive: false,
    confirm: null,
    publishes: false,
    preview: null,
    concurrency: null,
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
    worktrees: null,
    agentLogs: null,
    agents: null,
    apps: null,
    pipelines: null,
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
    agentProblems: [],
    agentVariants: {},
    clients: ["FP_BAU", "CHILL_FE_CMS"],
    ...overrides,
    clientOptions:
      overrides.clientOptions ??
      (overrides.clients ?? ["FP_BAU", "CHILL_FE_CMS"]).map((name) => ({ name, group: null })),
    manifest,
  };
}

/** A finished session with sub-agents, from a pickup run an hour ago. */
export function makeAgentSession(overrides: Partial<AgentSession> = {}): AgentSession {
  return {
    id: "logs/acme__shop-PXM-1817-20261104-0910.jsonl",
    ticket: "PXM-1817",
    repo: "acme/shop",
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
    refusedTools: [],
    rateLimited: false,
    ...overrides,
  };
}

const T0 = Date.parse("2026-11-04T09:00:00.000Z");
/** `seconds` after the fixture session's start, as Claude Code writes times. */
export const at = (seconds: number) => new Date(T0 + seconds * 1000).toISOString();

function makeCall(seconds: number, context: number): CallView {
  return {
    at: at(seconds),
    context,
    input: 10,
    cacheRead: context - 10,
    cacheCreation: 0,
    output: 200,
    breakdown: {
      sys: context * 0.6,
      task: context * 0.2,
      data: 0,
      tool: context * 0.1,
      own: 0,
      unattributed: context * 0.1,
    },
  };
}

function makeAgentView(overrides: Partial<AgentView> & Pick<AgentView, "index">): AgentView {
  return {
    parent: 0,
    depth: 1,
    role: "general-purpose",
    description: null,
    spawnedAt: null,
    lastAt: null,
    resultAt: null,
    outcome: null,
    task: null,
    taskTokens: 0,
    result: null,
    resultTokens: null,
    costUsd: null,
    calls: [],
    tools: [],
    ...overrides,
  };
}

/**
 * A finished review: the orchestrator spawns a spec reviewer at 10 s (back at
 * 60 s) and a quality reviewer at 20 s (back at 90 s), and ends at 120 s.
 */
export function makeSessionView(overrides: Partial<SessionView> = {}): SessionView {
  return {
    summary: makeAgentSession({
      startedAt: at(0),
      endedAt: at(120),
      agents: 3,
      modelCalls: 5,
      peakContext: 84_210,
    }),
    claudeCodeVersion: "2.1.0",
    unreadableLines: 0,
    charsPerToken: 2.2,
    agents: [
      makeAgentView({
        index: 0,
        parent: null,
        depth: 0,
        role: "main",
        lastAt: at(120),
        task: "/review-ticket PXM-1817",
        taskTokens: 8,
        calls: [makeCall(5, 30_000), makeCall(110, 84_210)],
        tools: [
          {
            name: "Agent",
            summary: "Spec review",
            startedAt: at(10),
            endedAt: at(11),
            isError: false,
            refused: false,
          },
          {
            name: "Bash",
            summary: "rm -rf build",
            startedAt: at(100),
            endedAt: at(101),
            isError: true,
            refused: true,
          },
        ],
      }),
      makeAgentView({
        index: 1,
        description: "Spec review",
        spawnedAt: at(10),
        lastAt: at(58),
        resultAt: at(60),
        outcome: "completed",
        task: "Check the change against the ticket.",
        taskTokens: 2_300,
        result: "Two gaps against the acceptance criteria.",
        resultTokens: 1_200,
        calls: [makeCall(15, 20_000), makeCall(50, 46_000)],
        tools: [
          {
            name: "Read",
            summary: "src/cart.ts",
            startedAt: at(20),
            endedAt: at(22),
            isError: false,
            refused: false,
          },
        ],
      }),
      makeAgentView({
        index: 2,
        description: "Quality review",
        spawnedAt: at(20),
        lastAt: at(88),
        resultAt: at(90),
        outcome: "completed",
        task: "Review the code quality.",
        taskTokens: 1_800,
        result: "Looks fine.",
        resultTokens: 300,
        calls: [makeCall(30, 25_000)],
      }),
    ],
    refusals: [{ toolName: "Bash", agent: 0 }],
    ...overrides,
  };
}

/** Bug triage's files, as the Agent tab reads them. */
export function makeAgentFiles(overrides: Partial<AgentFiles> = {}): AgentFiles {
  const json = `{
  "name": "Bug triage",
  "description": "Reports the likely cause.",
  "workspace": "readOnly",
  "context": { "ticket": true, "images": true },
  "permissions": "readOnly",
  "maxTurns": 40,
  "reportFields": ["size", "cause"]
}
`;
  return {
    id: "bug-triage",
    displayDir: "~/Workspace/oxara/DevSpace/agents/bug-triage",
    def: {
      name: "Bug triage",
      description: "Reports the likely cause.",
      workspace: "readOnly",
      context: { ticket: true, images: true },
      permissions: "readOnly",
      extraTools: [],
      inputs: [],
      connectors: {},
      tools: [],
      plugins: [],
      model: null,
      effort: null,
      maxTurns: 40,
      account: null,
      reportFields: ["size", "cause"],
    },
    outside: null,
    files: [
      { path: "agent.json", text: json, version: "1-100" },
      { path: "SKILL.md", text: "# Bug triage\n\nFind the cause.\n", version: "2-30" },
      { path: "subagents/checker.md", text: "---\nname: checker\n---\n", version: "3-20" },
    ],
    guardrails: [
      { label: "Sandbox", detail: "Every command runs in Claude Code's sandbox." },
      { label: "Never allowed", detail: "WebFetch, WebSearch" },
    ],
    ...overrides,
  };
}

/** A downloaded plugin in the library, like pstack. */
export function makePlugin(overrides: Partial<PluginInfo> = {}): PluginInfo {
  return {
    name: "kit",
    repo: "acme/kit",
    path: "plugins/kit",
    commit: "0123456789abcdef0123456789abcdef01234567",
    downloaded: true,
    version: "1.2.0",
    description: "Engineering skills.",
    contents: {
      skills: [
        { id: "skills/tdd", name: "tdd", description: "Test first.", warnings: [], roles: [] },
        {
          id: "skills/babysit",
          name: "babysit",
          description: "Watch CI.",
          warnings: ["Uses the GitHub CLI, which has no login in a run"],
          roles: [],
        },
      ],
      agents: [
        { id: "agents/reviewer", name: "reviewer", description: null, warnings: [], roles: [] },
      ],
      commands: [],
      scripts: [
        {
          id: "skills/tdd/check.cjs",
          skill: "tdd",
          file: "check.cjs",
          source: "skills/tdd/check.cjs",
          interpreter: "node",
          test: false,
          mentions: ["Run `node check.cjs` on the findings."],
          tickedBy: [],
        },
        {
          id: "skills/tdd/check.test.cjs",
          skill: "tdd",
          file: "check.test.cjs",
          source: "skills/tdd/check.test.cjs",
          interpreter: "node",
          test: true,
          mentions: [],
          tickedBy: [],
        },
      ],
      notLoaded: ["Hooks"],
      extras: {
        hooks: ["PreToolUse (Bash): bash ${CLAUDE_PLUGIN_ROOT}/hooks/check.sh"],
        mcpServers: [],
        lspServers: [],
      },
    },
    ...overrides,
  };
}

/** A custom tool in the library. */
export function makeCustomTool(overrides: Partial<ToolInfo> = {}): ToolInfo {
  return {
    file: "routes.sh",
    description: "Lists the routes the app defines.",
    usage: "[dir]",
    text: "#!/bin/sh\n# description: Lists the routes the app defines.\n# usage: [dir]\necho ok\n",
    version: "5-60",
    usedBy: [],
    problem: null,
    ...overrides,
  };
}

/** A schedule as the Schedules page lists it. */
export function makeScheduleView(overrides: Partial<ScheduleView> = {}): ScheduleView {
  return {
    schedule: {
      id: "s1",
      projectId: "agents",
      toolId: "bug-triage",
      name: "Morning triage",
      shape: { kind: "weekdays", hour: 8, minute: 30 },
      inputs: { params: { client: "FP_BAU" }, env: {} },
      enabled: true,
      skipIfRunning: true,
      confirmed: false,
      createdAt: "2026-11-01T09:00:00.000Z",
      updatedAt: "2026-11-01T09:00:00.000Z",
      lastSkippedAt: null,
      pipeline: null,
    },
    toolName: "Bug triage",
    projectName: "Agents",
    lastRun: null,
    pipelineName: null,
    lastPipelineRun: null,
    agent: "loaded",
    ...overrides,
  };
}

/** One row of Home's Needs you. */
export function makeNeedsYou(overrides: Partial<NeedsYou> = {}): NeedsYou {
  return {
    key: "gate:p1:publish",
    kind: "gate",
    title: "Bug to draft PR waits for Continue",
    detail: "Step publish",
    ticket: "DE-3215",
    since: new Date(Date.now() - (2 * 60 + 5) * 60_000).toISOString(),
    until: null,
    link: "/pipelines/runs/p1",
    action: null,
    scheduled: false,
    ...overrides,
  };
}

/** Home with one workspace and project and nothing going on. */
export function makeHome(overrides: Partial<HomeSummary> = {}): HomeSummary {
  return {
    needsYou: [],
    active: [],
    running: 0,
    queued: 0,
    accounts: [],
    perAccountLimit: 2,
    comingUp: [],
    week: {
      since: "2026-11-02T00:00:00.000Z",
      runs: 0,
      succeeded: 0,
      failed: 0,
      successShare: null,
      spendUsd: 0,
      sessions: 0,
      tickets: [],
    },
    setup: { workspaces: 1, projects: 2, projectsWithErrors: 0, tools: 5, runs: 12 },
    ...overrides,
  };
}

/** The code review App as `listApps` finds it, with its agent and publish tool. */
export function makeApp(overrides: Partial<AppSummary> = {}): AppSummary {
  return {
    projectId: "agents",
    id: "code-review",
    name: "Code review",
    description:
      "Review a ticket's pull request and post the comments you approve as a draft review.",
    icon: "git-pull-request",
    agents: [{ id: "code-review", name: "Code review", toolId: "code-review" }],
    tools: [{ projectId: "code-review", toolId: "post-review", name: "Create draft review" }],
    problems: [],
    ...overrides,
  };
}
