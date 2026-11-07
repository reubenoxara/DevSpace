// The only place the frontend talks to Rust. Wraps the generated bindings so
// callers get plain promises that throw `IpcError` on failure (which is what
// TanStack Query expects). Mock this module in tests.
import { Channel } from "@tauri-apps/api/core";
import {
  commands,
  events,
  type AgentChange_Serialize,
  type AgentConnector,
  type ConnectorInfo_Serialize,
  type ConnectorServiceId,
  type ConnectorWhen,
  type AgentInput_Serialize,
  type AgentInputKind,
  type FoundPlugins_Serialize,
  type PluginCandidate_Serialize,
  type PluginInfo_Serialize,
  type PluginItem_Serialize,
  type PluginScript,
  type RefusedScript,
  type RoleKind,
  type SpottedRole_Serialize,
  type PluginLibrary_Serialize,
  type PluginItemView_Serialize,
  type ItemFile_Serialize,
  type PluginUpdate,
  type PluginUse_Serialize,
  type RunRefusals_Serialize,
  type AttemptComparison_Serialize,
  type TestSet_Serialize,
  type TestCase_Serialize,
  type Estimate_Serialize,
  type Evaluation_Serialize,
  type EvaluationView_Serialize,
  type PairView_Serialize,
  type PipelineView_Serialize,
  type Orchestration_Serialize,
  type Orchestrator_Serialize,
  type Item_Serialize,
  type ItemStatus,
  type ItemKind,
  type OrchestrationStatus,
  type Orchestrates_Serialize,
  type Queue as QueueType,
  type QueuedRun as QueuedRunType,
  type RunLimits,
  type PipelineDef_Serialize,
  type PipelineRun_Serialize,
  type PipelineRunView_Serialize,
  type StepView_Serialize,
  type Preview_Serialize,
  type PreviewItem_Serialize,
  type StepState_Serialize,
  type Step_Serialize,
  type PipelineInput_Serialize,
  type Condition as ConditionType,
  type ConditionOp,
  type PipelineStatus,
  type StepStatus,
  type DecisionKind,
  type Decision_Serialize,
  type ConnectorLine_Serialize,
  type RunReads_Serialize,
  type AgentVersions,
  type VersionFile,
  type LastRun_Serialize,
  type ToolLibrary_Serialize,
  type ToolInfo_Serialize,
  type Refused_Serialize,
  type AgentDef_Serialize,
  type AgentFiles_Serialize,
  type AgentSession_Serialize,
  type AgentTemplate,
  type AgentView_Serialize,
  type CallView_Serialize,
  type SessionView_Serialize,
  type ToolView_Serialize,
  type AppError,
  type CommandPreview_Serialize,
  type ConfigEntry_Serialize,
  type ConfigFile_Serialize,
  type ConfigFileInfo_Serialize,
  type ConfigFiles_Serialize,
  type DotenvView_Serialize,
  type EnvChange,
  type EnvVar_Serialize,
  type JsonView_Serialize,
  type OutputFile_Serialize,
  type OutputTarget,
  type Outputs_Serialize,
  type ServiceInfo_Serialize,
  type ShowIn,
  type Worktree_Serialize,
  type WorktreeDiff_Serialize,
  type DiffStat_Serialize,
  type Manifest_Serialize,
  type Param_Serialize,
  type Project_Serialize,
  type NotificationSettings,
  type Run_Serialize,
  type ScheduleInput_Deserialize,
  type ScheduleView_Serialize,
  type Retention,
  type RunFilter_Deserialize,
  type RunEvent_Deserialize,
  type RunInputs_Serialize,
  type Service_Serialize,
  type ShellEnvStatus_Serialize,
  type Tool_Serialize,
  type HomeSummary_Serialize,
  type NeedsYou_Serialize,
  type ActiveRun_Serialize,
  type AccountState_Serialize,
  type ComingUp_Serialize,
  type WeekSummary_Serialize,
  type ClientList_Serialize,
  type ClientSummary_Serialize,
  type ClientView_Serialize,
  type ClientOption_Serialize,
  type RepoSummary_Serialize,
  type SourcedVar_Serialize,
  type ConnectorSettings_Serialize,
  type ClaudeAccount_Serialize,
  type ClaudeAccountList_Serialize,
  type ModelChoice,
  type AccountChanges_Deserialize,
  type RepoConnector_Serialize,
  type KeySource_Serialize,
  type ServiceLogin,
  type ValueSource,
  type ViewKind,
  type GroupChoice,
  type GroupingPlan,
  type GroupingRepo,
  type GroupingClient,
  type GroupingResult,
  type ConnectorStatus_Serialize,
  type KeyGroup_Serialize,
  type KnownKey,
  type ImportPlan_Serialize,
  type ImportTarget_Serialize,
  type ImportKey_Serialize,
  type ImportOption_Serialize,
  type ImportSource_Serialize,
  type ImportChoice_Deserialize,
  type ImportResult,
  type KeyState,
  type AppSummary_Serialize,
  type WaitingPulls_Serialize,
  type WaitingRepo_Serialize,
  type WaitingPull_Serialize,
  type ChatContext_Deserialize,
  type ChatEvent,
} from "./bindings";
import { IpcError } from "./ipc-error";

export { IpcError };

type CommandResult<T> = { status: "ok"; data: T } | { status: "error"; error: AppError };

async function unwrap<T>(result: Promise<CommandResult<T>>): Promise<T> {
  const r = await result;
  if (r.status === "error") throw new IpcError(r.error);
  return r.data;
}

/** What the run view receives: output bytes (decoded from base64) or a status change. */
export type RunStreamEvent = { kind: "output"; data: Uint8Array } | { kind: "status"; run: Run };

function decodeBase64(data: string): Uint8Array {
  const binary = atob(data);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
  return bytes;
}

export const ipc = {
  appInfo: () => unwrap(commands.appInfo()),
  listWorkspaces: () => unwrap(commands.listWorkspaces()),
  /** Opens the native folder picker; resolves to `null` when cancelled. */
  pickWorkspace: () => unwrap(commands.pickWorkspace()),
  pickFile: (title: string) => unwrap(commands.pickFile(title)),
  removeWorkspace: (id: number) => unwrap(commands.removeWorkspace(id)),
  listProjects: () => unwrap(commands.listProjects()),
  rescanProjects: () => unwrap(commands.rescanProjects()),
  /** Calls `onChange` whenever the scanned projects change. Returns an unlisten function. */
  onProjectsChanged: (onChange: () => void) => events.projectsChanged.listen(() => onChange()),

  listConfigFiles: (projectId: string) => unwrap(commands.listConfigFiles(projectId)),
  /** A dotenv file's variables; secrets come back as a hint at most, never their value. */
  readDotenv: (projectId: string, fileId: string) => unwrap(commands.readDotenv(projectId, fileId)),
  /** Fails with a `conflict` error when the file changed since `version`. */
  saveDotenv: (projectId: string, fileId: string, version: string, changes: EnvChange[]) =>
    unwrap(commands.saveDotenv(projectId, fileId, version, changes)),
  makeConfigPrivate: (projectId: string, fileId: string) =>
    unwrap(commands.makeConfigPrivate(projectId, fileId)),
  newClientFile: (projectId: string, entry: number, name: string) =>
    unwrap(commands.newClientFile(projectId, entry, name)),
  readJsonConfig: (projectId: string, fileId: string) =>
    unwrap(commands.readJsonConfig(projectId, fileId)),
  saveJsonConfig: (projectId: string, fileId: string, version: string, text: string) =>
    unwrap(commands.saveJsonConfig(projectId, fileId, version, text)),

  /** DevSpace's clients with their repos, flat repos left to group, and which logins are set. */
  listClients: () => unwrap(commands.listClients()),
  /** Your logins (`logins.env`); secrets as a hint at most. */
  readLogins: () => unwrap(commands.readLogins()),
  /** Fails with a `conflict` error when the file changed since `version`. */
  saveLogins: (version: string, changes: EnvChange[]) =>
    unwrap(commands.saveLogins(version, changes)),
  /** A client's `client.env` and its repos; secrets as a hint at most. */
  readClient: (name: string) => unwrap(commands.readClient(name)),
  /** Fails with a `conflict` error when the file changed since `version`. */
  saveClient: (name: string, version: string, changes: EnvChange[]) =>
    unwrap(commands.saveClient(name, version, changes)),
  newClient: (name: string) => unwrap(commands.newClient(name)),
  renameClient: (name: string, to: string) => unwrap(commands.renameClient(name, to)),
  /** Moves a client with no repos to the Trash. */
  deleteClient: (name: string) => unwrap(commands.deleteClient(name)),
  /** A repo's settings, with what it gets from its client and the logins; secrets as a hint at most. */
  readRepo: (name: string) => unwrap(commands.readRepo(name)),
  /** Fails with a `conflict` error when the file changed since `version`. */
  saveRepo: (name: string, version: string, changes: EnvChange[]) =>
    unwrap(commands.saveRepo(name, version, changes)),
  newRepo: (client: string, name: string) => unwrap(commands.newRepo(client, name)),
  renameRepo: (name: string, to: string) => unwrap(commands.renameRepo(name, to)),
  moveRepo: (name: string, client: string) => unwrap(commands.moveRepo(name, client)),
  /** Moves the repo's file to the Trash. */
  deleteRepo: (name: string) => unwrap(commands.deleteRepo(name)),
  /** What grouping the flat files would do (`null`: the suggested clients); changes nothing. */
  groupingPlan: (choices: GroupChoice[] | null) => unwrap(commands.groupingPlan(choices)),
  /** Fails with `conflict` when the store changed since the plan. */
  groupClients: (fingerprint: string, choices: GroupChoice[]) =>
    unwrap(commands.groupClients(fingerprint, choices)),
  /** What importing from the tools' files would do; reads them, changes nothing. */
  clientImportPlan: () => unwrap(commands.clientImportPlan()),
  /** Picks are option ids, never values. Fails with `conflict` when a file changed. */
  importClients: (version: string, choices: ImportChoice[]) =>
    unwrap(commands.importClients(version, choices)),
  /** Settings › Connectors: each service's login, reads and repos. */
  connectorSettings: () => unwrap(commands.connectorSettings()),
  /** A test read with a repo's settings in DevSpace's clients. */
  testClientConnector: (name: string, service: ConnectorServiceId) =>
    unwrap(commands.testClientConnector(name, service)),
  /** Connects a service to a repo with its settings (`repo` on the repo, `client` on its client). */
  connectRepo: (
    name: string,
    service: ConnectorServiceId,
    repo: EnvChange[],
    client: EnvChange[],
    also: string[],
  ) => unwrap(commands.connectRepo(name, service, repo, client, also)),
  /** Disconnects a service from a repo; `clear` removes its settings on the repo too. */
  disconnectRepo: (name: string, service: ConnectorServiceId, clear: boolean) =>
    unwrap(commands.disconnectRepo(name, service, clear)),

  /** Settings › Claude accounts: every account (tokens as a hint at most) and the fail-over setting. */
  listClaudeAccounts: () => unwrap(commands.listClaudeAccounts()),
  /** Adds an account with the token `claude setup-token` printed in the user's own terminal. */
  addClaudeAccount: (name: string, token: string) => unwrap(commands.addClaudeAccount(name, token)),
  /** Fields left out stay as they are. Fails with a `conflict` error when the file changed since `version`. */
  saveClaudeAccount: (name: string, version: string, changes: AccountChanges) =>
    unwrap(commands.saveClaudeAccount(name, version, changes)),
  renameClaudeAccount: (name: string, to: string) => unwrap(commands.renameClaudeAccount(name, to)),
  /** Moves the account's file and its config folder to the Trash. */
  removeClaudeAccount: (name: string) => unwrap(commands.removeClaudeAccount(name)),
  /** Turns fail-over on or off; returns the setting as saved. */
  setClaudeFailover: (on: boolean) => unwrap(commands.setClaudeFailover(on)),
  setClaudeDefaultAccount: (name: string | null) => unwrap(commands.setClaudeDefaultAccount(name)),

  listOutputs: (projectId: string) => unwrap(commands.listOutputs(projectId)),
  readOutput: (projectId: string, id: string) => unwrap(commands.readOutput(projectId, id)),
  /** What a publishing tool would publish, from the file its dry run wrote; null until written. */
  readToolPreview: (projectId: string, toolId: string) =>
    unwrap(commands.readToolPreview(projectId, toolId)),
  readToolPreviewImage: (projectId: string, toolId: string, image: string) =>
    unwrap(commands.readToolPreviewImage(projectId, toolId, image)),
  listWorktrees: (projectId: string) => unwrap(commands.listWorktrees(projectId)),
  worktreeDiff: (projectId: string, id: string) => unwrap(commands.worktreeDiff(projectId, id)),
  /** Shows an output file or worktree in Finder, or opens it in its default app. */
  showOutput: (projectId: string, target: OutputTarget, id: string, showIn: ShowIn) =>
    unwrap(commands.showOutput(projectId, target, id, showIn)),
  /** Opens a web link in the default browser. */
  openUrl: (url: string) => unwrap(commands.openUrl(url)),

  /** The project's agent sessions, newest first; only `runId`'s when given. Summaries only, no log text. */
  listAgentSessions: (projectId: string, runId?: string) =>
    unwrap(commands.listAgentSessions(projectId, runId ?? null)),
  /** One session for the Agent view, its log's text with secrets masked. */
  agentSession: (projectId: string, id: string) => unwrap(commands.agentSession(projectId, id)),
  agentFiles: (projectId: string, agentId: string) =>
    unwrap(commands.agentFiles(projectId, agentId)),
  saveAgentFiles: (projectId: string, agentId: string, changes: AgentChange[]) =>
    unwrap(commands.saveAgentFiles(projectId, agentId, changes)),
  createAgent: (projectId: string, agentId: string, name: string, template: AgentTemplate) =>
    unwrap(commands.createAgent(projectId, agentId, name, template)),
  deleteAgent: (projectId: string, agentId: string) =>
    unwrap(commands.deleteAgent(projectId, agentId)),
  openAgentFile: (projectId: string, agentId: string, path: string, reveal: boolean) =>
    unwrap(commands.openAgentFile(projectId, agentId, path, reveal)),
  runRefusals: (id: string) => unwrap(commands.runRefusals(id)),
  compareWithLastAttempt: (runId: string) => unwrap(commands.compareWithLastAttempt(runId)),
  agentTests: (projectId: string, agentId: string) =>
    unwrap(commands.agentTests(projectId, agentId)),
  saveAgentTests: (projectId: string, agentId: string, version: string, tests: TestCase[]) =>
    unwrap(commands.saveAgentTests(projectId, agentId, version, tests)),
  estimateEvaluation: (projectId: string, agentId: string, agents: string[], testIds: string[]) =>
    unwrap(commands.estimateEvaluation(projectId, agentId, agents, testIds)),
  startEvaluation: (
    projectId: string,
    agentId: string,
    agents: string[],
    testIds: string[],
    concurrency: number,
  ) => unwrap(commands.startEvaluation(projectId, agentId, agents, testIds, concurrency)),
  listEvaluations: (projectId: string, agentId: string) =>
    unwrap(commands.listEvaluations(projectId, agentId)),
  stopEvaluation: (id: string) => unwrap(commands.stopEvaluation(id)),
  rateRun: (evaluationId: string, runId: string, score: number, note: string | null) =>
    unwrap(commands.rateRun(evaluationId, runId, score, note)),
  evaluationView: (id: string) => unwrap(commands.evaluationView(id)),
  listPipelines: () => unwrap(commands.listPipelines()),
  getPipeline: (id: string) => unwrap(commands.getPipeline(id)),
  savePipeline: (id: string | null, def: PipelineDef, version: string | null) =>
    unwrap(commands.savePipeline(id, def, version)),
  deletePipeline: (id: string) => unwrap(commands.deletePipeline(id)),
  startPipeline: (id: string, inputs: Record<string, string>, lanes: string | null) =>
    unwrap(commands.startPipeline(id, inputs, lanes)),
  continueLanes: (batchId: string) => unwrap(commands.continueLanes(batchId)),
  pipelineLanes: (batchId: string) => unwrap(commands.pipelineLanes(batchId)),
  runQueue: () => unwrap(commands.runQueue()),
  listOrchestrators: () => unwrap(commands.listOrchestrators()),
  startOrchestration: (projectId: string, agentId: string, inputs: RunInputs) =>
    unwrap(commands.startOrchestration(projectId, agentId, inputs)),
  listOrchestrations: () => unwrap(commands.listOrchestrations()),
  getOrchestration: (id: string) => unwrap(commands.getOrchestration(id)),
  decideOrchestrationItem: (
    id: string,
    position: number,
    approve: boolean,
    answer: string | null,
  ) => unwrap(commands.decideOrchestrationItem(id, position, approve, answer)),
  allowMoreOrchestration: (id: string) => unwrap(commands.allowMoreOrchestration(id)),
  stopOrchestration: (id: string) => unwrap(commands.stopOrchestration(id)),
  setRunLimits: (limits: RunLimits) => unwrap(commands.setRunLimits(limits)),
  resumeAccount: (account: string) => unwrap(commands.resumeAccount(account)),
  listPipelineRuns: (pipelineId: string | null) => unwrap(commands.listPipelineRuns(pipelineId)),
  pipelineRunView: (id: string) => unwrap(commands.pipelineRunView(id)),
  /** Runs one step on its own, with its earlier steps' last outputs. */
  startPipelineStep: (id: string, stepId: string, inputs: Record<string, string>) =>
    unwrap(commands.startPipelineStep(id, stepId, inputs)),
  continuePipelineStep: (runId: string, stepId: string) =>
    unwrap(commands.continuePipelineStep(runId, stepId)),
  /** Approve, or Request changes with feedback, on a step waiting for review. */
  decidePipelineStep: (
    runId: string,
    stepId: string,
    decision: DecisionKind,
    feedback: string | null,
  ) => unwrap(commands.decidePipelineStep(runId, stepId, decision, feedback)),
  stopPipelineRun: (runId: string) => unwrap(commands.stopPipelineRun(runId)),
  retryPipelineStep: (runId: string, stepId: string) =>
    unwrap(commands.retryPipelineStep(runId, stepId)),
  skipPipelineStep: (runId: string, stepId: string) =>
    unwrap(commands.skipPipelineStep(runId, stepId)),
  duplicateAgent: (projectId: string, agentId: string, newId: string, name: string) =>
    unwrap(commands.duplicateAgent(projectId, agentId, newId, name)),
  agentVersions: (projectId: string, agentId: string) =>
    unwrap(commands.agentVersions(projectId, agentId)),
  agentVersionFiles: (agentId: string, hash: string) =>
    unwrap(commands.agentVersionFiles(agentId, hash)),
  agentLastRun: (projectId: string, agentId: string) =>
    unwrap(commands.agentLastRun(projectId, agentId)),
  toolLibrary: (projectId: string) => unwrap(commands.toolLibrary(projectId)),
  connectorLibrary: (projectId: string) => unwrap(commands.connectorLibrary(projectId)),
  testConnector: (projectId: string, service: ConnectorServiceId, client: string) =>
    unwrap(commands.testConnector(projectId, service, client)),
  saveTool: (projectId: string, file: string, version: string, text: string | null) =>
    unwrap(commands.saveTool(projectId, file, version, text)),
  pluginLibrary: (projectId: string) => unwrap(commands.pluginLibrary(projectId)),
  /** A downloaded plugin's skill, sub-agent or command (`skills/tdd`), with its files to read. */
  pluginItem: (projectId: string, name: string, id: string) =>
    unwrap(commands.pluginItem(projectId, name, id)),
  findPlugins: (repo: string) => unwrap(commands.findPlugins(repo)),
  addPlugin: (projectId: string, repo: string, name: string) =>
    unwrap(commands.addPlugin(projectId, repo, name)),
  downloadPlugin: (projectId: string, name: string) =>
    unwrap(commands.downloadPlugin(projectId, name)),
  checkPluginUpdate: (projectId: string, name: string) =>
    unwrap(commands.checkPluginUpdate(projectId, name)),
  updatePlugin: (projectId: string, name: string, commit: string) =>
    unwrap(commands.updatePlugin(projectId, name, commit)),
  removePlugin: (projectId: string, name: string) => unwrap(commands.removePlugin(projectId, name)),

  listServices: (projectId: string) => unwrap(commands.listServices(projectId)),
  startService: (projectId: string, serviceId: string) =>
    unwrap(commands.startService(projectId, serviceId)),
  stopService: (projectId: string, serviceId: string) =>
    unwrap(commands.stopService(projectId, serviceId)),
  restartService: (projectId: string, serviceId: string) =>
    unwrap(commands.restartService(projectId, serviceId)),
  serviceLog: (projectId: string, serviceId: string) => commands.serviceLog(projectId, serviceId),
  /** Calls `onChange` when any service starts, becomes ready or stops. Returns an unlisten function. */
  onServicesChanged: (onChange: () => void) => events.servicesChanged.listen(() => onChange()),

  listSchedules: (filter: { projectId?: string; toolId?: string; pipelineId?: string } = {}) =>
    unwrap(
      commands.listSchedules(
        filter.projectId ?? null,
        filter.toolId ?? null,
        filter.pipelineId ?? null,
      ),
    ),
  /** Creates (no `id`) or updates a schedule and its LaunchAgent. */
  saveSchedule: (input: ScheduleInput) => unwrap(commands.saveSchedule(input)),
  setScheduleEnabled: (id: string, enabled: boolean) =>
    unwrap(commands.setScheduleEnabled(id, enabled)),
  deleteSchedule: (id: string) => unwrap(commands.deleteSchedule(id)),
  /** Fires the schedule through launchd now; its run shows up a moment later. */
  runScheduleNow: (id: string) => unwrap(commands.runScheduleNow(id)),
  scheduleLog: (id: string) => unwrap(commands.scheduleLog(id)),

  notificationSettings: () => unwrap(commands.notificationSettings()),
  setNotificationSettings: (settings: NotificationSettings) =>
    unwrap(commands.setNotificationSettings(settings)),
  /** True in a bundled DevSpace.app; the dev build notifies through Script Editor. */
  notificationsFromApp: () => commands.notificationsFromApp(),
  /** A page a notification click or the menu bar asked for before the page loaded. */
  takeNavigation: () => commands.takeNavigation(),
  /** Calls `go` with a path to show, e.g. `/runs/<id>`. Returns an unlisten function. */
  onNavigate: (go: (path: string) => void) => events.navigate.listen((e) => go(e.payload.path)),
  /** Whether DevSpace is under Login Items → Open at Login; `unavailable` outside an installed app. */
  launchAtLogin: () => commands.launchAtLogin(),
  setLaunchAtLogin: (on: boolean) => unwrap(commands.setLaunchAtLogin(on)),
  openLoginItemsSettings: () => commands.openLoginItemsSettings(),
  /** Tools in the menu bar, as `project/tool`. */
  favourites: () => unwrap(commands.favourites()),
  setFavourite: (projectId: string, toolId: string, on: boolean) =>
    unwrap(commands.setFavourite(projectId, toolId, on)),

  shellEnvStatus: (refresh: boolean) => commands.shellEnvStatus(refresh),
  previewCommand: (projectId: string, toolId: string, inputs: RunInputs) =>
    unwrap(commands.previewCommand(projectId, toolId, inputs)),
  lastInputs: (projectId: string, toolId: string) =>
    unwrap(commands.lastInputs(projectId, toolId)) as Promise<RunInputs | null>,
  listParamFiles: (projectId: string, toolId: string, param: string) =>
    unwrap(commands.listParamFiles(projectId, toolId, param)),
  startRun: (projectId: string, toolId: string, inputs: RunInputs, confirmed: boolean) =>
    unwrap(commands.startRun(projectId, toolId, inputs, confirmed)),
  stopRun: (id: string) => unwrap(commands.stopRun(id)),
  getRun: (id: string) => unwrap(commands.getRun(id)),
  /** Newest first; set `filter.before` to the last run of a page for the next one. */
  listRuns: (filter: RunFilter, limit: number) => unwrap(commands.listRuns(filter, limit)),
  runFacets: (projectId?: string) => unwrap(commands.runFacets(projectId ?? null)),
  /** Deletes a finished run and its log folder. */
  deleteRun: (id: string) => unwrap(commands.deleteRun(id)),
  historySettings: () => unwrap(commands.historySettings()),
  /** Saves the retention setting and deletes what it no longer keeps. */
  setRetention: (retention: Retention) => unwrap(commands.setRetention(retention)),
  /**
   * Streams a run's log from the start, then new output and status changes,
   * until the run has ended. Call the returned `cancel` when the view closes.
   */
  streamRun: (id: string, onEvent: (event: RunStreamEvent) => void) => {
    let cancelled = false;
    const channel = new Channel<RunEvent_Deserialize>();
    channel.onmessage = (event) => {
      if (cancelled) return;
      onEvent(
        event.kind === "output"
          ? { kind: "output", data: decodeBase64(event.data) }
          : // Rust sends the serialized run, with every field present.
            { kind: "status", run: event.run as Run },
      );
    };
    const token = unwrap(commands.streamRun(id, channel));
    return {
      started: token.then(() => undefined),
      cancel: () => {
        cancelled = true;
        void token.then((t) => commands.cancelStream(t)).catch(() => {});
      },
    };
  },
  sendRunInput: (id: string, data: string) => unwrap(commands.sendRunInput(id, data)),
  resizeRun: (id: string, cols: number, rows: number) => unwrap(commands.resizeRun(id, cols, rows)),
  revealRunLog: (id: string) => unwrap(commands.revealRunLog(id)),
  runReport: (id: string) => unwrap(commands.runReport(id)),
  /** What a runner agent's connectors did in a run, if it kept a record. */
  runReads: (id: string) => unwrap(commands.runReads(id)),
  /** What each service a runner agent uses reads from for this repo. */
  agentConnectorLines: (projectId: string, agentId: string, client: string) =>
    unwrap(commands.agentConnectorLines(projectId, agentId, client)),

  /** Everything Home shows: what needs the user, what runs, the accounts, today and this week. */
  homeSummary: () => unwrap(commands.homeSummary()),
  /** The run's page showed it finished; false if it was already marked or is still going. */
  markRunSeen: (id: string) => unwrap(commands.markRunSeen(id)),
  /** The run's Refused tab was opened. */
  markRefusalsSeen: (id: string) => unwrap(commands.markRefusalsSeen(id)),

  /** Every App the manifests' `apps` globs find, with what's wrong with each. */
  listApps: () => unwrap(commands.listApps()),
  /** A text file in the App's data folder; `null` when there's none. */
  readAppFile: (projectId: string, appId: string, path: string) =>
    unwrap(commands.readAppFile(projectId, appId, path)),
  /** With a `version`, a changed file is a `conflict` error; `null` creates or overwrites. */
  writeAppFile: (
    projectId: string,
    appId: string,
    path: string,
    text: string,
    version: string | null,
  ) => unwrap(commands.writeAppFile(projectId, appId, path, text, version)),
  /** A folder in the App's data folder (`""` for the folder itself); none when it isn't there. */
  listAppFiles: (projectId: string, appId: string, dir: string) =>
    unwrap(commands.listAppFiles(projectId, appId, dir)),
  /** A file's absolute path in the App's data folder, to give it to a run. */
  appFilePath: (projectId: string, appId: string, path: string) =>
    unwrap(commands.appFilePath(projectId, appId, path)),
  /** A folder under one of the App's agents' `reports/` or `pulls/`. */
  listAgentOutputs: (projectId: string, appId: string, agentId: string, dir: string) =>
    unwrap(commands.listAgentOutputs(projectId, appId, agentId, dir)),
  /** A file under one of the App's agents' `reports/` or `pulls/`; `null` when there's none. */
  readAgentOutput: (projectId: string, appId: string, agentId: string, path: string) =>
    unwrap(commands.readAgentOutput(projectId, appId, agentId, path)),
  /**
   * Open PRs waiting on your review (requested or assigned) in every repo of DevSpace's
   * clients with a GitHub `origin`, read with your own `gh`. Kept for 5 minutes; `refresh`
   * reads again. A repo that can't be read says why in its `error`.
   */
  waitingPullRequests: (refresh: boolean) => unwrap(commands.waitingPullRequests(refresh)),
  /**
   * Asks Claude about a suggested comment: one turn of the chat in the App's data folder at
   * `chatPath` (`chats/…/<id>.json`), read-only, with the runner's guardrails. Resolves once
   * the question is saved and Claude has started; the answer streams to `onEvent` (`text`
   * deltas, then `done` or `error`). Refused while the chat has a turn going.
   */
  appChatSend: (
    projectId: string,
    appId: string,
    agentId: string,
    chatPath: string,
    context: ChatContext,
    message: string,
    onEvent: (event: ChatEvent) => void,
  ) => {
    const channel = new Channel<ChatEvent>();
    channel.onmessage = onEvent;
    return unwrap(
      commands.appChatSend(projectId, appId, agentId, chatPath, context, message, channel),
    );
  },
  /** Stops the chat's turn; `false` when none was going. */
  appChatStop: (projectId: string, appId: string, chatPath: string) =>
    unwrap(commands.appChatStop(projectId, appId, chatPath)),
};

// Commands return the serialized shapes; name them plainly for the UI.
export type Project = Project_Serialize;
export type Manifest = Manifest_Serialize;
export type Tool = Tool_Serialize;
export type Param = Param_Serialize;
export type Service = Service_Serialize;
export type ConfigFile = ConfigFile_Serialize;
export type ConfigFiles = ConfigFiles_Serialize;
export type ConfigEntry = ConfigEntry_Serialize;
export type ConfigFileInfo = ConfigFileInfo_Serialize;
export type DotenvView = DotenvView_Serialize;
export type EnvVar = EnvVar_Serialize;
export type ClientList = ClientList_Serialize;
export type ClientSummary = ClientSummary_Serialize;
export type ClientView = ClientView_Serialize;
export type ClientOption = ClientOption_Serialize;
export type RepoSummary = RepoSummary_Serialize;
export type SourcedVar = SourcedVar_Serialize;
export type ConnectorSettings = ConnectorSettings_Serialize;
export type ClaudeAccount = ClaudeAccount_Serialize;
export type ClaudeAccountList = ClaudeAccountList_Serialize;
export type { ModelChoice };
export type AccountChanges = AccountChanges_Deserialize;
export type RepoConnector = RepoConnector_Serialize;
export type KeySource = KeySource_Serialize;
export type {
  ServiceLogin,
  ValueSource,
  ViewKind,
  GroupChoice,
  GroupingPlan,
  GroupingRepo,
  GroupingClient,
  GroupingResult,
};
export type ImportPlan = ImportPlan_Serialize;
export type ImportTarget = ImportTarget_Serialize;
export type ImportKey = ImportKey_Serialize;
export type ImportOption = ImportOption_Serialize;
export type ImportSource = ImportSource_Serialize;
export type ImportChoice = ImportChoice_Deserialize;
export type ConnectorStatus = ConnectorStatus_Serialize;
export type KeyGroup = KeyGroup_Serialize;
export type { KnownKey, ImportResult, KeyState };
export type JsonView = JsonView_Serialize;
export type Outputs = Outputs_Serialize;
export type OutputFile = OutputFile_Serialize;
export type Worktree = Worktree_Serialize;
export type WorktreeDiff = WorktreeDiff_Serialize;
export type DiffStat = DiffStat_Serialize;
export type ServiceInfo = ServiceInfo_Serialize;
export type AgentSession = AgentSession_Serialize;
export type AgentFiles = AgentFiles_Serialize;
export type AgentDef = AgentDef_Serialize;
export type AgentChange = AgentChange_Serialize;
export type { AgentConnector, AgentInputKind, ConnectorServiceId, ConnectorWhen, PluginUpdate };
export type ConnectorInfo = ConnectorInfo_Serialize;
export type AgentInput = AgentInput_Serialize;
export type PluginLibrary = PluginLibrary_Serialize;
export type PluginItemView = PluginItemView_Serialize;
export type ItemFile = ItemFile_Serialize;
export type PluginInfo = PluginInfo_Serialize;
export type PluginItem = PluginItem_Serialize;
export type { PluginScript, RefusedScript };
export type SpottedRole = SpottedRole_Serialize;
export type { RoleKind };
export type PluginCandidate = PluginCandidate_Serialize;
export type FoundPlugins = FoundPlugins_Serialize;
export type PluginUse = PluginUse_Serialize;
export type RunRefusals = RunRefusals_Serialize;
export type AttemptComparison = AttemptComparison_Serialize;
export type TestSet = TestSet_Serialize;
export type TestCase = TestCase_Serialize;
export type Estimate = Estimate_Serialize;
export type Evaluation = Evaluation_Serialize;
export type EvaluationView = EvaluationView_Serialize;
export type PairView = PairView_Serialize;
export type PipelineView = PipelineView_Serialize;
export type Queue = QueueType;
export type Orchestration = Orchestration_Serialize;
export type Orchestrator = Orchestrator_Serialize;
export type OrchestrationItem = Item_Serialize;
export type Orchestrates = Orchestrates_Serialize;
export type { ItemStatus, ItemKind, OrchestrationStatus };
export type QueuedRun = QueuedRunType;
export type { RunLimits };
export type PipelineDef = PipelineDef_Serialize;
export type PipelineRun = PipelineRun_Serialize;
export type PipelineRunView = PipelineRunView_Serialize;
export type PipelineStepView = StepView_Serialize;
export type ToolPreview = Preview_Serialize;
export type ToolPreviewItem = PreviewItem_Serialize;
export type StepState = StepState_Serialize;
export type PipelineStep = Step_Serialize;
export type PipelineInput = PipelineInput_Serialize;
export type Condition = ConditionType;
export type { ConditionOp, PipelineStatus, StepStatus, DecisionKind };
export type PipelineDecision = Decision_Serialize;
export type ConnectorLine = ConnectorLine_Serialize;
export type RunReads = RunReads_Serialize;
export type { AgentVersions, VersionFile };
export type LastRun = LastRun_Serialize;
export type ToolLibrary = ToolLibrary_Serialize;
export type ToolInfo = ToolInfo_Serialize;
export type Refused = Refused_Serialize;
export type SessionView = SessionView_Serialize;
export type AgentView = AgentView_Serialize;
export type CallView = CallView_Serialize;
export type ToolView = ToolView_Serialize;
export type Run = Run_Serialize;
export type RunInputs = RunInputs_Serialize;
export type RunFilter = RunFilter_Deserialize;
export type ScheduleInput = ScheduleInput_Deserialize;
export type ScheduleView = ScheduleView_Serialize;
export type Schedule = ScheduleView_Serialize["schedule"];
export type CommandPreview = CommandPreview_Serialize;
export type ShellEnvStatus = ShellEnvStatus_Serialize;
export type HomeSummary = HomeSummary_Serialize;
export type NeedsYou = NeedsYou_Serialize;
export type ActiveRun = ActiveRun_Serialize;
export type AccountState = AccountState_Serialize;
export type ComingUp = ComingUp_Serialize;
export type WeekSummary = WeekSummary_Serialize;
export type AppSummary = AppSummary_Serialize;
export type { AppAgent, AppTool, AppFileText, AppFileSaved, AppFileEntry } from "./bindings";
export type WaitingPulls = WaitingPulls_Serialize;
export type WaitingRepo = WaitingRepo_Serialize;
export type WaitingPull = WaitingPull_Serialize;
export type ChatContext = ChatContext_Deserialize;
export type { ChatEvent };
export type { PullReason } from "./bindings";
export type {
  AppError,
  DeletedAgent,
  AgentState,
  AppInfo,
  BreakdownView,
  CleanupReport,
  CommandPart,
  EnvChange,
  EnumOption,
  HistorySettings,
  HomeAction,
  HomeSetup,
  InputValue,
  NeedKind,
  Output,
  OutputContent,
  OutputEntry,
  OutputKind,
  OutputTarget,
  LoginStatus,
  NotificationSettings,
  ServiceStatus,
  Shape,
  ShowIn,
  Retention,
  RunCursor,
  AgentFile,
  AgentTemplate,
  Guardrail,
  RunFacets,
  RunReport,
  RunStatus,
  ToolFacet,
  Trigger,
  Workspace,
} from "./bindings";
