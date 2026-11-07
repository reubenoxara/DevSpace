import { createContext, useContext } from "react";
import type { AppSummary } from "@/lib/ipc";

export const AppContext = createContext<AppSummary | null>(null);

/** The App whose pages are showing, as `listApps` found it. Inside `AppFrame` only. */
export function useCurrentApp(): AppSummary {
  const app = useContext(AppContext);
  if (!app) throw new Error("useCurrentApp is only for an App's own pages.");
  return app;
}
