import { useQuery } from "@tanstack/react-query";
import { ipc } from "@/lib/ipc";

export const outputKeys = {
  list: (projectId: string) => ["outputs", "list", projectId] as const,
  content: (projectId: string, id: string) => ["outputs", "content", projectId, id] as const,
  worktrees: (projectId: string) => ["outputs", "worktrees", projectId] as const,
  diff: (projectId: string, id: string) => ["outputs", "diff", projectId, id] as const,
};

/** Refreshed when the window regains focus, so a finished run's report shows up. */
export function useOutputs(projectId: string) {
  return useQuery({
    queryKey: outputKeys.list(projectId),
    queryFn: () => ipc.listOutputs(projectId),
  });
}

export function useOutputContent(projectId: string, id: string) {
  return useQuery({
    queryKey: outputKeys.content(projectId, id),
    queryFn: () => ipc.readOutput(projectId, id),
  });
}

export function useWorktrees(projectId: string, enabled: boolean) {
  return useQuery({
    queryKey: outputKeys.worktrees(projectId),
    queryFn: () => ipc.listWorktrees(projectId),
    enabled,
  });
}

export function useWorktreeDiff(projectId: string, id: string) {
  return useQuery({
    queryKey: outputKeys.diff(projectId, id),
    queryFn: () => ipc.worktreeDiff(projectId, id),
  });
}
