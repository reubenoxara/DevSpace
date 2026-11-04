import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ipc, type AgentChange, type AgentTemplate } from "@/lib/ipc";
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
