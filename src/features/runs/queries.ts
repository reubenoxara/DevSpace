import { useEffect, useState } from "react";
import {
  keepPreviousData,
  useInfiniteQuery,
  useMutation,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import { ipc, type Retention, type Run, type RunFilter, type RunInputs } from "@/lib/ipc";

export const runKeys = {
  all: ["runs"] as const,
  get: (id: string) => ["runs", "get", id] as const,
  report: (id: string) => ["runs", "report", id] as const,
  list: (filter: RunFilter) => ["runs", "list", filter] as const,
  facets: (projectId?: string) => ["runs", "facets", projectId] as const,
  lastInputs: (projectId: string, toolId: string) =>
    ["runs", "lastInputs", projectId, toolId] as const,
  files: (projectId: string, toolId: string, param: string) =>
    ["runs", "files", projectId, toolId, param] as const,
  preview: (projectId: string, toolId: string, inputs: RunInputs) =>
    ["runs", "preview", projectId, toolId, inputs] as const,
  shellEnv: ["shellEnv"] as const,
  history: ["historySettings"] as const,
};

export function isActive(run: Pick<Run, "status">) {
  return run.status === "queued" || run.status === "running";
}

export const RUNS_PAGE_SIZE = 50;

/**
 * Runs matching `filter`, newest first, a page at a time. Refreshes every 2s
 * while any loaded run is going.
 */
export function useRunHistory(filter: RunFilter) {
  return useInfiniteQuery({
    queryKey: runKeys.list(filter),
    queryFn: ({ pageParam }) =>
      ipc.listRuns({ ...filter, before: pageParam ?? null }, RUNS_PAGE_SIZE),
    initialPageParam: undefined as { createdAt: string; id: string } | undefined,
    getNextPageParam: (page) => {
      const last = page.at(-1);
      return page.length === RUNS_PAGE_SIZE && last
        ? { createdAt: last.createdAt, id: last.id }
        : undefined;
    },
    placeholderData: keepPreviousData,
    refetchInterval: (query) =>
      query.state.data?.pages.some((page) => page.some(isActive)) ? 2000 : false,
  });
}

/** The tools and clients that have runs, for the filters. */
export function useRunFacets(projectId?: string) {
  return useQuery({
    queryKey: runKeys.facets(projectId),
    queryFn: () => ipc.runFacets(projectId),
  });
}

export function useDeleteRun() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ipc.deleteRun,
    // Not the run itself: its page is still open until the caller navigates away.
    onSuccess: () => {
      void client.invalidateQueries({ queryKey: ["runs", "list"] });
      void client.invalidateQueries({ queryKey: ["runs", "facets"] });
      void client.invalidateQueries({ queryKey: runKeys.history });
    },
  });
}

export function useHistorySettings() {
  return useQuery({ queryKey: runKeys.history, queryFn: ipc.historySettings });
}

export function useSetRetention() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (retention: Retention) => ipc.setRetention(retention),
    onSuccess: () => {
      void client.invalidateQueries({ queryKey: runKeys.all });
      void client.invalidateQueries({ queryKey: runKeys.history });
    },
  });
}

export function useLastInputs(projectId: string, toolId: string) {
  return useQuery({
    queryKey: runKeys.lastInputs(projectId, toolId),
    queryFn: () => ipc.lastInputs(projectId, toolId),
  });
}

export function useParamFiles(projectId: string, toolId: string, param: string, enabled: boolean) {
  return useQuery({
    queryKey: runKeys.files(projectId, toolId, param),
    queryFn: () => ipc.listParamFiles(projectId, toolId, param),
    enabled,
  });
}

/** The command the form's inputs would run, checked by Rust. Debounced while typing. */
export function useCommandPreview(projectId: string, toolId: string, inputs: RunInputs) {
  const [debounced, setDebounced] = useState(inputs);
  useEffect(() => {
    const t = setTimeout(() => setDebounced(inputs), 150);
    return () => clearTimeout(t);
  }, [inputs]);
  return useQuery({
    queryKey: runKeys.preview(projectId, toolId, debounced),
    queryFn: () => ipc.previewCommand(projectId, toolId, debounced),
    placeholderData: keepPreviousData,
  });
}

export function useStartRun() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (args: {
      projectId: string;
      toolId: string;
      inputs: RunInputs;
      confirmed: boolean;
    }) => ipc.startRun(args.projectId, args.toolId, args.inputs, args.confirmed),
    onSuccess: () => client.invalidateQueries({ queryKey: runKeys.all }),
  });
}

export function useStopRun() {
  return useMutation({ mutationFn: ipc.stopRun });
}

export function useShellEnv() {
  const client = useQueryClient();
  const query = useQuery({
    queryKey: runKeys.shellEnv,
    queryFn: () => ipc.shellEnvStatus(false),
    staleTime: Infinity,
  });
  const refresh = useMutation({
    mutationFn: () => ipc.shellEnvStatus(true),
    onSuccess: (status) => client.setQueryData(runKeys.shellEnv, status),
  });
  return { ...query, refresh };
}
