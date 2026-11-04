import { beforeEach, describe, expect, it, vi } from "vitest";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import {
  makeAgentFiles,
  makeCustomTool,
  makeManifest,
  makeProject,
  makeTool,
  makeWorkspace,
} from "@/test/fixtures";
import { ipc, resetIpc } from "@/test/ipc-mock";
import { renderApp } from "@/test/render";
import type { ToolInfo } from "@/lib/ipc";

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

const library = (tools: ToolInfo[]) => ({
  displayDir: "~/Workspace/oxara/DevSpace/agents/tools",
  tools,
});

beforeEach(() => {
  resetIpc();
  ipc.listWorkspaces.mockResolvedValue([makeWorkspace()]);
  ipc.listProjects.mockResolvedValue([agents()]);
  ipc.agentFiles.mockResolvedValue(makeAgentFiles());
  ipc.saveAgentFiles.mockImplementation(async () => makeAgentFiles());
});

describe("Tool library", () => {
  it("makes a new tool from a template and opens it", async () => {
    const user = userEvent.setup();
    ipc.saveTool.mockResolvedValue(library([makeCustomTool()]));
    renderApp("/agents");

    const section = await screen.findByRole("region", { name: "Tools" });
    expect(await within(section).findByText("No tools yet.")).toBeInTheDocument();
    await user.click(within(section).getByRole("button", { name: "New tool" }));
    const dialog = await screen.findByRole("dialog", { name: "New tool" });
    const name = within(dialog).getByLabelText("Name");
    await user.type(name, "Routes.exe");
    expect(within(dialog).getByRole("button", { name: "Create tool" })).toBeDisabled();
    await user.clear(name);
    await user.type(name, "routes");
    ipc.toolLibrary.mockResolvedValue(library([makeCustomTool()]));
    await user.click(within(dialog).getByRole("button", { name: "Create tool" }));

    await waitFor(() => expect(ipc.saveTool).toHaveBeenCalled());
    const [projectId, file, version, text] = ipc.saveTool.mock.calls[0];
    expect([projectId, file, version]).toEqual(["agents", "routes.sh", "missing"]);
    expect(text).toMatch(/^#!\/bin\/sh\n# description:/);
    expect(await screen.findByRole("heading", { name: "routes.sh" })).toBeInTheDocument();
  });

  it("edits a tool after a diff, and says who uses it", async () => {
    const user = userEvent.setup();
    ipc.toolLibrary.mockResolvedValue(library([makeCustomTool({ usedBy: ["bug-triage"] })]));
    ipc.saveTool.mockResolvedValue(library([makeCustomTool({ usedBy: ["bug-triage"] })]));
    renderApp("/agents/agents/tools/routes.sh");

    expect(await screen.findByRole("link", { name: "bug-triage" })).toBeInTheDocument();
    const editor = screen.getByRole("textbox", { name: "tools/routes.sh" });
    await user.type(editor, "echo more");
    await user.click(screen.getByRole("button", { name: "Review and save" }));
    const dialog = await screen.findByRole("dialog", { name: "Save routes.sh?" });
    expect(dialog).toHaveTextContent("bug-triage uses it from the next run.");
    expect(within(dialog).getByLabelText("Diff")).toHaveTextContent("echo ok+echo more");
    await user.click(within(dialog).getByRole("button", { name: "Save" }));
    await waitFor(() =>
      expect(ipc.saveTool).toHaveBeenCalledWith(
        "agents",
        "routes.sh",
        "5-60",
        expect.stringContaining("echo more"),
      ),
    );
  });

  it("deletes a tool, warning which agents still tick it", async () => {
    const user = userEvent.setup();
    ipc.toolLibrary.mockResolvedValue(library([makeCustomTool({ usedBy: ["bug-triage"] })]));
    ipc.saveTool.mockResolvedValue(library([]));
    renderApp("/agents/agents/tools/routes.sh");

    await user.click(await screen.findByRole("button", { name: "Delete" }));
    const dialog = await screen.findByRole("dialog", { name: "Delete routes.sh?" });
    expect(dialog).toHaveTextContent("bug-triage still ticks it");
    await user.click(within(dialog).getByRole("button", { name: "Delete" }));
    await waitFor(() =>
      expect(ipc.saveTool).toHaveBeenCalledWith("agents", "routes.sh", "5-60", null),
    );
  });
});

describe("Agent tab's tools", () => {
  it("ticks tools from the library, written to agent.json", async () => {
    const user = userEvent.setup();
    ipc.toolLibrary.mockResolvedValue(
      library([makeCustomTool(), makeCustomTool({ file: "pages.js", description: "Pages." })]),
    );
    renderApp("/agents/agents/bug-triage?tab=agent");

    const nav = await screen.findByRole("navigation", { name: "Agent files" });
    expect(within(nav).queryByRole("button", { name: "Add tool" })).not.toBeInTheDocument();
    await user.click(within(nav).getByRole("button", { name: "Tools" }));
    const section = await screen.findByRole("region", { name: "Tools" });
    await user.click(within(section).getByRole("checkbox", { name: "routes.sh" }));
    await user.click(within(section).getByRole("checkbox", { name: "pages.js" }));

    await user.click(screen.getByRole("button", { name: "Review and save" }));
    const dialog = await screen.findByRole("dialog", { name: "Save these changes?" });
    expect(within(dialog).getByLabelText("Diff")).toHaveTextContent(
      '+ "tools": ["pages.js", "routes.sh"],',
    );
    await user.click(within(dialog).getByRole("button", { name: "Save" }));
    await waitFor(() => expect(ipc.saveAgentFiles).toHaveBeenCalled());
    expect(JSON.parse(ipc.saveAgentFiles.mock.calls[0][2][0].text!).tools).toEqual([
      "pages.js",
      "routes.sh",
    ]);
  });
});
