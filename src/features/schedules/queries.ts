import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ipc, type ScheduleInput } from "@/lib/ipc";

export const scheduleKeys = {
  all: ["schedules"] as const,
  list: (projectId?: string, toolId?: string, pipelineId?: string) =>
    ["schedules", "list", projectId, toolId, pipelineId] as const,
  log: (id: string) => ["schedules", "log", id] as const,
};

/** Every schedule, one tool's or one pipeline's. Refreshed every 30s so next and last runs stay current. */
export function useSchedules(
  filter: { projectId?: string; toolId?: string; pipelineId?: string } = {},
) {
  return useQuery({
    queryKey: scheduleKeys.list(filter.projectId, filter.toolId, filter.pipelineId),
    queryFn: () => ipc.listSchedules(filter),
    refetchInterval: 30_000,
  });
}

function useInvalidate() {
  const client = useQueryClient();
  return () => {
    void client.invalidateQueries({ queryKey: scheduleKeys.all });
    void client.invalidateQueries({ queryKey: ["runs"] });
    void client.invalidateQueries({ queryKey: ["pipelines"] });
  };
}

export function useSaveSchedule() {
  const invalidate = useInvalidate();
  return useMutation({
    mutationFn: (input: ScheduleInput) => ipc.saveSchedule(input),
    onSuccess: invalidate,
  });
}

export function useSetScheduleEnabled() {
  const invalidate = useInvalidate();
  return useMutation({
    mutationFn: ({ id, enabled }: { id: string; enabled: boolean }) =>
      ipc.setScheduleEnabled(id, enabled),
    onSuccess: invalidate,
  });
}

export function useDeleteSchedule() {
  const invalidate = useInvalidate();
  return useMutation({ mutationFn: ipc.deleteSchedule, onSuccess: invalidate });
}

export function useRunScheduleNow() {
  const invalidate = useInvalidate();
  return useMutation({
    mutationFn: ipc.runScheduleNow,
    // launchd starts it a moment later; look again once it has.
    onSuccess: () => setTimeout(invalidate, 1500),
  });
}
