import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ipc, type PipelineDef } from "@/lib/ipc";

export const pipelineKeys = {
  all: ["pipelines"] as const,
  one: (id: string) => ["pipeline", id] as const,
  runs: (pipelineId: string | null) => ["pipelineRuns", pipelineId ?? "all"] as const,
  run: (id: string) => ["pipelineRun", id] as const,
};

export function usePipelines() {
  return useQuery({ queryKey: pipelineKeys.all, queryFn: ipc.listPipelines });
}

export function usePipeline(id: string) {
  return useQuery({
    queryKey: pipelineKeys.one(id),
    queryFn: () => ipc.getPipeline(id),
    refetchOnWindowFocus: false,
  });
}

export function useSavePipeline() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (a: { id: string | null; def: PipelineDef; version: string | null }) =>
      ipc.savePipeline(a.id, a.def, a.version),
    onSuccess: (saved) => {
      client.setQueryData(pipelineKeys.one(saved.id), saved);
      void client.invalidateQueries({ queryKey: pipelineKeys.all });
    },
  });
}

export function usePipelineRuns(pipelineId: string | null) {
  return useQuery({
    queryKey: pipelineKeys.runs(pipelineId),
    queryFn: () => ipc.listPipelineRuns(pipelineId),
    refetchInterval: (q) => (q.state.data?.some((r) => r.status === "running") ? 5000 : false),
  });
}

export function usePipelineLanes(batchId: string | null) {
  return useQuery({
    queryKey: ["pipelineLanes", batchId ?? ""],
    queryFn: () => ipc.pipelineLanes(batchId!),
    enabled: !!batchId,
    refetchInterval: (q) => (q.state.data?.some((r) => r.status === "running") ? 3000 : false),
  });
}

export function usePipelineRun(id: string) {
  return useQuery({
    queryKey: pipelineKeys.run(id),
    queryFn: () => ipc.pipelineRunView(id),
    // Steps move on while it runs.
    refetchInterval: (q) => (q.state.data?.run.status === "running" ? 3000 : false),
  });
}
