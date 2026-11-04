import { useQueries, useQuery } from "@tanstack/react-query";
import { ipc, type AgentSession } from "@/lib/ipc";
import { useProjects } from "@/lib/queries";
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

/** A session and the project whose agent logs it's in. */
export type SessionRow = { projectId: string; session: AgentSession };

/**
 * Every project's agent sessions together, newest first. Shares each
 * project's cache with `useAgentSessions`.
 */
export function useAllAgentSessions() {
  const projects = useProjects();
  const withLogs = (projects.data ?? []).filter(
    (p) => p.errors.length === 0 && !!p.manifest?.agentLogs,
  );
  return useQueries({
    queries: withLogs.map((p) => ({
      queryKey: agentKeys.list(p.id),
      queryFn: () => ipc.listAgentSessions(p.id),
      refetchInterval: (query: { state: { data?: AgentSession[] } }) =>
        query.state.data?.some((s) => isLive(s)) ? 5000 : false,
    })),
    combine: (results) => ({
      projects: withLogs,
      rows: results
        .flatMap((r, i) =>
          (r.data ?? []).map((session): SessionRow => ({ projectId: withLogs[i].id, session })),
        )
        .sort(
          (a, b) =>
            (b.session.startedAt ?? "").localeCompare(a.session.startedAt ?? "") ||
            a.session.id.localeCompare(b.session.id),
        ),
      isPending: projects.isPending || results.some((r) => r.isPending),
      error: results.find((r) => r.error)?.error ?? null,
    }),
  });
}
