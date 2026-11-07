import { beforeEach, describe, expect, it, vi } from "vitest";
import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import {
  makeAgentFiles,
  makeManifest,
  makeProject,
  makeTool,
  makeWorkspace,
} from "@/test/fixtures";
import { ipc, resetIpc } from "@/test/ipc-mock";
import { renderApp } from "@/test/render";
import type { ConnectorInfo, ConnectorSettings } from "@/lib/ipc";

vi.mock("@/lib/ipc", () => import("@/test/ipc-mock"));
vi.mock("@/features/config/CodeEditor", () => import("@/test/code-editor-mock"));

const agents = () =>
  makeProject({
    manifest: makeManifest({
      id: "agents",
      name: "Agents",
      agents: "*/agent.json",
      tools: [makeTool({ id: "bug-triage", name: "Bug triage", params: [] })],
    }),
  });

const figma: ConnectorInfo = {
  id: "figma",
  name: "Figma",
  description: "Figma files and frames.",
  login: "FIGMA_TOKEN in the client's settings.",
  reads: [
    {
      id: "figmaFile",
      label: "Files",
      description: "A file's pages and top-level frames.",
      before: null,
    },
    {
      id: "figmaImage",
      label: "Frame images",
      description: "A frame drawn as a PNG.",
      before: "Figma frames the ticket links, as images.",
    },
  ],
  clients: [
    { client: "FP_BAU", connected: true, ready: true, missing: [] },
    { client: "CHILL_FE_CMS", connected: false, ready: false, missing: ["FIGMA_TOKEN"] },
  ],
  usedBy: [{ agent: "bug-triage", before: 1, during: 0 }],
};

const figmaSettings: ConnectorSettings = {
  id: "figma",
  name: "Figma",
  description: "Figma files and frames.",
  login: "Your Figma token, for every client.",
  reads: figma.reads,
  loginKeys: [],
  loginSet: false,
  loginsVersion: "l1",
  repos: [],
  otherRepos: [],
};

beforeEach(() => {
  resetIpc();
  ipc.listWorkspaces.mockResolvedValue([makeWorkspace()]);
  ipc.listProjects.mockResolvedValue([agents()]);
  ipc.agentFiles.mockResolvedValue(makeAgentFiles());
  ipc.connectorLibrary.mockResolvedValue([figma]);
});

describe("Connector library", () => {
  it("lists connectors on the Agents page and opens one in Settings › Connectors", async () => {
    const user = userEvent.setup();
    ipc.connectorSettings.mockResolvedValue([figmaSettings]);
    renderApp("/agents");
    const section = await screen.findByRole("region", { name: "Connectors" });
    const link = await within(section).findByRole("link", { name: /Figma/ });
    expect(link).toHaveTextContent("1 repo");
    expect(link).toHaveTextContent("1 agent");
    expect(link).toHaveAttribute("href", "/settings/connectors/figma");
    await user.click(link);
    expect(await screen.findByRole("heading", { name: "Figma" })).toBeInTheDocument();
    expect(screen.getByRole("navigation", { name: "Breadcrumb" })).toHaveTextContent(
      "DevSpace/Settings/Connectors/Figma",
    );
  });
});
