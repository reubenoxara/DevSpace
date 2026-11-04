import { beforeEach, describe, expect, it, vi } from "vitest";
import { screen, waitFor, within } from "@testing-library/react";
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
import type { ConnectorInfo } from "@/lib/ipc";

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
    { client: "FP_BAU", ready: true, missing: [] },
    { client: "CHILL_FE_CMS", ready: false, missing: ["FIGMA_TOKEN"] },
  ],
  usedBy: [{ agent: "bug-triage", before: 1, during: 0 }],
};

beforeEach(() => {
  resetIpc();
  ipc.listWorkspaces.mockResolvedValue([makeWorkspace()]);
  ipc.listProjects.mockResolvedValue([agents()]);
  ipc.agentFiles.mockResolvedValue(makeAgentFiles());
  ipc.connectorLibrary.mockResolvedValue([figma]);
});

describe("Connector library", () => {
  it("lists connectors on the Agents page and opens one", async () => {
    const user = userEvent.setup();
    renderApp("/agents");
    const section = await screen.findByRole("region", { name: "Connectors" });
    const link = await within(section).findByRole("link", { name: /Figma/ });
    expect(link).toHaveTextContent("1/2 clients");
    await user.click(link);
    expect(await screen.findByRole("heading", { name: "Figma" })).toBeInTheDocument();
    expect(screen.getByRole("navigation", { name: "Breadcrumb" })).toHaveTextContent(
      "DevSpace/Agents/Figma",
    );
  });

  it("shows reads, each client's login with a Test, and who uses it", async () => {
    const user = userEvent.setup();
    ipc.testConnector.mockResolvedValue("Signed in to Figma as reuben.");
    renderApp("/agents/agents/connectors/figma");

    const reads = await screen.findByRole("region", { name: "Reads" });
    expect(reads).toHaveTextContent("During only");
    expect(reads).toHaveTextContent("Before the run: Figma frames the ticket links, as images.");
    const logins = screen.getByRole("region", { name: "Logins" });
    expect(logins).toHaveTextContent("Needs FIGMA_TOKEN");
    expect(within(logins).getByRole("button", { name: "Test CHILL_FE_CMS" })).toBeDisabled();
    await user.click(within(logins).getByRole("button", { name: "Test FP_BAU" }));
    await waitFor(() =>
      expect(ipc.testConnector).toHaveBeenCalledWith("agents", "figma", "FP_BAU"),
    );
    expect(await within(logins).findByText("Signed in to Figma as reuben.")).toBeInTheDocument();
    expect(screen.getByRole("region", { name: "Used by" })).toHaveTextContent("bug-triage1 before");
  });
});
