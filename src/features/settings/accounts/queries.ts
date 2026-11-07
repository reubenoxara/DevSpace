import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ipc, type AccountChanges } from "@/lib/ipc";
import { queryKeys } from "@/lib/queries";
import { homeKeys } from "@/features/home/queries";
import { accountKeys } from "@/features/settings/clients/queries";

export const CLAUDE_ACCOUNTS_PATH = "/settings/claude-accounts";

export function useClaudeAccounts(enabled = true) {
  return useQuery({
    queryKey: accountKeys.all,
    queryFn: ipc.listClaudeAccounts,
    enabled,
    // A save is checked against each account's version; don't swap it under an edit.
    refetchOnWindowFocus: false,
  });
}

/** After a change: the list and Home's accounts card. */
function useRefresh(rescan: boolean) {
  const client = useQueryClient();
  return () => {
    void client.invalidateQueries({ queryKey: accountKeys.all });
    void client.invalidateQueries({ queryKey: homeKeys.summary });
    // Runner agents' Account input lists the names, so a new or renamed one rescans.
    if (rescan) void client.invalidateQueries({ queryKey: queryKeys.projects });
  };
}

export function useAddClaudeAccount() {
  const refresh = useRefresh(true);
  return useMutation({
    mutationFn: (a: { name: string; token: string }) => ipc.addClaudeAccount(a.name, a.token),
    onSuccess: refresh,
  });
}

export function useSaveClaudeAccount() {
  const refresh = useRefresh(false);
  return useMutation({
    mutationFn: (a: { name: string; version: string; changes: AccountChanges }) =>
      ipc.saveClaudeAccount(a.name, a.version, a.changes),
    onSuccess: refresh,
  });
}

export function useRenameClaudeAccount() {
  const refresh = useRefresh(true);
  return useMutation({
    mutationFn: (a: { name: string; to: string }) => ipc.renameClaudeAccount(a.name, a.to),
    onSuccess: refresh,
  });
}

export function useRemoveClaudeAccount() {
  const refresh = useRefresh(true);
  return useMutation({
    mutationFn: (name: string) => ipc.removeClaudeAccount(name),
    onSuccess: refresh,
  });
}

/** The account runs and chats use when nothing names one; `null` for Claude Code's own login. */
export function useSetClaudeDefaultAccount() {
  const refresh = useRefresh(false);
  return useMutation({
    mutationFn: (name: string | null) => ipc.setClaudeDefaultAccount(name),
    onSuccess: refresh,
  });
}

export function useSetClaudeFailover() {
  const refresh = useRefresh(false);
  return useMutation({
    mutationFn: (on: boolean) => ipc.setClaudeFailover(on),
    onSuccess: refresh,
  });
}
