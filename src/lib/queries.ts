import { useQuery } from "@tanstack/react-query";
import { ipc } from "./ipc";

export const queryKeys = {
  appInfo: ["appInfo"] as const,
};

export function useAppInfo() {
  return useQuery({ queryKey: queryKeys.appInfo, queryFn: ipc.appInfo, staleTime: Infinity });
}
