/**
 * Shared TanStack Query hooks for what several features read over IPC (app info, workspaces,
 * projects), and the listener that re-reads projects on `ProjectsChanged`. Feature-only queries
 * live in each feature's own `queries.ts`.
 */
import { useEffect } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ipc } from "./ipc";

export const queryKeys = {
  appInfo: ["appInfo"] as const,
  workspaces: ["workspaces"] as const,
  projects: ["projects"] as const,
};

export function useAppInfo() {
  return useQuery({ queryKey: queryKeys.appInfo, queryFn: ipc.appInfo, staleTime: Infinity });
}

export function useWorkspaces() {
  return useQuery({ queryKey: queryKeys.workspaces, queryFn: ipc.listWorkspaces });
}

export function useProjects() {
  return useQuery({ queryKey: queryKeys.projects, queryFn: ipc.listProjects });
}

/** Finds one project and tool by the ids in the URL. */
export function useTool(projectId: string | undefined, toolId: string | undefined) {
  const query = useProjects();
  const project = query.data?.find((p) => p.id === projectId);
  const tool = project?.manifest?.tools.find((t) => t.id === toolId);
  return { ...query, project, tool };
}

function useInvalidateScan() {
  const client = useQueryClient();
  return () =>
    Promise.all([
      client.invalidateQueries({ queryKey: queryKeys.workspaces }),
      client.invalidateQueries({ queryKey: queryKeys.projects }),
    ]);
}

export function usePickWorkspace() {
  const invalidate = useInvalidateScan();
  return useMutation({ mutationFn: ipc.pickWorkspace, onSuccess: invalidate });
}

export function useRemoveWorkspace() {
  const invalidate = useInvalidateScan();
  return useMutation({ mutationFn: ipc.removeWorkspace, onSuccess: invalidate });
}

export function useRescanProjects() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ipc.rescanProjects,
    onSuccess: (projects) => {
      client.setQueryData(queryKeys.projects, projects);
      // Apps are found by the same scan.
      void client.invalidateQueries({ queryKey: [...queryKeys.projects, "apps"] });
    },
  });
}

/** Refetches projects when the Rust watcher sees a manifest change. Mount once. */
export function useProjectsChangedListener() {
  const client = useQueryClient();
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let cancelled = false;
    ipc
      .onProjectsChanged(() => client.invalidateQueries({ queryKey: queryKeys.projects }))
      .then((fn) => (cancelled ? fn() : (unlisten = fn)))
      .catch(() => {
        // Not running inside Tauri (e.g. plain Vite in a browser): nothing to listen to.
      });
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [client]);
}
