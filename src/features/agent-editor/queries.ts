import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ipc, type AgentChange, type AgentTemplate, type PluginLibrary } from "@/lib/ipc";
import { queryKeys } from "@/lib/queries";

export const agentFileKeys = {
  files: (projectId: string, agentId: string) => ["agentFiles", projectId, agentId] as const,
};

export function useAgentFiles(projectId: string, agentId: string) {
  return useQuery({
    queryKey: agentFileKeys.files(projectId, agentId),
    queryFn: () => ipc.agentFiles(projectId, agentId),
    // A save is checked against the versions read here; don't swap them under an edit.
    refetchOnWindowFocus: false,
  });
}

export function useSaveAgentFiles(projectId: string, agentId: string) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (changes: AgentChange[]) => ipc.saveAgentFiles(projectId, agentId, changes),
    onSuccess: (files) => {
      client.setQueryData(agentFileKeys.files(projectId, agentId), files);
      // agent.json is the tool's name, description and inputs.
      void client.invalidateQueries({ queryKey: queryKeys.projects });
    },
  });
}

export function useCreateAgent(projectId: string) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (args: { agentId: string; name: string; template: AgentTemplate }) =>
      ipc.createAgent(projectId, args.agentId, args.name, args.template),
    onSuccess: async (files) => {
      client.setQueryData(agentFileKeys.files(projectId, files.id), files);
      await client.invalidateQueries({ queryKey: queryKeys.projects });
    },
  });
}

export const pluginKeys = {
  library: (projectId: string) => ["plugins", projectId] as const,
};

export function usePluginLibrary(projectId: string | undefined) {
  return useQuery({
    queryKey: pluginKeys.library(projectId ?? ""),
    queryFn: () => ipc.pluginLibrary(projectId!),
    enabled: !!projectId,
  });
}

/** A change to the library that answers with the library. */
function useLibraryChange<A>(projectId: string, run: (args: A) => Promise<PluginLibrary>) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: run,
    onSuccess: (library) => client.setQueryData(pluginKeys.library(projectId), library),
  });
}

export function useFindPlugins() {
  return useMutation({ mutationFn: (repo: string) => ipc.findPlugins(repo) });
}

export function useAddPlugin(projectId: string) {
  return useLibraryChange(projectId, (a: { repo: string; name: string }) =>
    ipc.addPlugin(projectId, a.repo, a.name),
  );
}

export function useDownloadPlugin(projectId: string) {
  return useLibraryChange(projectId, (name: string) => ipc.downloadPlugin(projectId, name));
}

export function useCheckPluginUpdate(projectId: string) {
  return useMutation({ mutationFn: (name: string) => ipc.checkPluginUpdate(projectId, name) });
}

export function useUpdatePlugin(projectId: string) {
  return useLibraryChange(projectId, (a: { name: string; commit: string }) =>
    ipc.updatePlugin(projectId, a.name, a.commit),
  );
}

export function useRemovePlugin(projectId: string) {
  return useLibraryChange(projectId, (name: string) => ipc.removePlugin(projectId, name));
}
