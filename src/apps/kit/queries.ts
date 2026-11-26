// The App kit's IPC hooks: an App's own data folder, its agents' outputs, and
// starting and watching its runs. Nothing here knows about any one App.
import { useEffect, useRef } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  ipc,
  IpcError,
  type AppFileSaved,
  type AppSummary,
  type Run,
  type RunInputs,
  type RunStatus,
} from "@/lib/ipc";
import { isActive } from "@/features/runs/queries";

/** A tool an App runs: one of its agents' tools, or one of its `tools`. */
export type ToolRef = { projectId: string; toolId: string };

type AppId = Pick<AppSummary, "projectId" | "id">;

export const appKeys = {
  // Under "projects", so a manifest change (which re-reads projects) re-reads Apps too.
  list: ["projects", "apps"] as const,
  data: (app: AppId) => ["apps", app.projectId, app.id] as const,
  file: (app: AppId, path: string) => ["apps", app.projectId, app.id, "file", path] as const,
  files: (app: AppId, dir: string) => ["apps", app.projectId, app.id, "files", dir] as const,
  agentFile: (app: AppId, agent: string, path: string) =>
    ["apps", app.projectId, app.id, "agent", agent, "file", path] as const,
  agentFiles: (app: AppId, agent: string, dir: string) =>
    ["apps", app.projectId, app.id, "agent", agent, "files", dir] as const,
  agentPath: (app: AppId, agent: string, path: string) =>
    ["apps", app.projectId, app.id, "agent", agent, "path", path] as const,
  // Under "runs", so starting any run re-reads them.
  runs: (tool: ToolRef, filter: RunsOptions) =>
    [
      "runs",
      "app",
      tool.projectId,
      tool.toolId,
      filter.statuses ?? [],
      filter.search ?? null,
    ] as const,
};

/** Every App, with its problems. */
export function useApps() {
  return useQuery({ queryKey: appKeys.list, queryFn: ipc.listApps });
}

/** One App by id (the folder's name), as the URL names it. */
export function useApp(id: string | undefined) {
  const query = useApps();
  return { ...query, app: query.data?.find((a) => a.id === id) };
}

/** The tool `start_run` takes for one of the App's agents. */
export function agentTool(app: AppSummary, agentId: string): ToolRef | null {
  const agent = app.agents.find((a) => a.id === agentId);
  return agent ? { projectId: app.projectId, toolId: agent.toolId } : null;
}

/** One of the App's `tools`, named `project/tool`. */
export function appTool(app: AppSummary, name: string): ToolRef | null {
  const [projectId, toolId] = name.split("/", 2);
  const tool = app.tools.find((t) => t.projectId === projectId && t.toolId === toolId);
  return tool ? { projectId: tool.projectId, toolId: tool.toolId } : null;
}

/** Whether the App may start this tool: its agents' and its own tools only. */
export function appRuns(app: AppSummary, tool: ToolRef): boolean {
  return (
    (tool.projectId === app.projectId && app.agents.some((a) => a.toolId === tool.toolId)) ||
    app.tools.some((t) => t.projectId === tool.projectId && t.toolId === tool.toolId)
  );
}

/** A text file in the App's data folder; `null` when there's none. */
export function useAppFile(app: AppId, path: string, enabled = true) {
  return useQuery({
    queryKey: appKeys.file(app, path),
    queryFn: () => ipc.readAppFile(app.projectId, app.id, path),
    enabled,
  });
}

/** A folder in the App's data folder (`""` for the folder itself). */
export function useAppFiles(app: AppId, dir: string) {
  return useQuery({
    queryKey: appKeys.files(app, dir),
    queryFn: () => ipc.listAppFiles(app.projectId, app.id, dir),
  });
}

/** What a write that found the file changed since it was read says. */
export const CONFLICT_MESSAGE = "Changed since this was opened: open it again.";

/** A write that found the file changed since it was read. */
export class AppFileConflict extends Error {
  constructor() {
    super(CONFLICT_MESSAGE);
    this.name = "AppFileConflict";
  }
}

export type AppFileWrite = { path: string; text: string; version: string | null };

/**
 * Writes a file in the App's data folder. With the `version` it was read at,
 * a file that changed since fails with `AppFileConflict`; `null` creates or
 * overwrites it.
 */
export function useWriteAppFile(app: AppId) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: async ({ path, text, version }: AppFileWrite): Promise<AppFileSaved> => {
      try {
        return await ipc.writeAppFile(app.projectId, app.id, path, text, version);
      } catch (err) {
        if (err instanceof IpcError && err.error.kind === "conflict") throw new AppFileConflict();
        throw err;
      }
    },
    onSuccess: (saved, { path, text }) => {
      client.setQueryData(appKeys.file(app, path), { text, version: saved.version });
      void client.invalidateQueries({ queryKey: [...appKeys.data(app), "files"] });
    },
  });
}

/** A folder under one of the App's agents' `reports/` or `pulls/`. */
export function useAgentOutputs(app: AppId, agentId: string, dir: string) {
  return useQuery({
    queryKey: appKeys.agentFiles(app, agentId, dir),
    queryFn: () => ipc.listAgentOutputs(app.projectId, app.id, agentId, dir),
  });
}

/** A file under one of the App's agents' `reports/` or `pulls/`; `null` when there's none. */
export function useAgentOutput(app: AppId, agentId: string, path: string, enabled = true) {
  return useQuery({
    queryKey: appKeys.agentFile(app, agentId, path),
    queryFn: () => ipc.readAgentOutput(app.projectId, app.id, agentId, path),
    enabled,
  });
}

/**
 * A file's absolute path under one of the App's agents' `reports/` or `pulls/`,
 * read ahead so a click can copy it at once: WebKit only lets a page write to
 * the clipboard while the click is still going.
 */
export function useAgentOutputPath(app: AppId, agentId: string, path: string) {
  return useQuery({
    queryKey: appKeys.agentPath(app, agentId, path),
    queryFn: () => ipc.agentOutputPath(app.projectId, app.id, agentId, path),
    staleTime: Infinity,
  });
}

export type RunsOptions = {
  /** Only runs with these statuses; all when empty. */
  statuses?: RunStatus[];
  /** Text such as a ticket key, matched against the runs' inputs. */
  search?: string;
};

/** How many of a tool's runs an App lists. */
export const APP_RUNS_LIMIT = 100;

/**
 * A tool's runs, newest first, as the Runs page lists them. Re-read every 5 s
 * while any is queued or running, as Home is. When one ends while they're
 * shown, the App's data and its agents' outputs are re-read, and `onFinish`
 * is called with it.
 */
export function useAppRuns(
  app: AppId,
  tool: ToolRef | null,
  options: RunsOptions & { onFinish?: (run: Run) => void } = {},
) {
  const client = useQueryClient();
  const { onFinish, ...filter } = options;
  const finished = useRef(onFinish);
  useEffect(() => {
    finished.current = onFinish;
  });
  const key = tool ? appKeys.runs(tool, filter) : ["runs", "app", "none"];
  return useQuery({
    queryKey: key,
    queryFn: async () => {
      if (!tool) return [];
      const before = client.getQueryData<Run[]>(key);
      const runs = await ipc.listRuns(
        {
          projectId: tool.projectId,
          toolId: tool.toolId,
          statuses: filter.statuses ?? [],
          search: filter.search ?? null,
        },
        APP_RUNS_LIMIT,
      );
      // Ended since the last read: going then, or new and already over.
      const seen = new Map((before ?? []).map((r) => [r.id, isActive(r)]));
      const ended = before ? runs.filter((r) => !isActive(r) && (seen.get(r.id) ?? true)) : [];
      if (ended.length > 0) {
        void client.invalidateQueries({ queryKey: appKeys.data(app) });
        for (const run of ended) finished.current?.(run);
      }
      return runs;
    },
    enabled: !!tool,
    refetchInterval: (query) => (query.state.data?.some(isActive) ? 5000 : false),
  });
}

export type StartAppRun = {
  tool: ToolRef;
  /** As the Run form sends them: params and env inputs by name, booleans as `true`/`false`. */
  inputs: RunInputs;
  /** The tool's `confirm` warning was shown and accepted. */
  confirmed?: boolean;
};

/**
 * Starts one of the App's agents or tools through the Run form's rules and
 * the queue. Its run is a normal run, in Runs and on Home.
 */
export function useStartAppRun(app: AppSummary) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({ tool, inputs, confirmed = false }: StartAppRun) => {
      if (!appRuns(app, tool)) {
        throw new Error(`${app.name} doesn't run ${tool.projectId}/${tool.toolId}.`);
      }
      return ipc.startRun(tool.projectId, tool.toolId, inputs, confirmed);
    },
    onSuccess: () =>
      Promise.all([
        client.invalidateQueries({ queryKey: ["runs"] }),
        client.invalidateQueries({ queryKey: ["home"] }),
      ]),
  });
}

/** The run form's messages for inputs that don't fit, from a failed start; `null` for other errors. */
export function inputErrors(err: unknown): Record<string, string> | null {
  return err instanceof IpcError && err.error.kind === "invalidInputs"
    ? (err.error.message as Record<string, string>)
    : null;
}
