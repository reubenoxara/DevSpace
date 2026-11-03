import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ipc, type EnvChange } from "@/lib/ipc";
import { queryKeys } from "@/lib/queries";

export const configKeys = {
  all: ["config"] as const,
  files: (projectId: string) => ["config", "files", projectId] as const,
  dotenv: (projectId: string, fileId: string) => ["config", "dotenv", projectId, fileId] as const,
  json: (projectId: string, fileId: string) => ["config", "json", projectId, fileId] as const,
};

export function useConfigFiles(projectId: string) {
  return useQuery({
    queryKey: configKeys.files(projectId),
    queryFn: () => ipc.listConfigFiles(projectId),
  });
}

export function useDotenv(projectId: string, fileId: string) {
  return useQuery({
    queryKey: configKeys.dotenv(projectId, fileId),
    queryFn: () => ipc.readDotenv(projectId, fileId),
    // A save is checked against the version read here; don't swap it under an edit.
    refetchOnWindowFocus: false,
  });
}

export function useSaveDotenv(projectId: string, fileId: string) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (args: { version: string; changes: EnvChange[] }) =>
      ipc.saveDotenv(projectId, fileId, args.version, args.changes),
    onSuccess: (view) => {
      client.setQueryData(configKeys.dotenv(projectId, fileId), view);
      void client.invalidateQueries({ queryKey: configKeys.files(projectId) });
    },
  });
}

export function useMakePrivate(projectId: string) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (fileId: string) => ipc.makeConfigPrivate(projectId, fileId),
    onSuccess: () => client.invalidateQueries({ queryKey: configKeys.all }),
  });
}

export function useNewClient(projectId: string) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (args: { entry: number; name: string }) =>
      ipc.newClientFile(projectId, args.entry, args.name),
    onSuccess: () => {
      void client.invalidateQueries({ queryKey: configKeys.files(projectId) });
      // The client pickers list the new client too.
      void client.invalidateQueries({ queryKey: queryKeys.projects });
    },
  });
}

export function useJsonConfig(projectId: string, fileId: string) {
  return useQuery({
    queryKey: configKeys.json(projectId, fileId),
    queryFn: () => ipc.readJsonConfig(projectId, fileId),
    refetchOnWindowFocus: false,
  });
}

export function useSaveJson(projectId: string, fileId: string) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (args: { version: string; text: string }) =>
      ipc.saveJsonConfig(projectId, fileId, args.version, args.text),
    onSuccess: (view) => {
      client.setQueryData(configKeys.json(projectId, fileId), view);
      void client.invalidateQueries({ queryKey: configKeys.files(projectId) });
    },
  });
}
