import type { ComponentType } from "react";
import type { RouteObject } from "react-router";
import { Navigate } from "react-router";
import { AppShell } from "./AppShell";
import { NotFound } from "./NotFound";
import { HomePage } from "@/features/home/HomePage";
import { ToolsPage } from "@/features/tools/ToolsPage";
import { AgentCrumb, ToolCrumb, ToolPage } from "@/features/tools/ToolPage";
import { AgentsPage } from "@/features/agent-editor/AgentsPage";
import { PluginCrumb, PluginPage } from "@/features/agent-editor/PluginLibrary";
import { CustomToolCrumb, CustomToolPage } from "@/features/agent-editor/ToolLibrary";
import { EvaluationCrumb, EvaluationPage } from "@/features/agent-editor/Evaluate";
import { ConnectorCrumb, ConnectorPage } from "@/features/agent-editor/ConnectorLibrary";
import { PipelinesPage } from "@/features/pipelines/PipelinesPage";
import { PipelineCrumb, PipelinePage } from "@/features/pipelines/PipelinePage";
import { PipelineRunCrumb, PipelineRunPage } from "@/features/pipelines/PipelineRunPage";
import { OrchestrationCrumb, OrchestrationPage } from "@/features/pipelines/Orchestrations";
import { RunsPage } from "@/features/runs/RunsPage";
import { RunCrumb, RunPage } from "@/features/runs/RunPage";
import { SchedulesPage } from "@/features/schedules/SchedulesPage";
import { ServiceCrumb, ServicePage } from "@/features/services/ServicePage";
import { SessionCrumb, SessionPage } from "@/features/agents/SessionPage";
import { SettingsPage } from "@/features/settings/SettingsPage";
import { ClientCrumb, ClientPage } from "@/features/settings/clients/ClientPage";
import { ImportClientsPage } from "@/features/settings/clients/ImportClientsPage";

/**
 * Each route's `handle.crumb` is shown in the top bar's breadcrumbs: a fixed
 * label, or a component for crumbs that depend on loaded data.
 */
export type RouteHandle = { crumb?: string | ComponentType };

export const routes: RouteObject[] = [
  {
    element: <AppShell />,
    children: [
      // Home is where DevSpace opens.
      { index: true, element: <HomePage />, handle: { crumb: "Home" } },
      {
        path: "tools",
        handle: { crumb: "Scripts" },
        children: [
          { index: true, element: <ToolsPage /> },
          { path: ":projectId/:toolId", element: <ToolPage />, handle: { crumb: ToolCrumb } },
          {
            path: ":projectId/services/:serviceId",
            element: <ServicePage />,
            handle: { crumb: ServiceCrumb },
          },
        ],
      },
      {
        path: "agents",
        handle: { crumb: "Agents" },
        children: [
          { index: true, element: <AgentsPage /> },
          {
            path: ":projectId/evaluations/:id",
            element: <EvaluationPage />,
            handle: { crumb: EvaluationCrumb },
          },
          {
            path: ":projectId/connectors/:service",
            element: <ConnectorPage />,
            handle: { crumb: ConnectorCrumb },
          },
          {
            path: ":projectId/tools/:file",
            element: <CustomToolPage />,
            handle: { crumb: CustomToolCrumb },
          },
          {
            path: ":projectId/plugins/:name",
            element: <PluginPage />,
            handle: { crumb: PluginCrumb },
          },
          // The same page as a tool's, with the Agent tab.
          { path: ":projectId/:toolId", element: <ToolPage />, handle: { crumb: AgentCrumb } },
        ],
      },
      {
        path: "pipelines",
        handle: { crumb: "Pipelines" },
        children: [
          { index: true, element: <PipelinesPage /> },
          {
            path: "orchestrations/:id",
            element: <OrchestrationPage />,
            handle: { crumb: OrchestrationCrumb },
          },
          {
            path: "runs/:id",
            element: <PipelineRunPage />,
            handle: { crumb: PipelineRunCrumb },
          },
          { path: ":id", element: <PipelinePage />, handle: { crumb: PipelineCrumb } },
        ],
      },
      {
        path: "runs",
        handle: { crumb: "Runs" },
        children: [
          { index: true, element: <RunsPage /> },
          {
            path: "sessions",
            handle: { crumb: "Agent sessions" },
            children: [
              { index: true, element: <Navigate to="/runs?view=sessions" replace /> },
              { path: ":projectId/*", element: <SessionPage />, handle: { crumb: SessionCrumb } },
            ],
          },
          { path: ":runId", element: <RunPage />, handle: { crumb: RunCrumb } },
        ],
      },
      { path: "schedules", element: <SchedulesPage />, handle: { crumb: "Schedules" } },
      {
        path: "settings",
        handle: { crumb: "Settings" },
        children: [
          { index: true, element: <SettingsPage /> },
          // `shared` is the shared settings; no client can have that name.
          { path: "clients/:name", element: <ClientPage />, handle: { crumb: ClientCrumb } },
          {
            path: "import-clients",
            element: <ImportClientsPage />,
            handle: { crumb: "Import clients" },
          },
        ],
      },
      { path: "*", element: <NotFound />, handle: { crumb: "Not found" } },
    ],
  },
];
