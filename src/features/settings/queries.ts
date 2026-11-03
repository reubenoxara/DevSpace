import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ipc, type NotificationSettings } from "@/lib/ipc";

export const appKeys = {
  notifications: ["notificationSettings"] as const,
  fromApp: ["notificationsFromApp"] as const,
  launchAtLogin: ["launchAtLogin"] as const,
  favourites: ["favourites"] as const,
};

export function useNotificationSettings() {
  return useQuery({ queryKey: appKeys.notifications, queryFn: ipc.notificationSettings });
}

export function useSetNotificationSettings() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (settings: NotificationSettings) => ipc.setNotificationSettings(settings),
    onMutate: (settings) => client.setQueryData(appKeys.notifications, settings),
    onSettled: () => client.invalidateQueries({ queryKey: appKeys.notifications }),
  });
}

export function useNotificationsFromApp() {
  return useQuery({
    queryKey: appKeys.fromApp,
    queryFn: ipc.notificationsFromApp,
    staleTime: Infinity,
  });
}

export function useLaunchAtLogin() {
  const client = useQueryClient();
  const query = useQuery({ queryKey: appKeys.launchAtLogin, queryFn: ipc.launchAtLogin });
  const set = useMutation({
    mutationFn: (on: boolean) => ipc.setLaunchAtLogin(on),
    onSuccess: (status) => client.setQueryData(appKeys.launchAtLogin, status),
    onSettled: () => client.invalidateQueries({ queryKey: appKeys.launchAtLogin }),
  });
  return { ...query, set };
}

export function useFavourites() {
  return useQuery({ queryKey: appKeys.favourites, queryFn: ipc.favourites });
}

export function useSetFavourite() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (a: { projectId: string; toolId: string; on: boolean }) =>
      ipc.setFavourite(a.projectId, a.toolId, a.on),
    onSettled: () => client.invalidateQueries({ queryKey: appKeys.favourites }),
  });
}
