// The only place the frontend talks to Rust. Wraps the generated bindings so
// callers get plain promises that throw `IpcError` on failure (which is what
// TanStack Query expects). Mock this module in tests.
import { Channel } from "@tauri-apps/api/core";
import {
  commands,
  events,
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
  type Manifest_Serialize,
  type Param_Serialize,
  type Project_Serialize,
  type Run_Serialize,
  type Retention,
  type RunFilter_Deserialize,
  type RunEvent_Deserialize,
  type RunInputs_Serialize,
  type Service_Serialize,
  type ShellEnvStatus_Serialize,
  type Tool_Serialize,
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
export type JsonView = JsonView_Serialize;
export type Run = Run_Serialize;
export type RunInputs = RunInputs_Serialize;
export type RunFilter = RunFilter_Deserialize;
export type CommandPreview = CommandPreview_Serialize;
export type ShellEnvStatus = ShellEnvStatus_Serialize;
export type {
  AppError,
  AppInfo,
  CleanupReport,
  CommandPart,
  EnvChange,
  EnumOption,
  HistorySettings,
  InputValue,
  Output,
  Retention,
  RunCursor,
  RunFacets,
  RunStatus,
  ToolFacet,
  Trigger,
  Workspace,
} from "./bindings";
