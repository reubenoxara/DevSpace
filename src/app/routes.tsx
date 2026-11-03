import type { RouteObject } from "react-router";
import { Navigate } from "react-router";
import { AppShell } from "./AppShell";
import { NotFound } from "./NotFound";
import { ToolsPage } from "@/features/tools/ToolsPage";
import { RunsPage } from "@/features/runs/RunsPage";
import { SchedulesPage } from "@/features/schedules/SchedulesPage";
import { SettingsPage } from "@/features/settings/SettingsPage";

/** Each route's `handle.crumb` is shown in the top bar's breadcrumbs. */
export type RouteHandle = { crumb?: string };

export const routes: RouteObject[] = [
  {
    element: <AppShell />,
    children: [
      { index: true, element: <Navigate to="/tools" replace /> },
      { path: "tools", element: <ToolsPage />, handle: { crumb: "Tools" } },
      { path: "runs", element: <RunsPage />, handle: { crumb: "Runs" } },
      { path: "schedules", element: <SchedulesPage />, handle: { crumb: "Schedules" } },
      { path: "settings", element: <SettingsPage />, handle: { crumb: "Settings" } },
      { path: "*", element: <NotFound />, handle: { crumb: "Not found" } },
    ],
  },
];
