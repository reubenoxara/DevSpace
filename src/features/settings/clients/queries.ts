import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ipc, type ConnectorServiceId, type EnvChange, type ImportChoice } from "@/lib/ipc";
import { queryKeys } from "@/lib/queries";

/** The URL segment for the shared settings (no client can be called `shared`). */
export const SHARED = "shared";

export const clientKeys = {
  all: ["clients"] as const,
  list: ["clients", "list"] as const,
  one: (name: string | null) => ["clients", "one", name ?? SHARED] as const,
  importPlan: ["clients", "importPlan"] as const,
};

export function useClients() {
  return useQuery({ queryKey: clientKeys.list, queryFn: ipc.listClients });
}

/** `null` is the shared settings. */
export function useClient(name: string | null) {
  return useQuery({
    queryKey: clientKeys.one(name),
    queryFn: () => ipc.readClient(name),
    // A save is checked against the version read here; don't swap it under an edit.
    refetchOnWindowFocus: false,
  });
}

/** After a change: the list, and the runner agents' client pickers. */
function useRefresh() {
  const client = useQueryClient();
  return () => {
    void client.invalidateQueries({ queryKey: clientKeys.all });
    void client.invalidateQueries({ queryKey: queryKeys.projects });
  };
}

export function useSaveClient(name: string | null) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (a: { version: string; changes: EnvChange[] }) =>
      ipc.saveClient(name, a.version, a.changes),
    onSuccess: (view) => {
      client.setQueryData(clientKeys.one(name), view);
      void client.invalidateQueries({ queryKey: clientKeys.list });
    },
  });
}

export function useNewClient() {
  const refresh = useRefresh();
  return useMutation({ mutationFn: (name: string) => ipc.newClient(name), onSuccess: refresh });
}

export function useRenameClient() {
  const refresh = useRefresh();
  return useMutation({
    mutationFn: (a: { name: string; to: string }) => ipc.renameClient(a.name, a.to),
    onSuccess: refresh,
  });
}

export function useDeleteClient() {
  const refresh = useRefresh();
  return useMutation({ mutationFn: (name: string) => ipc.deleteClient(name), onSuccess: refresh });
}

export function useImportPlan() {
  return useQuery({
    queryKey: clientKeys.importPlan,
    queryFn: ipc.clientImportPlan,
    refetchOnWindowFocus: false,
  });
}

export function useImportClients() {
  const refresh = useRefresh();
  return useMutation({
    mutationFn: (a: { version: string; choices: ImportChoice[] }) =>
      ipc.importClients(a.version, a.choices),
    onSuccess: refresh,
  });
}

export function useTestClientConnector() {
  return useMutation({
    mutationFn: (a: { name: string; service: ConnectorServiceId }) =>
      ipc.testClientConnector(a.name, a.service),
  });
}
