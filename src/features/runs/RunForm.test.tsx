import { beforeEach, describe, expect, it, vi } from "vitest";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { makeManifest, makeParam, makeProject, makeRun, makeTool } from "@/test/fixtures";
import { IpcError, ipc, resetIpc } from "@/test/ipc-mock";
import { renderApp } from "@/test/render";

vi.mock("@/lib/ipc", () => import("@/test/ipc-mock"));
vi.mock("@/features/runs/Terminal", () => import("@/test/terminal-mock"));

describe("Run form", () => {
  it("says what a runner agent reads for the repo picked", async () => {
    const tool = makeTool({
      id: "code-review",
      name: "Code review",
      command: ["/Applications/DevSpace.app/Contents/MacOS/DevSpace", "__agent", "code-review"],
    });
    ipc.listProjects.mockResolvedValue([
      makeProject({ manifest: makeManifest({ id: "agents", tools: [tool] }) }),
    ]);
    ipc.lastInputs.mockResolvedValue({ params: { client: "CMS_Backend" }, env: {} });
    ipc.agentConnectorLines.mockResolvedValue([
      {
        service: "jira",
        name: "Jira",
        reads: ["Issues"],
        ready: true,
        skipped: false,
        detail: "chill.atlassian.net · CDC",
        missing: [],
      },
      {
        service: "sigrid",
        name: "Sigrid",
        reads: ["Security findings"],
        ready: false,
        skipped: true,
        detail: "not set up for this repo, skipped",
        missing: [],
      },
      {
        service: "figma",
        name: "Figma",
        reads: ["Frames"],
        ready: false,
        skipped: false,
        detail: null,
        missing: ["FIGMA_TOKEN"],
      },
    ]);
    renderApp("/tools/agents/code-review?tab=run");

    const reads = await screen.findByRole("region", { name: "What it reads" });
    expect(ipc.agentConnectorLines).toHaveBeenCalledWith("agents", "code-review", "CMS_Backend");
    expect(reads).toHaveTextContent("What it reads for CMS_Backend");
    expect(reads).toHaveTextContent("chill.atlassian.net · CDC");
    expect(reads).toHaveTextContent("Not set up for CMS_Backend, skipped");
    expect(within(reads).getByRole("link", { name: "Settings" })).toHaveAttribute(
      "href",
      "/settings/connectors/figma",
    );
  });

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

describe("Run form for a runner agent", () => {
  const agent = () =>
    makeTool({
      id: "bug-triage",
      name: "Bug triage",
      command: ["/Apps/DevSpace", "__agent", "bug-triage", "--client", "{client}"],
      params: [makeParam({ name: "client", type: "client", label: "Client", required: true })],
      env: [
        makeParam({ name: "DRY_RUN", type: "boolean", label: "Dry run" }),
        makeParam({
          name: "CLAUDE_ACCOUNT",
          type: "enum",
          label: "Claude account",
          options: ["home", "work"],
        }),
        makeParam({
          name: "CLAUDE_MODEL",
          type: "enum",
          label: "Model",
          options: [
            { value: "opus", label: "Opus (latest)" },
            { value: "sonnet", label: "Sonnet (latest)" },
            { value: "claude-opus-5-5", label: "Opus 5.5" },
          ],
        }),
        makeParam({
          name: "CLAUDE_EFFORT",
          type: "enum",
          label: "Effort",
          options: ["low", "medium", "high", "xhigh", "max"],
        }),
      ],
    });

  beforeEach(() => {
    resetIpc();
    ipc.listProjects.mockResolvedValue([
      makeProject({
        manifest: makeManifest({ tools: [agent()] }),
        clients: ["Chill_Backend", "Chill_Frontend", "OLD_ONE"],
        clientOptions: [
          { name: "Chill_Backend", group: "Chill" },
          { name: "Chill_Frontend", group: "Chill" },
          { name: "OLD_ONE", group: null },
        ],
      }),
    ]);
    ipc.listClaudeAccounts.mockResolvedValue({
      accounts: [],
      failover: false,
      models: [
        { value: "opus", label: "Opus (latest)" },
        { value: "claude-opus-5-5", label: "Opus 5.5" },
      ],
      efforts: ["low", "medium", "high", "xhigh", "max"],
      displayDir: "~/Library/Application Support/DevSpace/clients/claude-accounts",
    });
  });

  it("shows the account, model and effort under Claude, each Default when empty", async () => {
    const user = userEvent.setup();
    renderApp("/tools/jira-pickup/bug-triage?tab=run");

    const claude = await screen.findByRole("group", { name: "Claude" });
    // Not as raw env names, and not under Environment.
    expect(within(claude).queryByText("CLAUDE_ACCOUNT")).toBeNull();
    const env = screen.getByRole("group", { name: "Environment" });
    expect(within(env).queryByText(/CLAUDE_/)).toBeNull();
    expect(within(env).getByRole("switch", { name: "Dry run" })).toBeInTheDocument();

    const account = within(claude).getByRole("combobox", { name: "Account" });
    expect(account).toHaveTextContent("Default");
    expect(within(claude).getByRole("combobox", { name: "Effort" })).toHaveTextContent("Default");
    expect(within(claude).getByRole("combobox", { name: "Model" })).toHaveTextContent("Default");

    await user.click(account);
    await user.click(await screen.findByRole("option", { name: "work" }));
    await user.click(within(claude).getByRole("combobox", { name: "Model" }));
    await user.click(await screen.findByRole("option", { name: "Sonnet (latest)" }));
    await user.click(within(claude).getByRole("combobox", { name: "Effort" }));
    await user.click(await screen.findByRole("option", { name: "max" }));
    await waitFor(() =>
      expect(ipc.previewCommand).toHaveBeenLastCalledWith(
        "jira-pickup",
        "bug-triage",
        expect.objectContaining({
          env: expect.objectContaining({
            CLAUDE_ACCOUNT: "work",
            CLAUDE_MODEL: "sonnet",
            CLAUDE_EFFORT: "max",
          }),
        }),
      ),
    );
  });

  it("names the account's own model in Model's Default", async () => {
    const user = userEvent.setup();
    ipc.listClaudeAccounts.mockResolvedValue({
      accounts: [
        {
          name: "work",
          model: "claude-opus-5-5",
          effort: null,
          added: "2026-11-01",
          expiresOn: "2027-11-01",
          expiresSoon: false,
          expired: false,
          failover: true,
          isDefault: false,
          tokenSet: true,
          tokenHint: "••••wxyz",
          pausedUntil: null,
          usedBy: [],
          version: "w1",
          displayPath: "~/work.env",
        },
      ],
      failover: false,
      models: [
        { value: "opus", label: "Opus (latest)" },
        { value: "claude-opus-5-5", label: "Opus 5.5" },
      ],
      efforts: ["low", "medium", "high", "xhigh", "max"],
      displayDir: "~/Library/Application Support/DevSpace/clients/claude-accounts",
    });
    renderApp("/tools/jira-pickup/bug-triage?tab=run");

    const claude = await screen.findByRole("group", { name: "Claude" });
    await user.click(within(claude).getByRole("combobox", { name: "Account" }));
    await user.click(await screen.findByRole("option", { name: "work" }));
    expect(within(claude).getByRole("combobox", { name: "Model" })).toHaveTextContent(
      "Default (Opus 5.5)",
    );
  });

  it("groups repos under their client in the client picker", async () => {
    const user = userEvent.setup();
    renderApp("/tools/jira-pickup/bug-triage?tab=run");

    await user.click(await screen.findByRole("combobox", { name: /Client/ }));
    const chill = await screen.findByRole("group", { name: "Chill" });
    expect(
      within(chill).getByRole("option", { name: "Chill › Chill_Backend" }),
    ).toBeInTheDocument();
    expect(
      within(chill).getByRole("option", { name: "Chill › Chill_Frontend" }),
    ).toBeInTheDocument();
    const loose = screen.getByRole("group", { name: "Not in a client" });
    expect(within(loose).getByRole("option", { name: "OLD_ONE" })).toBeInTheDocument();
    await user.click(within(chill).getByRole("option", { name: "Chill › Chill_Backend" }));
    expect(screen.getByRole("combobox", { name: /Client/ })).toHaveTextContent(
      "Chill › Chill_Backend",
    );
  });

  it("lists only the repos an agent marked for some clients is for", async () => {
    const user = userEvent.setup();
    ipc.listProjects.mockResolvedValue([
      makeProject({
        manifest: makeManifest({ tools: [{ ...agent(), for: { repos: ["chill_frontend"] } }] }),
        clients: ["Chill_Backend", "Chill_Frontend", "OLD_ONE"],
        clientOptions: [
          { name: "Chill_Backend", group: "Chill" },
          { name: "Chill_Frontend", group: "Chill" },
          { name: "OLD_ONE", group: null },
        ],
      }),
    ]);
    renderApp("/tools/jira-pickup/bug-triage?tab=run");

    await user.click(await screen.findByRole("combobox", { name: /Client/ }));
    const chill = await screen.findByRole("group", { name: "Chill" });
    expect(
      within(chill)
        .getAllByRole("option")
        .map((o) => o.textContent),
    ).toEqual(["Chill › Chill_Frontend"]);
    expect(screen.queryByRole("option", { name: "OLD_ONE" })).toBeNull();
  });
});
