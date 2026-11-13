import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ipc, type ClaudeChatPlugin, type ClaudeCodeStatus } from "@/lib/ipc";
import { pluginKeys } from "@/features/agent-editor/queries";

/** The library's plugins as the user's own Claude Code has them. */
export function useClaudeCodePlugins(projectId: string | undefined) {
  return useQuery({
    queryKey: pluginKeys.claudeCode(projectId ?? ""),
    queryFn: () => ipc.claudeCodePlugins(projectId!),
    enabled: !!projectId,
    // Asking runs `claude plugin list`, which takes a second.
    staleTime: 15_000,
  });
}

/** A change that answers with Claude Code's side; a failure is kept there too. */
function useClaudeCodeChange<A>(projectId: string, run: (args: A) => Promise<ClaudeCodeStatus>) {
  const client = useQueryClient();
  const key = pluginKeys.claudeCode(projectId);
  return useMutation({
    mutationFn: run,
    onSuccess: (status) => client.setQueryData(key, status),
    onError: () => void client.invalidateQueries({ queryKey: key }),
  });
}

export function useSetClaudeCodePlugin(projectId: string) {
  return useClaudeCodeChange(projectId, (a: { name: string; on: boolean }) =>
    ipc.setClaudeCodePlugin(projectId, a.name, a.on),
  );
}

export function useLetInPluginExtras(projectId: string) {
  return useClaudeCodeChange(projectId, (a: { name: string; letIn: boolean }) =>
    ipc.letInPluginExtras(projectId, a.name, a.letIn),
  );
}

/** The library's plugins as Claude chat gets them. */
export function useClaudeChatPlugins(projectId: string | undefined) {
  return useQuery({
    queryKey: pluginKeys.claudeChat(projectId ?? ""),
    queryFn: () => ipc.claudeChatPlugins(projectId!),
    enabled: !!projectId,
  });
}

export function useSetClaudeChatPlugin(projectId: string) {
  const client = useQueryClient();
  const key = pluginKeys.claudeChat(projectId);
  return useMutation({
    mutationFn: (a: { name: string; on: boolean }): Promise<ClaudeChatPlugin[]> =>
      ipc.setClaudeChatPlugin(projectId, a.name, a.on),
    onSuccess: (list) => client.setQueryData(key, list),
    onError: () => void client.invalidateQueries({ queryKey: key }),
  });
}
