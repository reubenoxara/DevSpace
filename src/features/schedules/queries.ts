import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ipc, type ScheduleInput, type ScheduleView } from "@/lib/ipc";

export const scheduleKeys = {
  all: ["schedules"] as const,
  lists: ["schedules", "list"] as const,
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

/** Moves a schedule next to another, showing it straight away in every list holding both. */
export function useMoveSchedule() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (a: { id: string; target: string; after: boolean }) =>
      ipc.moveSchedule(a.id, a.target, a.after),
    onMutate: async ({ id, target, after }) => {
      await client.cancelQueries({ queryKey: scheduleKeys.lists });
      const before = client.getQueriesData<ScheduleView[]>({ queryKey: scheduleKeys.lists });
      client.setQueriesData<ScheduleView[]>({ queryKey: scheduleKeys.lists }, (views) => {
        const moved = views?.find((v) => v.schedule.id === id);
        if (!views || !moved) return views;
        const rest = views.filter((v) => v !== moved);
        const at = rest.findIndex((v) => v.schedule.id === target);
        if (at < 0) return views;
        rest.splice(at + (after ? 1 : 0), 0, moved);
        return rest;
      });
      return { before };
    },
    onError: (_err, _move, context) => {
      for (const [key, data] of context?.before ?? []) client.setQueryData(key, data);
    },
    onSettled: () => client.invalidateQueries({ queryKey: scheduleKeys.all }),
  });
}

export function useRunScheduleNow() {
  const invalidate = useInvalidate();
  return useMutation({
    mutationFn: ipc.runScheduleNow,
    // launchd starts it a moment later; look again once it has.
    onSuccess: () => setTimeout(invalidate, 1500),
  });
}
