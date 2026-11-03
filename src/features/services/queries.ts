import { useEffect } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ipc } from "@/lib/ipc";

export const serviceKeys = {
  list: (projectId: string) => ["services", "list", projectId] as const,
  log: (projectId: string, serviceId: string) => ["services", "log", projectId, serviceId] as const,
};

/** The project's services, refetched whenever one starts, becomes ready or stops. */
export function useServices(projectId: string) {
  const client = useQueryClient();
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let cancelled = false;
    ipc
      .onServicesChanged(() => client.invalidateQueries({ queryKey: ["services"] }))
      .then((fn) => (cancelled ? fn() : (unlisten = fn)))
      .catch(() => {
        // Not inside Tauri: nothing to listen to.
      });
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [client]);
  return useQuery({
    queryKey: serviceKeys.list(projectId),
    queryFn: () => ipc.listServices(projectId),
  });
}

/** The service's output, refreshed every second while shown. */
export function useServiceLog(projectId: string, serviceId: string, enabled: boolean) {
  return useQuery({
    queryKey: serviceKeys.log(projectId, serviceId),
    queryFn: () => ipc.serviceLog(projectId, serviceId),
    enabled,
    refetchInterval: enabled ? 1000 : false,
  });
}

export function useServiceAction(projectId: string) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({
      action,
      serviceId,
    }: {
      action: "start" | "stop" | "restart";
      serviceId: string;
    }) =>
      action === "start"
        ? ipc.startService(projectId, serviceId)
        : action === "stop"
          ? ipc.stopService(projectId, serviceId)
          : ipc.restartService(projectId, serviceId),
    onSettled: () => client.invalidateQueries({ queryKey: ["services"] }),
  });
}
