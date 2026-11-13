import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  ipc,
  type AgentChange,
  type AgentTemplate,
  type PluginLibrary,
  type ToolLibrary,
  type TestCase,
} from "@/lib/ipc";
import { queryKeys } from "@/lib/queries";
import { formatAgentJson } from "./model";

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

export function useDeleteAgent(projectId: string, agentId: string) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: () => ipc.deleteAgent(projectId, agentId),
    onSuccess: async () => {
      client.removeQueries({ queryKey: agentFileKeys.files(projectId, agentId) });
      await Promise.all([
        client.invalidateQueries({ queryKey: queryKeys.projects }),
        client.invalidateQueries({ queryKey: ["schedules"] }),
      ]);
    },
  });
}

export const pluginKeys = {
  library: (projectId: string) => ["plugins", projectId] as const,
  item: (projectId: string, name: string, id: string) =>
    ["plugins", projectId, "item", name, id] as const,
  claudeCode: (projectId: string) => ["plugins", projectId, "claudeCode"] as const,
  claudeChat: (projectId: string) => ["plugins", projectId, "claudeChat"] as const,
};

/** One skill, sub-agent or command of a plugin, with its files. */
export function usePluginItem(projectId: string, name: string, id: string) {
  return useQuery({
    queryKey: pluginKeys.item(projectId, name, id),
    queryFn: () => ipc.pluginItem(projectId, name, id),
  });
}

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
    onSuccess: (library) => {
      client.setQueryData(pluginKeys.library(projectId), library);
      // An update or removal changes what Claude Code has too.
      void client.invalidateQueries({ queryKey: pluginKeys.claudeCode(projectId) });
      void client.invalidateQueries({ queryKey: pluginKeys.claudeChat(projectId) });
    },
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

export const refusalKeys = {
  run: (runId: string) => ["runRefusals", runId] as const,
};

/** A finished agent run's refused calls, with what Allow offers. */
export function useRunRefusals(runId: string, finished: boolean) {
  return useQuery({
    queryKey: [...refusalKeys.run(runId), finished],
    queryFn: () => ipc.runRefusals(runId),
    enabled: finished,
  });
}

/**
 * Adds a rule to an agent's extra tools, against agent.json as it is now (so
 * an edit open in the Agent tab is a conflict there, not lost).
 */
export function useAllowTool(projectId: string, agentId: string, runId: string) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: async (rule: string) => {
      const files = await ipc.agentFiles(projectId, agentId);
      const json = files.files.find((f) => f.path === "agent.json");
      if (!files.def || !json) {
        throw new Error("agent.json was edited outside DevSpace: add the rule there.");
      }
      if (files.def.extraTools.includes(rule)) return files;
      const def = { ...files.def, extraTools: [...files.def.extraTools, rule] };
      return ipc.saveAgentFiles(projectId, agentId, [
        { path: "agent.json", version: json.version, text: formatAgentJson(def) },
      ]);
    },
    onSuccess: (files) => {
      client.setQueryData(agentFileKeys.files(projectId, agentId), files);
      void client.invalidateQueries({ queryKey: refusalKeys.run(runId) });
    },
  });
}

/**
 * Ticks a plugin's script for an agent (its `plugins[].tools`), so its next
 * run may run it by its exact path; against agent.json as it is now.
 */
export function useTickPluginScript(projectId: string, agentId: string, runId: string) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: async ({ plugin, id }: { plugin: string; id: string }) => {
      const files = await ipc.agentFiles(projectId, agentId);
      const json = files.files.find((f) => f.path === "agent.json");
      if (!files.def || !json) {
        throw new Error("agent.json was edited outside DevSpace: tick the script there.");
      }
      const use = files.def.plugins.find((p) => p.name === plugin);
      if (!use) throw new Error(`The agent doesn't use ${plugin} any more.`);
      if (use.tools?.includes(id)) return files;
      const plugins = files.def.plugins.map((p) =>
        p.name === plugin ? { ...p, tools: [...(p.tools ?? []), id] } : p,
      );
      return ipc.saveAgentFiles(projectId, agentId, [
        {
          path: "agent.json",
          version: json.version,
          text: formatAgentJson({ ...files.def, plugins }),
        },
      ]);
    },
    onSuccess: (files) => {
      client.setQueryData(agentFileKeys.files(projectId, agentId), files);
      void client.invalidateQueries({ queryKey: refusalKeys.run(runId) });
      void client.invalidateQueries({ queryKey: pluginKeys.library(projectId) });
    },
  });
}

export const toolKeys = {
  library: (projectId: string) => ["tools", projectId] as const,
};

export function useToolLibrary(projectId: string | undefined) {
  return useQuery({
    queryKey: toolKeys.library(projectId ?? ""),
    queryFn: () => ipc.toolLibrary(projectId!),
    enabled: !!projectId,
    // A save is checked against the versions read here; don't swap them under an edit.
    refetchOnWindowFocus: false,
  });
}

/** Creates, changes or (with `text: null`) deletes a tool. */
export function useSaveTool(projectId: string) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (a: { file: string; version: string; text: string | null }) =>
      ipc.saveTool(projectId, a.file, a.version, a.text),
    onSuccess: (library: ToolLibrary) => client.setQueryData(toolKeys.library(projectId), library),
  });
}

export function useAgentVersions(projectId: string, agentId: string) {
  return useQuery({
    queryKey: ["agentVersions", projectId, agentId],
    queryFn: () => ipc.agentVersions(projectId, agentId),
  });
}

export function useDuplicateAgent(projectId: string) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (a: { agentId: string; newId: string; name: string }) =>
      ipc.duplicateAgent(projectId, a.agentId, a.newId, a.name),
    onSuccess: async (files) => {
      client.setQueryData(agentFileKeys.files(projectId, files.id), files);
      await client.invalidateQueries({ queryKey: queryKeys.projects });
    },
  });
}

export const evaluateKeys = {
  tests: (projectId: string, agentId: string) => ["agentTests", projectId, agentId] as const,
  list: (projectId: string, agentId: string) => ["evaluations", projectId, agentId] as const,
  view: (id: string) => ["evaluation", id] as const,
};

export function useAgentTests(projectId: string, agentId: string) {
  return useQuery({
    queryKey: evaluateKeys.tests(projectId, agentId),
    queryFn: () => ipc.agentTests(projectId, agentId),
    refetchOnWindowFocus: false,
  });
}

export function useSaveAgentTests(projectId: string, agentId: string) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (a: { version: string; tests: TestCase[] }) =>
      ipc.saveAgentTests(projectId, agentId, a.version, a.tests),
    onSuccess: (set) => client.setQueryData(evaluateKeys.tests(projectId, agentId), set),
  });
}

export function useEvaluations(projectId: string, agentId: string) {
  return useQuery({
    queryKey: evaluateKeys.list(projectId, agentId),
    queryFn: () => ipc.listEvaluations(projectId, agentId),
  });
}

export function useEvaluationView(id: string) {
  return useQuery({
    queryKey: evaluateKeys.view(id),
    queryFn: () => ipc.evaluationView(id),
    // A running comparison changes as its runs finish.
    refetchInterval: (q) => (q.state.data?.status === "running" ? 5000 : false),
  });
}

export function useConnectorLibrary(projectId: string | undefined) {
  return useQuery({
    queryKey: ["connectors", projectId ?? ""],
    queryFn: () => ipc.connectorLibrary(projectId!),
    enabled: !!projectId,
  });
}

/** What the agent's latest session used, part by part, for its canvas. */
export function useAgentLastRun(projectId: string, agentId: string) {
  return useQuery({
    queryKey: ["agentLastRun", projectId, agentId],
    queryFn: () => ipc.agentLastRun(projectId, agentId),
  });
}
