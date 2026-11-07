// Stand-in for `@/lib/ipc`. In a test file:
//   vi.mock("@/lib/ipc", () => import("@/test/ipc-mock"));
//   beforeEach(resetIpc);
// then set responses with `ipc.listProjects.mockResolvedValue(…)`, and push run
// output or status with `emitRunEvent(…)`, and a chat's answer with `emitChatEvent(…)`.
import { vi } from "vitest";
import { makeHome } from "./fixtures";
import type {
  ConnectorLine,
  RunReads,
  DeletedAgent,
  AgentChange,
  AgentFiles,
  AgentSession,
  AgentTemplate,
  FoundPlugins,
  PluginLibrary,
  PluginItemView,
  PluginUpdate,
  RunRefusals,
  AttemptComparison,
  TestSet,
  TestCase,
  Estimate,
  Evaluation,
  EvaluationView,
  PipelineView,
  Queue,
  Orchestration,
  Orchestrator,
  RunLimits,
  PipelineDef,
  PipelineRun,
  PipelineRunView,
  AgentVersions,
  VersionFile,
  LastRun,
  ToolLibrary,
  ConnectorInfo,
  ConnectorServiceId,
  AppInfo,
  SessionView,
  CleanupReport,
  CommandPreview,
  ConfigFileInfo,
  ConfigFiles,
  DotenvView,
  EnvChange,
  JsonView,
  LoginStatus,
  NotificationSettings,
  OutputContent,
  Outputs,
  ToolPreview,
  OutputTarget,
  ServiceInfo,
  ShowIn,
  Worktree,
  WorktreeDiff,
  HistorySettings,
  Project,
  Retention,
  Run,
  RunFacets,
  RunFilter,
  RunInputs,
  RunReport,
  ScheduleInput,
  ScheduleView,
  RunStreamEvent,
  ShellEnvStatus,
  Workspace,
  HomeSummary,
  ClientList,
  ClientView,
  ConnectorSettings,
  ClaudeAccount,
  ClaudeAccountList,
  AccountChanges,
  GroupChoice,
  GroupingPlan,
  GroupingResult,
  ImportChoice,
  ImportPlan,
  ImportResult,
  AppSummary,
  AppFileEntry,
  AppFileSaved,
  AppFileText,
  WaitingPulls,
  ChatContext,
  ChatEvent,
} from "@/lib/ipc";

export { IpcError } from "@/lib/ipc-error";

type Stream = { started: Promise<void>; cancel: () => void };

export const ipc = {
  appInfo: vi.fn<() => Promise<AppInfo>>(),
  listWorkspaces: vi.fn<() => Promise<Workspace[]>>(),
  pickWorkspace: vi.fn<() => Promise<Workspace | null>>(),
  pickFile: vi.fn<(title: string) => Promise<string | null>>(),
  removeWorkspace: vi.fn<(id: number) => Promise<null>>(),
  listProjects: vi.fn<() => Promise<Project[]>>(),
  rescanProjects: vi.fn<() => Promise<Project[]>>(),
  onProjectsChanged: vi.fn<(onChange: () => void) => Promise<() => void>>(),
  listConfigFiles: vi.fn<(projectId: string) => Promise<ConfigFiles>>(),
  readDotenv: vi.fn<(projectId: string, fileId: string) => Promise<DotenvView>>(),
  saveDotenv:
    vi.fn<
      (
        projectId: string,
        fileId: string,
        version: string,
        changes: EnvChange[],
      ) => Promise<DotenvView>
    >(),
  makeConfigPrivate: vi.fn<(projectId: string, fileId: string) => Promise<ConfigFileInfo>>(),
  newClientFile:
    vi.fn<(projectId: string, entry: number, name: string) => Promise<ConfigFileInfo>>(),
  readJsonConfig: vi.fn<(projectId: string, fileId: string) => Promise<JsonView>>(),
  saveJsonConfig:
    vi.fn<
      (projectId: string, fileId: string, version: string, text: string) => Promise<JsonView>
    >(),
  listOutputs: vi.fn<(projectId: string) => Promise<Outputs>>(),
  readOutput: vi.fn<(projectId: string, id: string) => Promise<OutputContent>>(),
  readToolPreview: vi.fn<(projectId: string, toolId: string) => Promise<ToolPreview | null>>(),
  readToolPreviewImage:
    vi.fn<(projectId: string, toolId: string, image: string) => Promise<OutputContent>>(),
  listWorktrees: vi.fn<(projectId: string) => Promise<Worktree[]>>(),
  worktreeDiff: vi.fn<(projectId: string, id: string) => Promise<WorktreeDiff>>(),
  showOutput:
    vi.fn<(projectId: string, target: OutputTarget, id: string, showIn: ShowIn) => Promise<null>>(),
  openUrl: vi.fn<(url: string) => Promise<null>>(),
  listAgentSessions: vi.fn<(projectId: string, runId?: string) => Promise<AgentSession[]>>(),
  agentSession: vi.fn<(projectId: string, id: string) => Promise<SessionView>>(),
  agentFiles: vi.fn<(projectId: string, agentId: string) => Promise<AgentFiles>>(),
  saveAgentFiles:
    vi.fn<(projectId: string, agentId: string, changes: AgentChange[]) => Promise<AgentFiles>>(),
  deleteAgent: vi.fn<(projectId: string, agentId: string) => Promise<DeletedAgent>>(),
  createAgent:
    vi.fn<
      (
        projectId: string,
        agentId: string,
        name: string,
        template: AgentTemplate,
      ) => Promise<AgentFiles>
    >(),
  openAgentFile:
    vi.fn<(projectId: string, agentId: string, path: string, reveal: boolean) => Promise<null>>(),
  runRefusals: vi.fn<(id: string) => Promise<RunRefusals | null>>(),
  compareWithLastAttempt: vi.fn<(runId: string) => Promise<AttemptComparison | null>>(),
  agentTests: vi.fn<(projectId: string, agentId: string) => Promise<TestSet>>(),
  saveAgentTests:
    vi.fn<
      (projectId: string, agentId: string, version: string, tests: TestCase[]) => Promise<TestSet>
    >(),
  estimateEvaluation:
    vi.fn<
      (projectId: string, agentId: string, agents: string[], testIds: string[]) => Promise<Estimate>
    >(),
  startEvaluation:
    vi.fn<
      (
        projectId: string,
        agentId: string,
        agents: string[],
        testIds: string[],
        concurrency: number,
      ) => Promise<Evaluation>
    >(),
  listEvaluations: vi.fn<(projectId: string, agentId: string) => Promise<Evaluation[]>>(),
  stopEvaluation: vi.fn<(id: string) => Promise<null>>(),
  rateRun:
    vi.fn<
      (evaluationId: string, runId: string, score: number, note: string | null) => Promise<null>
    >(),
  evaluationView: vi.fn<(id: string) => Promise<EvaluationView>>(),
  listPipelines: vi.fn<() => Promise<PipelineView[]>>(),
  getPipeline: vi.fn<(id: string) => Promise<PipelineView>>(),
  savePipeline:
    vi.fn<(id: string | null, def: PipelineDef, version: string | null) => Promise<PipelineView>>(),
  deletePipeline: vi.fn<(id: string) => Promise<null>>(),
  startPipeline:
    vi.fn<
      (id: string, inputs: Record<string, string>, lanes: string | null) => Promise<PipelineRun>
    >(),
  continueLanes: vi.fn<(batchId: string) => Promise<number>>(),
  pipelineLanes: vi.fn<(batchId: string) => Promise<PipelineRun[]>>(),
  runQueue: vi.fn<() => Promise<Queue>>(),
  listOrchestrators: vi.fn<() => Promise<Orchestrator[]>>(),
  startOrchestration:
    vi.fn<(projectId: string, agentId: string, inputs: RunInputs) => Promise<Orchestration>>(),
  listOrchestrations: vi.fn<() => Promise<Orchestration[]>>(),
  getOrchestration: vi.fn<(id: string) => Promise<Orchestration>>(),
  decideOrchestrationItem:
    vi.fn<
      (id: string, position: number, approve: boolean, answer: string | null) => Promise<null>
    >(),
  allowMoreOrchestration: vi.fn<(id: string) => Promise<null>>(),
  stopOrchestration: vi.fn<(id: string) => Promise<null>>(),
  setRunLimits: vi.fn<(limits: RunLimits) => Promise<null>>(),
  resumeAccount: vi.fn<(account: string) => Promise<null>>(),
  listPipelineRuns: vi.fn<(pipelineId: string | null) => Promise<PipelineRun[]>>(),
  pipelineRunView: vi.fn<(id: string) => Promise<PipelineRunView>>(),
  continuePipelineStep: vi.fn<(runId: string, stepId: string) => Promise<null>>(),
  startPipelineStep:
    vi.fn<(id: string, stepId: string, inputs: Record<string, string>) => Promise<PipelineRun>>(),
  runReads: vi.fn<(id: string) => Promise<RunReads | null>>(),
  agentConnectorLines:
    vi.fn<(projectId: string, agentId: string, client: string) => Promise<ConnectorLine[]>>(),
  decidePipelineStep:
    vi.fn<
      (
        runId: string,
        stepId: string,
        decision: "approved" | "changes",
        feedback: string | null,
      ) => Promise<null>
    >(),
  stopPipelineRun: vi.fn<(runId: string) => Promise<null>>(),
  retryPipelineStep: vi.fn<(runId: string, stepId: string) => Promise<null>>(),
  skipPipelineStep: vi.fn<(runId: string, stepId: string) => Promise<null>>(),
  duplicateAgent:
    vi.fn<
      (projectId: string, agentId: string, newId: string, name: string) => Promise<AgentFiles>
    >(),
  agentVersions: vi.fn<(projectId: string, agentId: string) => Promise<AgentVersions>>(),
  agentVersionFiles: vi.fn<(agentId: string, hash: string) => Promise<VersionFile[]>>(),
  agentLastRun: vi.fn<(projectId: string, agentId: string) => Promise<LastRun | null>>(),
  toolLibrary: vi.fn<(projectId: string) => Promise<ToolLibrary>>(),
  listClients: vi.fn<() => Promise<ClientList>>(),
  readLogins: vi.fn<() => Promise<ClientView>>(),
  saveLogins: vi.fn<(version: string, changes: EnvChange[]) => Promise<ClientView>>(),
  readClient: vi.fn<(name: string) => Promise<ClientView>>(),
  saveClient: vi.fn<(name: string, version: string, changes: EnvChange[]) => Promise<ClientView>>(),
  newClient: vi.fn<(name: string) => Promise<ClientView>>(),
  renameClient: vi.fn<(name: string, to: string) => Promise<ClientView>>(),
  deleteClient: vi.fn<(name: string) => Promise<null>>(),
  readRepo: vi.fn<(name: string) => Promise<ClientView>>(),
  saveRepo: vi.fn<(name: string, version: string, changes: EnvChange[]) => Promise<ClientView>>(),
  newRepo: vi.fn<(client: string, name: string) => Promise<ClientView>>(),
  renameRepo: vi.fn<(name: string, to: string) => Promise<ClientView>>(),
  moveRepo: vi.fn<(name: string, client: string) => Promise<ClientView>>(),
  deleteRepo: vi.fn<(name: string) => Promise<null>>(),
  groupingPlan: vi.fn<(choices: GroupChoice[] | null) => Promise<GroupingPlan>>(),
  groupClients: vi.fn<(fingerprint: string, choices: GroupChoice[]) => Promise<GroupingResult>>(),
  clientImportPlan: vi.fn<() => Promise<ImportPlan>>(),
  importClients: vi.fn<(version: string, choices: ImportChoice[]) => Promise<ImportResult>>(),
  connectorSettings: vi.fn<() => Promise<ConnectorSettings[]>>(),
  testClientConnector: vi.fn<(name: string, service: ConnectorServiceId) => Promise<string>>(),
  connectRepo:
    vi.fn<
      (
        name: string,
        service: ConnectorServiceId,
        repo: EnvChange[],
        client: EnvChange[],
        also: string[],
      ) => Promise<ClientView>
    >(),
  disconnectRepo:
    vi.fn<(name: string, service: ConnectorServiceId, clear: boolean) => Promise<ClientView>>(),
  listClaudeAccounts: vi.fn<() => Promise<ClaudeAccountList>>(),
  addClaudeAccount: vi.fn<(name: string, token: string) => Promise<ClaudeAccount>>(),
  saveClaudeAccount:
    vi.fn<(name: string, version: string, changes: AccountChanges) => Promise<ClaudeAccount>>(),
  renameClaudeAccount: vi.fn<(name: string, to: string) => Promise<ClaudeAccount>>(),
  removeClaudeAccount: vi.fn<(name: string) => Promise<null>>(),
  setClaudeFailover: vi.fn<(on: boolean) => Promise<boolean>>(),
  setClaudeDefaultAccount: vi.fn<(name: string | null) => Promise<ClaudeAccountList>>(),
  connectorLibrary: vi.fn<(projectId: string) => Promise<ConnectorInfo[]>>(),
  testConnector:
    vi.fn<(projectId: string, service: ConnectorServiceId, client: string) => Promise<string>>(),
  saveTool:
    vi.fn<
      (
        projectId: string,
        file: string,
        version: string,
        text: string | null,
      ) => Promise<ToolLibrary>
    >(),
  pluginLibrary: vi.fn<(projectId: string) => Promise<PluginLibrary>>(),
  pluginItem: vi.fn<(projectId: string, name: string, id: string) => Promise<PluginItemView>>(),
  findPlugins: vi.fn<(repo: string) => Promise<FoundPlugins>>(),
  addPlugin: vi.fn<(projectId: string, repo: string, name: string) => Promise<PluginLibrary>>(),
  downloadPlugin: vi.fn<(projectId: string, name: string) => Promise<PluginLibrary>>(),
  checkPluginUpdate: vi.fn<(projectId: string, name: string) => Promise<PluginUpdate>>(),
  updatePlugin:
    vi.fn<(projectId: string, name: string, commit: string) => Promise<PluginLibrary>>(),
  removePlugin: vi.fn<(projectId: string, name: string) => Promise<PluginLibrary>>(),
  listServices: vi.fn<(projectId: string) => Promise<ServiceInfo[]>>(),
  startService: vi.fn<(projectId: string, serviceId: string) => Promise<ServiceInfo>>(),
  stopService: vi.fn<(projectId: string, serviceId: string) => Promise<null>>(),
  restartService: vi.fn<(projectId: string, serviceId: string) => Promise<ServiceInfo>>(),
  serviceLog: vi.fn<(projectId: string, serviceId: string) => Promise<string>>(),
  onServicesChanged: vi.fn<(onChange: () => void) => Promise<() => void>>(),
  listSchedules:
    vi.fn<
      (filter?: {
        projectId?: string;
        toolId?: string;
        pipelineId?: string;
      }) => Promise<ScheduleView[]>
    >(),
  saveSchedule: vi.fn<(input: ScheduleInput) => Promise<ScheduleView>>(),
  setScheduleEnabled: vi.fn<(id: string, enabled: boolean) => Promise<ScheduleView>>(),
  deleteSchedule: vi.fn<(id: string) => Promise<null>>(),
  runScheduleNow: vi.fn<(id: string) => Promise<null>>(),
  scheduleLog: vi.fn<(id: string) => Promise<string>>(),
  notificationSettings: vi.fn<() => Promise<NotificationSettings>>(),
  setNotificationSettings: vi.fn<(settings: NotificationSettings) => Promise<null>>(),
  notificationsFromApp: vi.fn<() => Promise<boolean>>(),
  takeNavigation: vi.fn<() => Promise<string | null>>(),
  onNavigate: vi.fn<(go: (path: string) => void) => Promise<() => void>>(),
  launchAtLogin: vi.fn<() => Promise<LoginStatus>>(),
  setLaunchAtLogin: vi.fn<(on: boolean) => Promise<LoginStatus>>(),
  openLoginItemsSettings: vi.fn<() => Promise<void>>(),
  favourites: vi.fn<() => Promise<string[]>>(),
  setFavourite: vi.fn<(projectId: string, toolId: string, on: boolean) => Promise<null>>(),
  shellEnvStatus: vi.fn<(refresh: boolean) => Promise<ShellEnvStatus>>(),
  previewCommand: vi.fn<(p: string, t: string, inputs: RunInputs) => Promise<CommandPreview>>(),
  lastInputs: vi.fn<(p: string, t: string) => Promise<RunInputs | null>>(),
  listParamFiles: vi.fn<(p: string, t: string, param: string) => Promise<string[]>>(),
  startRun: vi.fn<(p: string, t: string, inputs: RunInputs, confirmed: boolean) => Promise<Run>>(),
  stopRun: vi.fn<(id: string) => Promise<null>>(),
  getRun: vi.fn<(id: string) => Promise<Run>>(),
  listRuns: vi.fn<(filter: RunFilter, limit: number) => Promise<Run[]>>(),
  runFacets: vi.fn<(projectId?: string) => Promise<RunFacets>>(),
  deleteRun: vi.fn<(id: string) => Promise<null>>(),
  historySettings: vi.fn<() => Promise<HistorySettings>>(),
  setRetention: vi.fn<(retention: Retention) => Promise<CleanupReport>>(),
  streamRun: vi.fn<(id: string, onEvent: (e: RunStreamEvent) => void) => Stream>(),
  sendRunInput: vi.fn<(id: string, data: string) => Promise<null>>(),
  resizeRun: vi.fn<(id: string, cols: number, rows: number) => Promise<null>>(),
  revealRunLog: vi.fn<(id: string) => Promise<null>>(),
  runReport: vi.fn<(id: string) => Promise<RunReport | null>>(),
  homeSummary: vi.fn<() => Promise<HomeSummary>>(),
  markRunSeen: vi.fn<(id: string) => Promise<boolean>>(),
  markRefusalsSeen: vi.fn<(id: string) => Promise<boolean>>(),
  listApps: vi.fn<() => Promise<AppSummary[]>>(),
  readAppFile:
    vi.fn<(projectId: string, appId: string, path: string) => Promise<AppFileText | null>>(),
  writeAppFile:
    vi.fn<
      (
        projectId: string,
        appId: string,
        path: string,
        text: string,
        version: string | null,
      ) => Promise<AppFileSaved>
    >(),
  listAppFiles: vi.fn<(projectId: string, appId: string, dir: string) => Promise<AppFileEntry[]>>(),
  appFilePath: vi.fn<(projectId: string, appId: string, path: string) => Promise<string>>(),
  listAgentOutputs:
    vi.fn<
      (projectId: string, appId: string, agentId: string, dir: string) => Promise<AppFileEntry[]>
    >(),
  readAgentOutput:
    vi.fn<
      (
        projectId: string,
        appId: string,
        agentId: string,
        path: string,
      ) => Promise<AppFileText | null>
    >(),
  waitingPullRequests: vi.fn<(refresh: boolean) => Promise<WaitingPulls>>(),
  appChatSend:
    vi.fn<
      (
        projectId: string,
        appId: string,
        agentId: string,
        chatPath: string,
        context: ChatContext,
        message: string,
        onEvent: (event: ChatEvent) => void,
      ) => Promise<null>
    >(),
  appChatStop: vi.fn<(projectId: string, appId: string, chatPath: string) => Promise<boolean>>(),
};

export const appInfo: AppInfo = {
  version: "0.1.0",
  dataDir: "/Users/test/Library/Application Support/DevSpace",
  dbPath: "/Users/test/Library/Application Support/DevSpace/devspace.db",
  schemaVersion: 3,
};

const listeners = new Map<string, (e: RunStreamEvent) => void>();

/** Sends an event to the open run view for `runId`, as the Rust stream would. */
export function emitRunEvent(runId: string, event: RunStreamEvent) {
  listeners.get(runId)?.(event);
}

const navigateListeners = new Set<(path: string) => void>();

/** Asks the app to show `path`, as a notification click or the menu bar would. */
export function emitNavigate(path: string) {
  for (const go of navigateListeners) go(path);
}

const chatListeners = new Map<string, (e: ChatEvent) => void>();

/** Sends an event to the chat at `chatPath` (the turn `appChatSend` last started there). */
export function emitChatEvent(chatPath: string, event: ChatEvent) {
  chatListeners.get(chatPath)?.(event);
}

/** Resets every mock to an empty app: no workspaces, projects or runs. */
export function resetIpc() {
  listeners.clear();
  chatListeners.clear();
  navigateListeners.clear();
  ipc.appInfo.mockReset().mockResolvedValue(appInfo);
  ipc.listWorkspaces.mockReset().mockResolvedValue([]);
  ipc.pickWorkspace.mockReset().mockResolvedValue(null);
  ipc.removeWorkspace.mockReset().mockResolvedValue(null);
  ipc.listProjects.mockReset().mockResolvedValue([]);
  ipc.rescanProjects.mockReset().mockResolvedValue([]);
  ipc.onProjectsChanged.mockReset().mockResolvedValue(() => {});
  ipc.listConfigFiles.mockReset().mockResolvedValue({ entries: [], files: [] });
  ipc.readDotenv.mockReset();
  ipc.saveDotenv.mockReset();
  ipc.makeConfigPrivate.mockReset();
  ipc.newClientFile.mockReset();
  ipc.readJsonConfig.mockReset();
  ipc.saveJsonConfig.mockReset();
  ipc.listOutputs.mockReset().mockResolvedValue({ entries: [], files: [] });
  ipc.readOutput.mockReset();
  ipc.readToolPreview.mockReset().mockResolvedValue(null);
  ipc.readToolPreviewImage.mockReset();
  ipc.listWorktrees.mockReset().mockResolvedValue([]);
  ipc.worktreeDiff.mockReset();
  ipc.showOutput.mockReset().mockResolvedValue(null);
  ipc.openUrl.mockReset().mockResolvedValue(null);
  ipc.listAgentSessions.mockReset().mockResolvedValue([]);
  ipc.agentSession.mockReset();
  ipc.agentFiles.mockReset();
  ipc.saveAgentFiles.mockReset();
  ipc.createAgent.mockReset();
  ipc.deleteAgent.mockReset();
  ipc.openAgentFile.mockReset().mockResolvedValue(null);
  ipc.runRefusals.mockReset().mockResolvedValue(null);
  ipc.compareWithLastAttempt.mockReset().mockResolvedValue(null);
  ipc.agentTests.mockReset().mockResolvedValue({
    agentId: "bug-triage",
    displayFile: "~/Workspace/oxara/DevSpace/agents/bug-triage/out/tests.json",
    version: "missing",
    tests: [],
  });
  ipc.saveAgentTests.mockReset();
  ipc.estimateEvaluation.mockReset();
  ipc.startEvaluation.mockReset();
  ipc.listEvaluations.mockReset().mockResolvedValue([]);
  ipc.stopEvaluation.mockReset().mockResolvedValue(null);
  ipc.rateRun.mockReset().mockResolvedValue(null);
  ipc.evaluationView.mockReset();
  ipc.listPipelines.mockReset().mockResolvedValue([]);
  ipc.getPipeline.mockReset();
  ipc.savePipeline.mockReset();
  ipc.deletePipeline.mockReset().mockResolvedValue(null);
  ipc.startPipeline.mockReset();
  ipc.continueLanes.mockReset().mockResolvedValue(0);
  ipc.pipelineLanes.mockReset().mockResolvedValue([]);
  ipc.runQueue.mockReset().mockResolvedValue({
    limits: { agents: 3, perAccount: 2 },
    running: 0,
    queued: [],
    paused: {},
  });
  ipc.setRunLimits.mockReset().mockResolvedValue(null);
  ipc.listOrchestrators.mockReset().mockResolvedValue([]);
  ipc.startOrchestration.mockReset();
  ipc.listOrchestrations.mockReset().mockResolvedValue([]);
  ipc.getOrchestration.mockReset();
  ipc.decideOrchestrationItem.mockReset().mockResolvedValue(null);
  ipc.allowMoreOrchestration.mockReset().mockResolvedValue(null);
  ipc.stopOrchestration.mockReset().mockResolvedValue(null);
  ipc.resumeAccount.mockReset().mockResolvedValue(null);
  ipc.listPipelineRuns.mockReset().mockResolvedValue([]);
  ipc.pipelineRunView.mockReset();
  ipc.continuePipelineStep.mockReset().mockResolvedValue(null);
  ipc.startPipelineStep.mockReset();
  ipc.runReads.mockReset().mockResolvedValue(null);
  ipc.agentConnectorLines.mockReset().mockResolvedValue([]);
  ipc.decidePipelineStep.mockReset().mockResolvedValue(null);
  ipc.stopPipelineRun.mockReset().mockResolvedValue(null);
  ipc.retryPipelineStep.mockReset().mockResolvedValue(null);
  ipc.skipPipelineStep.mockReset().mockResolvedValue(null);
  ipc.duplicateAgent.mockReset();
  ipc.agentVersions.mockReset().mockResolvedValue({ current: "000000000000", versions: [] });
  ipc.agentVersionFiles.mockReset().mockResolvedValue([]);
  ipc.agentLastRun.mockReset().mockResolvedValue(null);
  ipc.pickFile.mockReset().mockResolvedValue(null);
  ipc.toolLibrary
    .mockReset()
    .mockResolvedValue({ displayDir: "~/Workspace/oxara/DevSpace/agents/tools", tools: [] });
  ipc.saveTool.mockReset();
  ipc.listClients.mockReset().mockResolvedValue({
    clients: [],
    legacy: [],
    groupingNeeded: false,
    logins: [],
    displayDir: "~/Library/Application Support/DevSpace/clients",
  });
  ipc.readLogins.mockReset();
  ipc.saveLogins.mockReset();
  ipc.readClient.mockReset();
  ipc.saveClient.mockReset();
  ipc.newClient.mockReset();
  ipc.renameClient.mockReset();
  ipc.deleteClient.mockReset().mockResolvedValue(null);
  ipc.readRepo.mockReset();
  ipc.saveRepo.mockReset();
  ipc.newRepo.mockReset();
  ipc.renameRepo.mockReset();
  ipc.moveRepo.mockReset();
  ipc.deleteRepo.mockReset().mockResolvedValue(null);
  ipc.groupingPlan.mockReset();
  ipc.groupClients.mockReset();
  ipc.clientImportPlan.mockReset();
  ipc.importClients.mockReset();
  ipc.connectorSettings.mockReset().mockResolvedValue([]);
  ipc.testClientConnector.mockReset();
  ipc.connectRepo.mockReset();
  ipc.disconnectRepo.mockReset();
  ipc.listClaudeAccounts.mockReset().mockResolvedValue({
    accounts: [],
    failover: false,
    models: [
      { value: "fable", label: "Fable (latest)" },
      { value: "opus", label: "Opus (latest)" },
      { value: "sonnet", label: "Sonnet (latest)" },
      { value: "haiku", label: "Haiku (latest)" },
      { value: "claude-opus-5-5", label: "Opus 5.5" },
    ],
    efforts: ["low", "medium", "high", "xhigh", "max"],
    displayDir: "~/Library/Application Support/DevSpace/clients/claude-accounts",
  });
  ipc.addClaudeAccount.mockReset();
  ipc.saveClaudeAccount.mockReset();
  ipc.renameClaudeAccount.mockReset();
  ipc.removeClaudeAccount.mockReset().mockResolvedValue(null);
  ipc.setClaudeFailover.mockReset().mockImplementation((on) => Promise.resolve(on));
  ipc.setClaudeDefaultAccount.mockReset();
  ipc.connectorLibrary.mockReset().mockResolvedValue([]);
  ipc.testConnector.mockReset();
  ipc.pluginItem.mockReset();
  ipc.pluginLibrary.mockReset().mockResolvedValue({
    displayFile: "~/Workspace/oxara/DevSpace/agents/plugins.json",
    plugins: [],
  });
  ipc.findPlugins.mockReset();
  ipc.addPlugin.mockReset();
  ipc.downloadPlugin.mockReset();
  ipc.checkPluginUpdate.mockReset();
  ipc.updatePlugin.mockReset();
  ipc.removePlugin.mockReset();
  ipc.listServices.mockReset().mockResolvedValue([]);
  ipc.startService.mockReset();
  ipc.stopService.mockReset().mockResolvedValue(null);
  ipc.restartService.mockReset();
  ipc.serviceLog.mockReset().mockResolvedValue("");
  ipc.onServicesChanged.mockReset().mockResolvedValue(() => {});
  ipc.listSchedules.mockReset().mockResolvedValue([]);
  ipc.saveSchedule.mockReset();
  ipc.setScheduleEnabled.mockReset();
  ipc.deleteSchedule.mockReset().mockResolvedValue(null);
  ipc.runScheduleNow.mockReset().mockResolvedValue(null);
  ipc.scheduleLog.mockReset().mockResolvedValue("");
  ipc.notificationSettings.mockReset().mockResolvedValue({ failures: true, successTools: [] });
  ipc.setNotificationSettings.mockReset().mockResolvedValue(null);
  ipc.notificationsFromApp.mockReset().mockResolvedValue(true);
  ipc.takeNavigation.mockReset().mockResolvedValue(null);
  ipc.onNavigate.mockReset().mockImplementation(async (go) => {
    navigateListeners.add(go);
    return () => navigateListeners.delete(go);
  });
  ipc.launchAtLogin.mockReset().mockResolvedValue("off");
  ipc.setLaunchAtLogin.mockReset().mockResolvedValue("on");
  ipc.openLoginItemsSettings.mockReset().mockResolvedValue(undefined);
  ipc.favourites.mockReset().mockResolvedValue([]);
  ipc.setFavourite.mockReset().mockResolvedValue(null);
  ipc.shellEnvStatus.mockReset().mockResolvedValue({
    shell: "/bin/zsh",
    path: "/opt/homebrew/bin:/usr/bin:/bin",
    error: null,
  });
  ipc.previewCommand
    .mockReset()
    .mockResolvedValue({ argv: ["./run.sh"], env: {}, fromClients: [], errors: {} });
  ipc.lastInputs.mockReset().mockResolvedValue(null);
  ipc.listParamFiles.mockReset().mockResolvedValue([]);
  ipc.startRun.mockReset();
  ipc.stopRun.mockReset().mockResolvedValue(null);
  ipc.getRun.mockReset();
  ipc.listRuns.mockReset().mockResolvedValue([]);
  ipc.runFacets.mockReset().mockResolvedValue({ tools: [], clients: [] });
  ipc.deleteRun.mockReset().mockResolvedValue(null);
  ipc.historySettings.mockReset().mockResolvedValue({
    retention: { keepDays: 90, keepPerTool: 500 },
    stats: { runs: 0, logBytes: 0 },
  });
  ipc.setRetention.mockReset().mockResolvedValue({ runsDeleted: 0, foldersDeleted: 0 });
  ipc.streamRun.mockReset().mockImplementation((id, onEvent) => {
    listeners.set(id, onEvent);
    return { started: Promise.resolve(), cancel: () => listeners.delete(id) };
  });
  ipc.sendRunInput.mockReset().mockResolvedValue(null);
  ipc.resizeRun.mockReset().mockResolvedValue(null);
  ipc.revealRunLog.mockReset().mockResolvedValue(null);
  ipc.runReport.mockReset().mockResolvedValue(null);
  ipc.homeSummary.mockReset().mockResolvedValue(makeHome());
  ipc.markRunSeen.mockReset().mockResolvedValue(false);
  ipc.markRefusalsSeen.mockReset().mockResolvedValue(false);
  // No Apps; an App's data folder and its agents' outputs are empty.
  ipc.listApps.mockReset().mockResolvedValue([]);
  ipc.readAppFile.mockReset().mockResolvedValue(null);
  ipc.writeAppFile
    .mockReset()
    .mockImplementation((_project, appId, path) =>
      Promise.resolve({ version: "v1", absPath: `/apps/${appId}/out/${path}` }),
    );
  ipc.listAppFiles.mockReset().mockResolvedValue([]);
  ipc.appFilePath
    .mockReset()
    .mockImplementation((_project, appId, path) => Promise.resolve(`/apps/${appId}/out/${path}`));
  ipc.listAgentOutputs.mockReset().mockResolvedValue([]);
  ipc.readAgentOutput.mockReset().mockResolvedValue(null);
  ipc.waitingPullRequests
    .mockReset()
    .mockResolvedValue({ repos: [], fetchedAt: "2026-11-07T09:00:00Z" });
  // A chat turn starts and waits for `emitChatEvent`.
  ipc.appChatSend
    .mockReset()
    .mockImplementation((_project, _app, _agent, chatPath, _context, _message, onEvent) => {
      chatListeners.set(chatPath, onEvent);
      return Promise.resolve(null);
    });
  ipc.appChatStop.mockReset().mockResolvedValue(true);
}
