import { beforeEach, describe, expect, it, vi } from "vitest";
import { screen, within } from "@testing-library/react";
import { makeManifest, makeParam, makeProject, makeTool } from "@/test/fixtures";
import { ipc, resetIpc } from "@/test/ipc-mock";
import { renderApp } from "@/test/render";

vi.mock("@/lib/ipc", () => import("@/test/ipc-mock"));

describe("Tool page", () => {
  beforeEach(resetIpc);

  it("shows the command, inputs and clients", async () => {
    ipc.listProjects.mockResolvedValue([makeProject()]);
    renderApp("/tools/jira-pickup/pickup");

    expect(
      await screen.findByRole("heading", { level: 1, name: "Pick up tickets" }),
    ).toBeInTheDocument();
    expect(screen.getByLabelText("Command")).toHaveTextContent(
      "$ ./agent-pickup.sh {client} {tickets}",
    );

    const args = screen.getByRole("region", { name: "Arguments" });
    const client = within(args).getByRole("row", { name: /Client/ });
    expect(client).toHaveTextContent("Required");
    expect(client).toHaveTextContent("{client}");
    expect(within(args).getByRole("row", { name: /Tickets/ })).toHaveTextContent("string[]");

    const env = screen.getByRole("region", { name: "Environment" });
    expect(within(env).getByRole("row", { name: /Dry run/ })).toHaveTextContent("DRY_RUN");

    const details = screen.getByRole("complementary", { name: "Details" });
    expect(within(details).getByText("FP_BAU")).toBeInTheDocument();
    expect(within(details).getByText("~/Workspace/oxara/Agents/jira-pickup")).toBeInTheDocument();
    expect(
      within(details).getByText("~/Workspace/oxara/DevSpace/manifests/jira-pickup.devspace.json"),
    ).toBeInTheDocument();
    expect(screen.getByRole("navigation", { name: "Breadcrumb" })).toHaveTextContent(
      "DevSpace/Scripts/Jira pickup/Pick up tickets",
    );
  });

  it("shows groups, enum options and the confirmation warning", async () => {
    const tool = makeTool({
      id: "figma",
      name: "Figma to Jira",
      kind: "script",
      command: ["node", "figma-to-jira.js", "{mode}", ["--only", "{only}"]],
      params: [
        makeParam({
          name: "mode",
          type: "enum",
          default: "--print",
          options: [{ value: "--print", label: "Print the tickets" }, "--jira"],
        }),
        makeParam({ name: "only", type: "string" }),
      ],
      env: [],
      confirm: "This writes to Jira.",
    });
    ipc.listProjects.mockResolvedValue([
      makeProject({
        manifest: makeManifest({ id: "chill-cms", name: "Chill CMS", tools: [tool] }),
      }),
    ]);
    renderApp("/tools/chill-cms/figma");

    expect(await screen.findByLabelText("Command")).toHaveTextContent(
      "$ node figma-to-jira.js {mode} [--only {only}]",
    );
    expect(screen.getByRole("note")).toHaveTextContent("This writes to Jira.");

    const mode = screen.getByRole("row", { name: /mode/ });
    expect(mode).toHaveTextContent("--print Print the tickets");
    expect(mode).toHaveTextContent("--jira");
    expect(screen.queryByRole("region", { name: "Environment" })).not.toBeInTheDocument();
  });

  it("says when the tool doesn't exist", async () => {
    ipc.listProjects.mockResolvedValue([makeProject()]);
    renderApp("/tools/jira-pickup/nope");

    expect(await screen.findByText("This tool isn't in any manifest")).toBeInTheDocument();
  });
});
