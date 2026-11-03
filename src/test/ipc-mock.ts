// Stand-in for `@/lib/ipc`. In a test file:
//   vi.mock("@/lib/ipc", () => import("@/test/ipc-mock"));
//   beforeEach(resetIpc);
// then set responses with `vi.mocked(ipc.listProjects).mockResolvedValue(…)`.
import { vi } from "vitest";
import type { AppInfo, Project, Workspace } from "@/lib/ipc";

export { IpcError } from "@/lib/ipc-error";

export const ipc = {
  appInfo: vi.fn<() => Promise<AppInfo>>(),
  listWorkspaces: vi.fn<() => Promise<Workspace[]>>(),
  pickWorkspace: vi.fn<() => Promise<Workspace | null>>(),
  removeWorkspace: vi.fn<(id: number) => Promise<null>>(),
  listProjects: vi.fn<() => Promise<Project[]>>(),
  rescanProjects: vi.fn<() => Promise<Project[]>>(),
  onProjectsChanged: vi.fn<(onChange: () => void) => Promise<() => void>>(),
};

export const appInfo: AppInfo = {
  version: "0.1.0",
  dataDir: "/Users/test/Library/Application Support/DevSpace",
  dbPath: "/Users/test/Library/Application Support/DevSpace/devspace.db",
  schemaVersion: 2,
};

/** Resets every mock to an empty app: no workspaces, no projects. */
export function resetIpc() {
  ipc.appInfo.mockReset().mockResolvedValue(appInfo);
  ipc.listWorkspaces.mockReset().mockResolvedValue([]);
  ipc.pickWorkspace.mockReset().mockResolvedValue(null);
  ipc.removeWorkspace.mockReset().mockResolvedValue(null);
  ipc.listProjects.mockReset().mockResolvedValue([]);
  ipc.rescanProjects.mockReset().mockResolvedValue([]);
  ipc.onProjectsChanged.mockReset().mockResolvedValue(() => {});
}
