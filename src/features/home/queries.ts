import { useEffect } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ipc } from "@/lib/ipc";

export const homeKeys = {
  summary: ["home"] as const,
};

/**
 * Everything Home shows, shared with the sidebar's count. Runs, pipelines and
 * orchestrations change in their own processes and send no event, so it's
 * re-read every five seconds, as the Runs page's queue is.
 */
export function useHomeSummary() {
  return useQuery({
    queryKey: homeKeys.summary,
    queryFn: ipc.homeSummary,
    refetchInterval: 5000,
  });
}

/** How many things wait on the user, as the menu bar counts them. */
export function useNeedsYouCount(): number {
  return useHomeSummary().data?.needsYou.length ?? 0;
}

/** Re-reads Home when a service or the scanned projects change. Mount on Home. */
export function useHomeListeners() {
  const client = useQueryClient();
  useEffect(() => {
    const refresh = () => void client.invalidateQueries({ queryKey: homeKeys.summary });
    const unlisten: (() => void)[] = [];
    let cancelled = false;
    for (const listen of [ipc.onServicesChanged, ipc.onProjectsChanged]) {
      listen(refresh)
        .then((fn) => (cancelled ? fn() : unlisten.push(fn)))
        .catch(() => {
          // Not inside Tauri: nothing to listen to.
        });
    }
    return () => {
      cancelled = true;
      unlisten.forEach((fn) => fn());
    };
  }, [client]);
}

/** Lets a paused account's queued runs start, as the Runs page's Resume now does. */
export function useResumeAccount() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (account: string) => ipc.resumeAccount(account),
    onSuccess: () =>
      Promise.all([
        client.invalidateQueries({ queryKey: homeKeys.summary }),
        client.invalidateQueries({ queryKey: ["runQueue"] }),
      ]),
  });
}

/**
 * Marks a finished run as opened, or its refused calls as looked at, once
 * `ready`; Home and the sidebar's count are re-read if that changed anything.
 */
export function useMarkSeen(runId: string, what: "run" | "refusals", ready: boolean) {
  const client = useQueryClient();
  useEffect(() => {
    if (!ready) return;
    const mark = what === "run" ? ipc.markRunSeen : ipc.markRefusalsSeen;
    void mark(runId)
      .then((changed) => {
        if (changed) void client.invalidateQueries({ queryKey: homeKeys.summary });
      })
      .catch(() => {});
  }, [runId, what, ready, client]);
}
