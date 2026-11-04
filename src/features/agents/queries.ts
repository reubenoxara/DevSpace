import { useQuery } from "@tanstack/react-query";
import { ipc, type AgentSession } from "@/lib/ipc";
import { isLive } from "./format";

export const agentKeys = {
  all: ["agentSessions"] as const,
  list: (projectId: string, runId?: string) => ["agentSessions", projectId, runId ?? null] as const,
};

/**
 * A project's agent sessions, or one run's. Polled every few seconds while a
 * session is going (or `watch` is set, for a run that hasn't written its log
 * yet); Rust re-reads only the logs that changed.
 */
export function useAgentSessions(
  projectId: string,
  { runId, watch = false }: { runId?: string; watch?: boolean } = {},
) {
  return useQuery({
    queryKey: agentKeys.list(projectId, runId),
    queryFn: () => ipc.listAgentSessions(projectId, runId),
    refetchInterval: (query) => {
      const sessions: AgentSession[] | undefined = query.state.data;
      return watch || sessions?.some((s) => isLive(s)) ? 5000 : false;
    },
  });
}
