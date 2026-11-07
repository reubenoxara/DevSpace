import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  ipc,
  type ConnectorServiceId,
  type EnvChange,
  type GroupChoice,
  type ImportChoice,
  type ViewKind,
} from "@/lib/ipc";
import { queryKeys } from "@/lib/queries";
import { homeKeys } from "@/features/home/queries";

/** Everything read from DevSpace's clients is under `clients`, so one invalidation refreshes it all. */
export const clientKeys = {
  all: ["clients"] as const,
  list: ["clients", "list"] as const,
  client: (name: string) => ["clients", "client", name] as const,
  repo: (name: string) => ["clients", "repo", name] as const,
  grouping: (choices: GroupChoice[] | null) => ["clients", "grouping", choices] as const,
  importPlan: ["clients", "importPlan"] as const,
  connectors: ["clients", "connectors"] as const,
};

/** Claude accounts name clients that use them, so they're refreshed with them. */
export const accountKeys = {
  all: ["claudeAccounts"] as const,
};

export function useClients() {
  return useQuery({ queryKey: clientKeys.list, queryFn: ipc.listClients });
}

/** A client's `client.env` and its repos. */
export function useClientView(name: string) {
  return useQuery({
    queryKey: clientKeys.client(name),
    queryFn: () => ipc.readClient(name),
    // A save is checked against the version read here; don't swap it under an edit.
    refetchOnWindowFocus: false,
  });
}

/** A repo's file, with what it gets from its client and your logins. */
export function useRepo(name: string) {
  return useQuery({
    queryKey: clientKeys.repo(name),
    queryFn: () => ipc.readRepo(name),
    refetchOnWindowFocus: false,
  });
}

/**
 * After a change: everything read from the store, the runner agents' client
 * pickers (a rescan), the accounts' "used by" and Home.
 */
export function useRefreshClients() {
  const client = useQueryClient();
  return () => {
    void client.invalidateQueries({ queryKey: clientKeys.all });
    void client.invalidateQueries({ queryKey: accountKeys.all });
    void client.invalidateQueries({ queryKey: queryKeys.projects });
    void client.invalidateQueries({ queryKey: homeKeys.summary });
  };
}

/** Saves one of the store's files: a client's, a repo's, or your logins. */
export function useSaveView(kind: ViewKind, name: string | null) {
  const client = useQueryClient();
  const refresh = useRefreshClients();
  return useMutation({
    mutationFn: (a: { version: string; changes: EnvChange[] }) => {
      if (kind === "logins" || name === null) return ipc.saveLogins(a.version, a.changes);
      if (kind === "client") return ipc.saveClient(name, a.version, a.changes);
      return ipc.saveRepo(name, a.version, a.changes);
    },
    onSuccess: (view) => {
      if (name !== null && kind === "client") client.setQueryData(clientKeys.client(name), view);
      else if (name !== null) client.setQueryData(clientKeys.repo(name), view);
      refresh();
    },
  });
}

export function useNewClient() {
  const refresh = useRefreshClients();
  return useMutation({ mutationFn: (name: string) => ipc.newClient(name), onSuccess: refresh });
}

export function useRenameClient() {
  const refresh = useRefreshClients();
  return useMutation({
    mutationFn: (a: { name: string; to: string }) => ipc.renameClient(a.name, a.to),
    onSuccess: refresh,
  });
}

export function useDeleteClient() {
  const refresh = useRefreshClients();
  return useMutation({ mutationFn: (name: string) => ipc.deleteClient(name), onSuccess: refresh });
}

export function useNewRepo() {
  const refresh = useRefreshClients();
  return useMutation({
    mutationFn: (a: { client: string; name: string }) => ipc.newRepo(a.client, a.name),
    onSuccess: refresh,
  });
}

export function useRenameRepo() {
  const refresh = useRefreshClients();
  return useMutation({
    mutationFn: (a: { name: string; to: string }) => ipc.renameRepo(a.name, a.to),
    onSuccess: refresh,
  });
}

export function useMoveRepo() {
  const refresh = useRefreshClients();
  return useMutation({
    mutationFn: (a: { name: string; client: string }) => ipc.moveRepo(a.name, a.client),
    onSuccess: refresh,
  });
}

export function useDeleteRepo() {
  const refresh = useRefreshClients();
  return useMutation({ mutationFn: (name: string) => ipc.deleteRepo(name), onSuccess: refresh });
}

/** What grouping would do with these choices (`null`: the suggested clients). Key names only. */
export function useGroupingPlan(choices: GroupChoice[] | null) {
  return useQuery({
    queryKey: clientKeys.grouping(choices),
    queryFn: () => ipc.groupingPlan(choices),
    refetchOnWindowFocus: false,
    // Keep showing the last preview while the next one is read.
    placeholderData: (previous) => previous,
  });
}

export function useGroupClients() {
  const refresh = useRefreshClients();
  return useMutation({
    mutationFn: (a: { fingerprint: string; choices: GroupChoice[] }) =>
      ipc.groupClients(a.fingerprint, a.choices),
    onSuccess: refresh,
  });
}

export function useImportPlan() {
  return useQuery({
    queryKey: clientKeys.importPlan,
    queryFn: ipc.clientImportPlan,
    refetchOnWindowFocus: false,
  });
}

export function useImportClients() {
  const refresh = useRefreshClients();
  return useMutation({
    mutationFn: (a: { version: string; choices: ImportChoice[] }) =>
      ipc.importClients(a.version, a.choices),
    onSuccess: refresh,
  });
}

/** One harmless read with a repo's saved settings. */
export function useTestClientConnector() {
  return useMutation({
    mutationFn: (a: { name: string; service: ConnectorServiceId }) =>
      ipc.testClientConnector(a.name, a.service),
  });
}

/** Connects a service to a repo, saving its settings. */
export function useConnectRepo(name: string) {
  const client = useQueryClient();
  const refresh = useRefreshClients();
  return useMutation({
    mutationFn: (a: {
      service: ConnectorServiceId;
      repo: EnvChange[];
      client: EnvChange[];
      also: string[];
    }) => ipc.connectRepo(name, a.service, a.repo, a.client, a.also),
    onSuccess: (view) => {
      client.setQueryData(clientKeys.repo(name), view);
      refresh();
    },
  });
}

/** Disconnects a service from a repo. */
export function useDisconnectRepo(name: string) {
  const client = useQueryClient();
  const refresh = useRefreshClients();
  return useMutation({
    mutationFn: (a: { service: ConnectorServiceId; clear: boolean }) =>
      ipc.disconnectRepo(name, a.service, a.clear),
    onSuccess: (view) => {
      client.setQueryData(clientKeys.repo(name), view);
      refresh();
    },
  });
}

/** Settings › Connectors: each service's login, reads and repos. */
export function useConnectorSettings() {
  return useQuery({
    queryKey: clientKeys.connectors,
    queryFn: ipc.connectorSettings,
    refetchOnWindowFocus: false,
  });
}
