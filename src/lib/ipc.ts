// The only place the frontend talks to Rust. Wraps the generated bindings so
// callers get plain promises that throw `IpcError` on failure (which is what
// TanStack Query expects). Mock this module in tests.
import {
  commands,
  events,
  type AppError,
  type ConfigFile_Serialize,
  type Manifest_Serialize,
  type Param_Serialize,
  type Project_Serialize,
  type Service_Serialize,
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
};

// Commands return the serialized shapes; name them plainly for the UI.
export type Project = Project_Serialize;
export type Manifest = Manifest_Serialize;
export type Tool = Tool_Serialize;
export type Param = Param_Serialize;
export type Service = Service_Serialize;
export type ConfigFile = ConfigFile_Serialize;
export type { AppError, AppInfo, CommandPart, EnumOption, Output, Workspace } from "./bindings";
