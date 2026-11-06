import { beforeEach, describe, expect, it, vi } from "vitest";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { makeManifest, makeParam, makeProject, makeRun, makeTool } from "@/test/fixtures";
import { IpcError, ipc, resetIpc } from "@/test/ipc-mock";
import { renderApp } from "@/test/render";

vi.mock("@/lib/ipc", () => import("@/test/ipc-mock"));
vi.mock("@/features/runs/Terminal", () => import("@/test/terminal-mock"));

describe("Run form", () => {
  beforeEach(() => {
    resetIpc();
    ipc.listProjects.mockResolvedValue([makeProject()]);
  });

  it("builds fields from the tool's params and env inputs", async () => {
    renderApp("/tools/jira-pickup/pickup?tab=run");

    const args = await screen.findByRole("group", { name: "Arguments" });
    expect(within(args).getByRole("combobox", { name: /Client/ })).toBeInTheDocument();
    expect(within(args).getByText("Required")).toBeInTheDocument();
    expect(within(args).getByLabelText("Tickets")).toBeInTheDocument();

    const env = screen.getByRole("group", { name: "Environment" });
    expect(within(env).getByRole("switch", { name: "Dry run" })).not.toBeChecked();
    expect(within(env).getByText("DRY_RUN")).toBeInTheDocument();
  });

  it("starts from the last run's inputs and shows the command Rust would run", async () => {
    ipc.lastInputs.mockResolvedValue({ params: { client: "FP_BAU" }, env: { DRY_RUN: true } });
    ipc.previewCommand.mockResolvedValue({
      fromClients: [],
      argv: ["./agent-pickup.sh", "FP_BAU"],
      env: { DRY_RUN: "1" },
      errors: {},
    });
    renderApp("/tools/jira-pickup/pickup?tab=run");

    expect(await screen.findByRole("switch", { name: "Dry run" })).toBeChecked();
    expect(screen.getByRole("combobox", { name: /Client/ })).toHaveTextContent("FP_BAU");
    expect(await screen.findByLabelText("Command to run")).toHaveTextContent(
      "$ DRY_RUN=1 ./agent-pickup.sh FP_BAU",
    );
  });

  it("adds tickets as tags and previews them", async () => {
    const user = userEvent.setup();
    renderApp("/tools/jira-pickup/pickup?tab=run");

    await user.type(await screen.findByLabelText("Tickets"), "PXM-1 PXM-2 ");

    expect(screen.getByRole("button", { name: "Remove PXM-1" })).toBeInTheDocument();
    await waitFor(() =>
      expect(ipc.previewCommand).toHaveBeenLastCalledWith(
        "jira-pickup",
        "pickup",
        expect.objectContaining({
          params: expect.objectContaining({ tickets: ["PXM-1", "PXM-2"] }),
        }),
      ),
    );
  });

  it("shows input errors instead of starting", async () => {
    const user = userEvent.setup();
    ipc.previewCommand.mockResolvedValue({
      fromClients: [],
      argv: null,
      env: {},
      errors: { client: "Required" },
    });
    renderApp("/tools/jira-pickup/pickup?tab=run");

    await screen.findByText("Fill in the required inputs to see the command.");
    await user.click(screen.getByRole("button", { name: "Run" }));

    expect(await screen.findByText("Fix the highlighted inputs to run.")).toBeInTheDocument();
    expect(screen.getByRole("combobox", { name: /Client/ })).toHaveAccessibleDescription(
      /Required/,
    );
    expect(ipc.startRun).not.toHaveBeenCalled();
  });

  it("starts the run and opens it", async () => {
    const user = userEvent.setup();
    const inputs = { params: { client: "FP_BAU" }, env: {} };
    ipc.lastInputs.mockResolvedValue(inputs);
    ipc.startRun.mockResolvedValue(makeRun({ id: "new-run" }));
    ipc.getRun.mockResolvedValue(makeRun({ id: "new-run" }));
    renderApp("/tools/jira-pickup/pickup?tab=run");

    await user.click(await screen.findByRole("button", { name: "Run" }));

    expect(ipc.startRun).toHaveBeenCalledWith("jira-pickup", "pickup", inputs, false);
    expect(await screen.findByTestId("terminal")).toBeInTheDocument();
    expect(ipc.getRun).toHaveBeenCalledWith("new-run");
  });

  it("shows errors Rust returns for the inputs", async () => {
    const user = userEvent.setup();
    ipc.startRun.mockImplementation(() =>
      Promise.reject(
        new IpcError({ kind: "invalidInputs", message: { client: "No client called `ACME`" } }),
      ),
    );
    renderApp("/tools/jira-pickup/pickup?tab=run");

    await user.click(await screen.findByRole("button", { name: "Run" }));

    expect(await screen.findByText("No client called `ACME`")).toBeInTheDocument();
  });

  it("asks before running a tool with a warning", async () => {
    const user = userEvent.setup();
    const tool = makeTool({
      id: "lookup",
      name: "Delete update tickets",
      kind: "script",
      command: ["node", "jira-lookup.js"],
      params: [],
      env: [],
      confirm: "This permanently deletes tickets.",
    });
    ipc.listProjects.mockResolvedValue([
      makeProject({ manifest: makeManifest({ id: "scripts", name: "Scripts", tools: [tool] }) }),
    ]);
    ipc.previewCommand.mockResolvedValue({
      fromClients: [],
      argv: ["node", "jira-lookup.js"],
      env: {},
      errors: {},
    });
    ipc.startRun.mockResolvedValue(makeRun({ id: "r2" }));
    ipc.getRun.mockResolvedValue(makeRun({ id: "r2" }));
    renderApp("/tools/scripts/lookup?tab=run");

    const command = await screen.findByLabelText("Command to run");
    await waitFor(() => expect(command).toHaveTextContent("$ node jira-lookup.js"));
    await user.click(screen.getByRole("button", { name: "Run" }));

    const dialog = screen.getByRole("dialog", { name: "Run Delete update tickets?" });
    expect(dialog).toHaveTextContent("This permanently deletes tickets.");
    expect(ipc.startRun).not.toHaveBeenCalled();

    await user.click(within(dialog).getByRole("button", { name: "Run anyway" }));
    expect(ipc.startRun).toHaveBeenCalledWith("scripts", "lookup", expect.anything(), true);
  });

  it("explains interactive tools", async () => {
    ipc.listProjects.mockResolvedValue([
      makeProject({ manifest: makeManifest({ tools: [makeTool({ interactive: true })] }) }),
    ]);
    renderApp("/tools/jira-pickup/pickup?tab=run");

    expect(await screen.findByText(/This tool asks questions while it runs/)).toBeInTheDocument();
  });

  it("lists file suggestions as checkboxes for a multiple file param", async () => {
    const user = userEvent.setup();
    const tool = makeTool({
      id: "test",
      name: "Run tests",
      kind: "script",
      command: ["npx", "playwright", "test", "{specs}"],
      params: [
        makeParam({
          name: "specs",
          type: "file",
          label: "Specs",
          multiple: true,
          glob: "*.spec.ts",
        }),
      ],
      env: [],
    });
    ipc.listProjects.mockResolvedValue([
      makeProject({ manifest: makeManifest({ id: "qa", name: "QA", tools: [tool] }) }),
    ]);
    ipc.listParamFiles.mockResolvedValue(["src/tests/gifts.spec.ts", "src/tests/flowers.spec.ts"]);
    renderApp("/tools/qa/test?tab=run");

    await user.click(await screen.findByRole("checkbox", { name: "src/tests/gifts.spec.ts" }));

    await waitFor(() =>
      expect(ipc.previewCommand).toHaveBeenLastCalledWith(
        "qa",
        "test",
        expect.objectContaining({ params: { specs: ["src/tests/gifts.spec.ts"] } }),
      ),
    );
  });
});
