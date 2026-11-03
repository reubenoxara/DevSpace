import { beforeEach, describe, expect, it, vi } from "vitest";
import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { makeManifest, makeProject, makeTool, makeWorkspace } from "@/test/fixtures";
import { ipc, resetIpc } from "@/test/ipc-mock";
import { renderApp } from "@/test/render";

vi.mock("@/lib/ipc", () => import("@/test/ipc-mock"));

const pickup = makeProject();
const workflows = makeProject({
  id: "fp-bau",
  name: "FP BAU",
  displayDir: "~/Workspace/oxara/Workflows/fp-bau",
  manifestPath: "/Users/test/Workspace/oxara/Workflows/fp-bau/devspace.json",
  manifest: makeManifest({
    id: "fp-bau",
    name: "FP BAU",
    tools: [
      makeTool({
        id: "sync",
        name: "Sprint sync",
        kind: "script",
        description: "Clone the sprint's tickets.",
        params: [],
        env: [],
        command: ["node", "bau-jira-sync.js"],
        confirm: "Writes to Jira.",
      }),
    ],
  }),
});
const broken = makeProject({
  manifest: null,
  name: "chill-cms",
  manifestPath: "/Users/test/Workspace/oxara/Workflows/chill-cms/devspace.json",
  errors: ["tools[0].kind: unknown variant `bot`, expected `script` or `agent`"],
});

describe("Tools page", () => {
  beforeEach(resetIpc);

  it("asks for a workspace folder when there are none", async () => {
    renderApp("/tools");
    expect(await screen.findByText("No tools yet")).toBeInTheDocument();
  });

  it("says when workspaces have no manifests", async () => {
    ipc.listWorkspaces.mockResolvedValue([makeWorkspace()]);
    renderApp("/tools");
    expect(await screen.findByText("No manifests found")).toBeInTheDocument();
  });

  it("lists tools grouped by project, with kind and badges", async () => {
    ipc.listWorkspaces.mockResolvedValue([makeWorkspace()]);
    ipc.listProjects.mockResolvedValue([workflows, pickup]);
    renderApp("/tools");

    const fp = await screen.findByRole("region", { name: "FP BAU" });
    const sync = within(fp).getByRole("link", { name: /Sprint sync/ });
    expect(sync).toHaveAttribute("href", "/tools/fp-bau/sync");
    expect(within(sync).getByText("Script")).toBeInTheDocument();
    expect(within(sync).getByText("Asks first")).toBeInTheDocument();

    const jira = screen.getByRole("region", { name: "Jira pickup" });
    expect(within(jira).getByText("~/Workspace/oxara/Agents/jira-pickup")).toBeInTheDocument();
    expect(within(jira).getByRole("link", { name: /Pick up tickets/ })).toHaveTextContent("Agent");
  });

  it("lists a broken manifest with its errors and no tools", async () => {
    ipc.listWorkspaces.mockResolvedValue([makeWorkspace()]);
    ipc.listProjects.mockResolvedValue([broken]);
    renderApp("/tools");

    const section = await screen.findByRole("region", { name: "chill-cms" });
    const alert = within(section).getByRole("alert");
    expect(alert).toHaveTextContent("This manifest has a problem");
    expect(alert).toHaveTextContent("tools[0].kind: unknown variant `bot`");
    expect(within(section).queryByRole("link")).not.toBeInTheDocument();
  });

  it("filters tools by name, description or project", async () => {
    const user = userEvent.setup();
    ipc.listWorkspaces.mockResolvedValue([makeWorkspace()]);
    ipc.listProjects.mockResolvedValue([workflows, pickup]);
    renderApp("/tools");

    const search = await screen.findByRole("searchbox", { name: "Search tools" });
    await user.type(search, "sprint");
    expect(screen.getByRole("region", { name: "FP BAU" })).toBeInTheDocument();
    expect(screen.queryByRole("region", { name: "Jira pickup" })).not.toBeInTheDocument();

    await user.clear(search);
    await user.type(search, "nothing like this");
    expect(screen.getByText("No tools match “nothing like this”.")).toBeInTheDocument();
  });

  it("rescans on request", async () => {
    const user = userEvent.setup();
    ipc.listWorkspaces.mockResolvedValue([makeWorkspace()]);
    ipc.rescanProjects.mockResolvedValue([pickup]);
    renderApp("/tools");

    await user.click(await screen.findByRole("button", { name: "Rescan" }));

    expect(ipc.rescanProjects).toHaveBeenCalledOnce();
    expect(await screen.findByRole("region", { name: "Jira pickup" })).toBeInTheDocument();
  });
});
