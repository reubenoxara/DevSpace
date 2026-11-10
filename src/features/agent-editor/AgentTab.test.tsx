import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import {
  makeAgentFiles,
  makeManifest,
  makePlugin,
  makeProject,
  makeRun,
  makeScheduleView,
  makeTool,
  makeWorkspace,
} from "@/test/fixtures";
import { ipc, resetIpc } from "@/test/ipc-mock";
import { renderApp } from "@/test/render";
import { IpcError } from "@/lib/ipc-error";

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

const PAGE = "/agents/agents/bug-triage?tab=agent";

/** The Agent tab opens on its canvas; most tests start in Settings. */
async function openSettings(user: ReturnType<typeof userEvent.setup>) {
  const nav = await screen.findByRole("navigation", { name: "Agent files" });
  await user.click(within(nav).getByRole("button", { name: "Settings" }));
}

describe("Agent tab", () => {
  beforeEach(() => {
    resetIpc();
    ipc.listProjects.mockResolvedValue([agents()]);
    ipc.agentFiles.mockResolvedValue(makeAgentFiles());
    ipc.saveAgentFiles.mockImplementation(async () => makeAgentFiles());
  });

  it("is only on runner agents' pages", async () => {
    ipc.listProjects.mockResolvedValue([agents(), makeProject()]);
    renderApp("/tools/jira-pickup/pickup");
    await screen.findByRole("tab", { name: "Overview" });
    expect(screen.queryByRole("tab", { name: "Agent" })).not.toBeInTheDocument();
  });

  it("edits the settings and shows the diff before saving", async () => {
    const user = userEvent.setup();
    renderApp(PAGE);

    await openSettings(user);
    const name = await screen.findByLabelText("Name");
    expect(screen.getByRole("tab", { name: "Agent" })).toHaveAttribute("aria-selected", "true");
    expect(
      screen.getByText("Saved in ~/Workspace/oxara/DevSpace/agents/bug-triage"),
    ).toBeInTheDocument();
    await user.clear(name);
    expect(screen.getByText("Give it a name.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Review and save" })).toBeDisabled();
    await user.type(name, "Triage");
    await user.click(screen.getByRole("radio", { name: "Edit" }));
    expect(screen.getByText("1 unsaved change")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Review and save" }));
    const dialog = await screen.findByRole("dialog", { name: "Save these changes?" });
    const diff = within(dialog).getByLabelText("Diff");
    expect(diff).toHaveTextContent('- "name": "Bug triage",+ "name": "Triage",');
    expect(diff).toHaveTextContent('- "permissions": "readOnly",+ "permissions": "edit",');
    expect(diff).not.toHaveTextContent('maxTurns": 40,+');
    await user.click(within(dialog).getByRole("button", { name: "Save" }));

    await waitFor(() => expect(ipc.saveAgentFiles).toHaveBeenCalled());
    const [projectId, agentId, changes] = ipc.saveAgentFiles.mock.calls[0];
    expect([projectId, agentId]).toEqual(["agents", "bug-triage"]);
    expect(changes).toHaveLength(1);
    expect(changes[0]).toMatchObject({ path: "agent.json", version: "1-100" });
    expect(JSON.parse(changes[0].text!)).toMatchObject({ name: "Triage", permissions: "edit" });
  });

  it("runs the agent on pi when chosen, and says what pi lacks", async () => {
    const user = userEvent.setup();
    renderApp(PAGE);
    await openSettings(user);
    expect(
      await screen.findByText("Claude Code runs the agent, with its own sandbox."),
    ).toBeInTheDocument();
    await user.click(screen.getByRole("combobox", { name: "Harness" }));
    await user.click(await screen.findByRole("option", { name: "pi" }));
    expect(screen.getByText(/Its commands get no network/)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Review and save" }));
    const dialog = await screen.findByRole("dialog", { name: "Save these changes?" });
    await user.click(within(dialog).getByRole("button", { name: "Save" }));
    await waitFor(() => expect(ipc.saveAgentFiles).toHaveBeenCalled());
    expect(JSON.parse(ipc.saveAgentFiles.mock.calls[0][2][0].text!).harness).toBe("pi");
  });

  it("opens on the canvas, edits a box in its panel, and gives a sub-agent a tool", async () => {
    const user = userEvent.setup();
    const files = makeAgentFiles();
    ipc.agentFiles.mockResolvedValue({
      ...files,
      files: files.files.map((f) =>
        f.path === "subagents/checker.md"
          ? { ...f, text: "---\nname: checker\ntools: Read\n---\n" }
          : f,
      ),
    });
    renderApp(PAGE);

    const canvas = await screen.findByRole("group", { name: "Agent canvas" });
    expect(within(canvas).getByRole("button", { name: "Ticket: Fetched from Jira" })).toBeVisible();
    expect(
      within(canvas).getByRole("button", { name: /^Report: Starts with size, cause/ }),
    ).toBeVisible();

    await user.click(within(canvas).getByRole("button", { name: "Skill: SKILL.md" }));
    const panel = screen.getByRole("region", { name: "Canvas panel" });
    expect(within(panel).getByRole("textbox", { name: "SKILL.md" })).toBeInTheDocument();
    await user.click(within(panel).getByRole("button", { name: "Close" }));
    expect(screen.queryByRole("region", { name: "Canvas panel" })).not.toBeInTheDocument();

    // Drag Grep from Tools onto the checker sub-agent.
    const data: Record<string, string> = {};
    const dataTransfer = {
      setData: (k: string, v: string) => (data[k] = v),
      getData: (k: string) => data[k] ?? "",
      get types() {
        return Object.keys(data);
      },
      effectAllowed: "",
      dropEffect: "",
    };
    fireEvent.dragStart(within(canvas).getByText("Grep"), { dataTransfer });
    const checker = within(canvas).getByRole("button", { name: "checker: Read" });
    fireEvent.dragOver(checker, { dataTransfer });
    fireEvent.drop(checker, { dataTransfer });
    expect(within(canvas).getByRole("button", { name: "checker: Read, Grep" })).toBeVisible();
    expect(screen.getByText("1 unsaved change")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Review and save" }));
    const dialog = await screen.findByRole("dialog", { name: "Save these changes?" });
    expect(within(dialog).getByLabelText("Diff")).toHaveTextContent("+tools: Read, Grep");
  });

  it("draws a plugin's scripts and roles, and adds a sub-agent for an empty role", async () => {
    const user = userEvent.setup();
    const files = makeAgentFiles();
    ipc.agentFiles.mockResolvedValue({
      ...files,
      def: { ...files.def!, plugins: [{ name: "kit", tools: ["skills/tdd/check.cjs"] }] },
    });
    const kit = makePlugin();
    kit.contents!.skills[0].roles = [
      { name: "checker", description: null, kind: "unnamed" },
      { name: "research", description: "Explores the source", kind: "unnamed" },
    ];
    ipc.pluginLibrary.mockResolvedValue({ displayFile: "plugins.json", plugins: [kit] });
    renderApp(PAGE);

    const canvas = await screen.findByRole("group", { name: "Agent canvas" });
    expect(
      await within(canvas).findByRole("button", { name: "check.cjs: node · tdd" }),
    ).toBeVisible();
    // checker is the agent's own sub-agent; research has none yet.
    expect(
      within(canvas).getByRole("button", { name: "checker: Filled by subagents/checker.md" }),
    ).toBeVisible();
    expect(
      within(canvas).getByRole("button", { name: "research: No sub-agent fills it yet" }),
    ).toBeVisible();
    await user.click(within(canvas).getByRole("button", { name: "Add sub-agent for research" }));
    expect(
      await within(canvas).findByRole("button", {
        name: "research: Filled by subagents/research.md",
      }),
    ).toBeVisible();
    expect(screen.getByText("1 unsaved change")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Review and save" }));
    const dialog = await screen.findByRole("dialog", { name: "Save these changes?" });
    expect(within(dialog).getByLabelText("Diff")).toHaveTextContent(
      "+description: Explores the source",
    );
  });

  it("shows what the last run used on the canvas, and hides it on request", async () => {
    const user = userEvent.setup();
    ipc.agentLastRun.mockResolvedValue({
      sessionId: "bug-triage/out/logs/x.jsonl",
      runId: "r1",
      startedAt: null,
      finished: true,
      isError: false,
      costUsd: 0.48,
      turns: 18,
      uses: [
        { key: "tool:Read", calls: 4, refused: 0 },
        { key: "tool:Bash", calls: 1, refused: 1 },
      ],
    });
    renderApp(PAGE);

    const strip = await screen.findByRole("group", { name: "Last run" });
    expect(strip).toHaveTextContent("$0.48 · 18 turns · 1 refused");
    expect(within(strip).getByRole("link", { name: "Open run" })).toHaveAttribute(
      "href",
      "/runs/r1",
    );
    const canvas = screen.getByRole("group", { name: "Agent canvas" });
    expect(
      within(canvas).getByRole("button", {
        name: /^Tools: .*used 5 times in the last run, 1 refused/,
      }),
    ).toBeInTheDocument();
    await user.click(within(strip).getByRole("switch"));
    expect(within(canvas).queryByText(/refused/)).not.toBeInTheDocument();
  });

  it("tries the agent on a client and ticket, saving first when it changed", async () => {
    const user = userEvent.setup();
    ipc.startRun.mockResolvedValue(makeRun({ id: "r9" }));
    renderApp(PAGE);

    const bar = await screen.findByRole("region", { name: "Try it" });
    const run = within(bar).getByRole("button", { name: "Run" });
    expect(run).toBeDisabled();
    await user.click(within(bar).getByRole("combobox", { name: "Client" }));
    await user.click(await screen.findByRole("option", { name: "FP_BAU" }));
    await user.type(within(bar).getByLabelText("Ticket"), "DE-3102");
    await user.click(run);
    await waitFor(() =>
      expect(ipc.startRun).toHaveBeenCalledWith(
        "agents",
        "bug-triage",
        { params: { client: "FP_BAU", target: "DE-3102" }, env: {} },
        false,
      ),
    );
    expect(ipc.saveAgentFiles).not.toHaveBeenCalled();
  });

  it("adds an input from the canvas, written to agent.json", async () => {
    const user = userEvent.setup();
    renderApp(PAGE);
    const canvas = await screen.findByRole("group", { name: "Agent canvas" });
    await user.click(
      within(canvas).getByRole("button", {
        name: "Inputs: None yet: add notes, a choice or a file",
      }),
    );
    const panel = screen.getByRole("region", { name: "Canvas panel" });
    await user.click(within(panel).getByRole("button", { name: "Add input" }));
    expect(
      within(screen.getByRole("navigation", { name: "Agent files" })).getByRole("button", {
        name: /Inputs/,
      }),
    ).toHaveTextContent("1");
    const row = within(screen.getByRole("group", { name: "Input Notes" }));
    await user.clear(row.getByLabelText("Label"));
    await user.type(row.getByLabelText("Label"), "What you know");
    expect(row.getByLabelText("Name in inputs.json")).toHaveValue("what_you_know");

    await user.click(screen.getByRole("button", { name: "Review and save" }));
    const dialog = await screen.findByRole("dialog", { name: "Save these changes?" });
    expect(within(dialog).getByLabelText("Diff")).toHaveTextContent(
      '+ "inputs": [{ "name": "what_you_know", "label": "What you know", "kind": "longText" }],',
    );
  });

  it("asks the agent's inputs in Try it and passes them to the run", async () => {
    const user = userEvent.setup();
    const files = makeAgentFiles();
    ipc.agentFiles.mockResolvedValue({
      ...files,
      def: {
        ...files.def!,
        inputs: [
          {
            name: "focus",
            label: "Focus",
            kind: "choice",
            options: ["web", "api"],
            required: true,
          },
          { name: "notes", label: "Notes", kind: "text" },
        ],
      },
    });
    ipc.startRun.mockResolvedValue(makeRun({ id: "r9" }));
    localStorage.setItem(
      "devspace.tryIt.agents.bug-triage",
      JSON.stringify({ client: "FP_BAU", ticket: "DE-1" }),
    );
    renderApp(PAGE);

    const bar = await screen.findByRole("region", { name: "Try it" });
    const run = within(bar).getByRole("button", { name: "Run" });
    expect(run).toBeDisabled();
    await user.click(within(bar).getByRole("combobox", { name: "Focus" }));
    await user.click(await screen.findByRole("option", { name: "api" }));
    await user.type(within(bar).getByLabelText("Notes"), "Only on iOS");
    await user.click(run);
    await waitFor(() =>
      expect(ipc.startRun).toHaveBeenCalledWith(
        "agents",
        "bug-triage",
        {
          params: { client: "FP_BAU", target: "DE-1", in_focus: "api", in_notes: "Only on iOS" },
          env: {},
        },
        false,
      ),
    );
    localStorage.clear();
  });

  it("saves and runs, after showing the diff", async () => {
    const user = userEvent.setup();
    localStorage.setItem(
      "devspace.tryIt.agents.bug-triage",
      JSON.stringify({ client: "FP_BAU", ticket: "DE-1" }),
    );
    ipc.startRun.mockResolvedValue(makeRun({ id: "r9" }));
    renderApp(PAGE);

    await openSettings(user);
    const name = await screen.findByLabelText("Name");
    await user.type(name, " v2");
    const bar = screen.getByRole("region", { name: "Try it" });
    await user.click(within(bar).getByRole("button", { name: "Save and run" }));
    const dialog = await screen.findByRole("dialog", { name: "Save these changes?" });
    expect(within(dialog).getByLabelText("Diff")).toHaveTextContent('+ "name": "Bug triage v2",');
    expect(ipc.startRun).not.toHaveBeenCalled();
    await user.click(within(dialog).getByRole("button", { name: "Save and run" }));
    await waitFor(() => expect(ipc.startRun).toHaveBeenCalled());
    expect(ipc.saveAgentFiles.mock.invocationCallOrder[0]).toBeLessThan(
      ipc.startRun.mock.invocationCallOrder[0],
    );
    localStorage.clear();
  });

  it("chooses Off, Before or During per connector read", async () => {
    const user = userEvent.setup();
    renderApp(PAGE);
    const nav = await screen.findByRole("navigation", { name: "Agent files" });
    await user.click(within(nav).getByRole("button", { name: /Connectors/ }));

    const jira = within(await screen.findByRole("group", { name: "Jira" }));
    await user.click(
      within(jira.getByRole("radiogroup", { name: "Issues (jiraIssue)" })).getByRole("radio", {
        name: "Before",
      }),
    );
    expect(
      within(jira.getByRole("radiogroup", { name: "Search (jiraSearch)" })).getByRole("radio", {
        name: "Before",
      }),
    ).toBeDisabled();
    const figma = within(screen.getByRole("group", { name: "Figma" }));
    await user.click(
      within(figma.getByRole("radiogroup", { name: "Frame images (figmaImage)" })).getByRole(
        "radio",
        {
          name: "During",
        },
      ),
    );

    await user.click(screen.getByRole("button", { name: "Review and save" }));
    const dialog = await screen.findByRole("dialog", { name: "Save these changes?" });
    expect(within(dialog).getByLabelText("Diff")).toHaveTextContent(
      '+ "connectors": { "jiraIssue": "before", "figmaImage": "during" },',
    );
    await user.click(within(dialog).getByRole("button", { name: "Save" }));
    await waitFor(() => expect(ipc.saveAgentFiles).toHaveBeenCalled());
    const changes = ipc.saveAgentFiles.mock.calls[0][2];
    expect(JSON.parse(changes[0].text!).connectors).toEqual({
      jiraIssue: "before",
      figmaImage: "during",
    });
  });

  it("edits the skill, adds a sub-agent and removes one", async () => {
    const user = userEvent.setup();
    renderApp(PAGE);
    const nav = await screen.findByRole("navigation", { name: "Agent files" });

    await user.click(within(nav).getByRole("button", { name: "Skill" }));
    await user.type(screen.getByRole("textbox", { name: "SKILL.md" }), "More.");

    await user.click(within(nav).getByRole("button", { name: "Add sub-agent" }));
    await user.type(within(nav).getByLabelText("New sub-agent's name"), "Bad Name");
    expect(within(nav).getByText("Lowercase letters, digits and dashes.")).toBeInTheDocument();
    const input = within(nav).getByLabelText("New sub-agent's name");
    await user.clear(input);
    await user.type(input, "spec-reviewer{Enter}");
    expect(
      (screen.getByRole("textbox", { name: "subagents/spec-reviewer.md" }) as HTMLTextAreaElement)
        .value,
    ).toContain("name: spec-reviewer");

    await user.click(within(nav).getByRole("button", { name: /checker/ }));
    await user.click(screen.getByRole("button", { name: "Remove" }));
    expect(screen.getByText("This file is removed when you save.")).toBeInTheDocument();
    expect(screen.getByText("3 unsaved changes")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Review and save" }));
    await user.click(
      within(await screen.findByRole("dialog")).getByRole("button", { name: "Save" }),
    );
    await waitFor(() => expect(ipc.saveAgentFiles).toHaveBeenCalled());
    const changes = ipc.saveAgentFiles.mock.calls[0][2];
    expect(changes.map((c) => [c.path, c.version, c.text === null])).toEqual([
      ["SKILL.md", "2-30", false],
      ["subagents/spec-reviewer.md", "missing", false],
      ["subagents/checker.md", "3-20", true],
    ]);
  });

  it("discards changes", async () => {
    const user = userEvent.setup();
    renderApp(PAGE);
    await openSettings(user);
    const name = await screen.findByLabelText("Name");
    await user.type(name, "!");
    await user.click(screen.getByRole("button", { name: "Discard" }));
    expect(screen.getByLabelText("Name")).toHaveValue("Bug triage");
    expect(screen.getByRole("button", { name: "Review and save" })).toBeDisabled();
  });

  it("says when a file changed on disk since it was opened", async () => {
    const user = userEvent.setup();
    ipc.saveAgentFiles.mockRejectedValue(
      new IpcError({ kind: "conflict", message: "SKILL.md changed since it was opened." }),
    );
    renderApp(PAGE);
    await openSettings(user);
    await user.type(await screen.findByLabelText("Name"), "!");
    await user.click(screen.getByRole("button", { name: "Review and save" }));
    await user.click(
      within(await screen.findByRole("dialog")).getByRole("button", { name: "Save" }),
    );
    expect(await screen.findByRole("alert")).toHaveTextContent("changed on disk");
    expect(screen.getByRole("button", { name: "Review and save" })).toBeDisabled();
  });

  it("leaves an agent.json edited outside DevSpace alone", async () => {
    const user = userEvent.setup();
    ipc.agentFiles.mockResolvedValue(
      makeAgentFiles({ def: null, outside: "unknown field `colour`" }),
    );
    renderApp(PAGE);
    const nav = await screen.findByRole("navigation", { name: "Agent files" });
    // It opens on the skill, which can still be edited.
    expect(screen.getByRole("textbox", { name: "SKILL.md" })).toBeInTheDocument();
    await user.click(within(nav).getByRole("button", { name: "Settings" }));
    expect(screen.getByText("Edited outside DevSpace")).toBeInTheDocument();
    expect(screen.getByText("unknown field `colour`")).toBeInTheDocument();
    expect(screen.queryByLabelText("Name")).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Show in Finder" }));
    expect(ipc.openAgentFile).toHaveBeenCalledWith("agents", "bug-triage", "agent.json", true);
  });

  it("deletes the agent to the Trash, saying its schedules go too", async () => {
    const user = userEvent.setup();
    ipc.listSchedules.mockResolvedValue([makeScheduleView()]);
    ipc.deleteAgent.mockResolvedValue({
      trashedTo: "~/.Trash/bug-triage",
      schedules: 1,
    });
    renderApp(PAGE);
    await openSettings(user);
    const section = screen.getByRole("region", { name: "Delete agent" });
    expect(section).toHaveTextContent("Moves bug-triage/ to the Trash");
    await waitFor(() => expect(section).toHaveTextContent("Its 1 schedule is removed"));
    await user.click(within(section).getByRole("button", { name: "Delete…" }));
    const dialog = await screen.findByRole("dialog", { name: "Delete Bug triage?" });
    expect(dialog).toHaveTextContent("Put Back in Finder restores it");
    await user.click(within(dialog).getByRole("button", { name: "Delete" }));
    await waitFor(() => expect(ipc.deleteAgent).toHaveBeenCalledWith("agents", "bug-triage"));
    expect(await screen.findByText("Moved Bug triage to the Trash")).toBeInTheDocument();
  });

  it("says why an agent can't be deleted", async () => {
    const user = userEvent.setup();
    ipc.deleteAgent.mockRejectedValue(
      new IpcError({
        kind: "invalid",
        message: "A run of this agent is going: stop it or let it finish first.",
      }),
    );
    renderApp(PAGE);
    await openSettings(user);
    await user.click(screen.getByRole("button", { name: "Delete…" }));
    const dialog = await screen.findByRole("dialog", { name: "Delete Bug triage?" });
    await user.click(within(dialog).getByRole("button", { name: "Delete" }));
    expect(await within(dialog).findByRole("alert")).toHaveTextContent("A run of this agent");
  });

  it("marks the agent for a client, saved as `for` in agent.json", async () => {
    const user = userEvent.setup();
    ipc.listClients.mockResolvedValue({
      clients: [
        {
          name: "Chill",
          set: 0,
          account: null,
          repos: [{ name: "Chill_Backend" }, { name: "Chill_Frontend" }],
        },
        { name: "Fortnum", set: 0, account: null, repos: [{ name: "FP_BAU" }] },
      ],
      strayFiles: [],
      logins: [],
      displayDir: "~/Library/Application Support/DevSpace/clients",
    } as unknown as Awaited<ReturnType<typeof ipc.listClients>>);
    renderApp(PAGE);
    await openSettings(user);

    const scope = await screen.findByRole("group", { name: "For" });
    expect(scope).toHaveTextContent("this agent is for every client");
    await user.click(within(scope).getByRole("checkbox", { name: "Chill, all its repos" }));
    // A ticked client covers its repos.
    expect(within(scope).getByRole("checkbox", { name: "Chill_Backend" })).toBeDisabled();
    expect(within(scope).getByRole("checkbox", { name: "Chill_Backend" })).toBeChecked();
    await user.click(within(scope).getByRole("checkbox", { name: "FP_BAU" }));
    expect(scope).toHaveTextContent("only the repos of Chill and FP_BAU");

    await user.click(screen.getByRole("button", { name: "Review and save" }));
    const dialog = await screen.findByRole("dialog", { name: "Save these changes?" });
    expect(within(dialog).getByLabelText("Diff")).toHaveTextContent(
      '+ "for": { "clients": ["Chill"], "repos": ["FP_BAU"] },',
    );
  });

  it("shows the guardrails, padlocked", async () => {
    const user = userEvent.setup();
    renderApp(PAGE);
    const nav = await screen.findByRole("navigation", { name: "Agent files" });
    await user.click(within(nav).getByRole("button", { name: "Guardrails" }));
    const list = screen.getByRole("region", { name: "Guardrails" });
    expect(list).toHaveTextContent("Sandbox");
    expect(list).toHaveTextContent("WebFetch, WebSearch");
    expect(within(list).queryByRole("textbox")).not.toBeInTheDocument();
  });
});

describe("New agent", () => {
  beforeEach(() => {
    resetIpc();
    ipc.listWorkspaces.mockResolvedValue([makeWorkspace()]);
    ipc.listProjects.mockResolvedValue([agents(), makeProject()]);
    ipc.agentFiles.mockResolvedValue(makeAgentFiles());
  });

  it("creates one from a template, on the Agents page", async () => {
    const user = userEvent.setup();
    ipc.createAgent.mockImplementation(async (_p, agentId, name) => {
      ipc.listProjects.mockResolvedValue([
        makeProject({
          manifest: makeManifest({
            id: "agents",
            name: "Agents",
            agents: "*/agent.json",
            tools: [makeTool({ id: agentId, name, params: [] })],
          }),
        }),
      ]);
      return makeAgentFiles({ id: agentId });
    });
    renderApp("/agents");

    await user.click(await screen.findByRole("button", { name: "New agent" }));
    const dialog = await screen.findByRole("dialog", { name: "New agent" });
    await user.type(within(dialog).getByLabelText("Name"), "Release notes");
    expect(within(dialog).getByLabelText("Id")).toHaveValue("release-notes");
    expect(
      within(dialog).getByRole("radio", { name: /Reviews the repository/ }),
    ).toHaveAccessibleName(/with no ticket/);
    await user.click(within(dialog).getByRole("radio", { name: /Works on a ticket/ }));
    await user.click(within(dialog).getByRole("button", { name: "Create agent" }));

    expect(ipc.createAgent).toHaveBeenCalledWith(
      "agents",
      "release-notes",
      "Release notes",
      "ticket",
    );
    expect(await screen.findByRole("tab", { name: "Agent" })).toHaveAttribute(
      "aria-selected",
      "true",
    );
  });

  it("won't reuse an existing agent's id", async () => {
    const user = userEvent.setup();
    renderApp("/agents");
    await user.click(await screen.findByRole("button", { name: "New agent" }));
    const dialog = await screen.findByRole("dialog");
    await user.type(within(dialog).getByLabelText("Name"), "Bug triage");
    expect(within(dialog).getByText("There's already an agent with this id.")).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: "Create agent" })).toBeDisabled();
  });
});

describe("Agents page", () => {
  beforeEach(() => {
    resetIpc();
    ipc.listWorkspaces.mockResolvedValue([makeWorkspace()]);
    ipc.agentFiles.mockResolvedValue(makeAgentFiles());
  });

  it("is in the sidebar and lists the agents, which are no longer under Tools", async () => {
    const user = userEvent.setup();
    ipc.listProjects.mockResolvedValue([agents(), makeProject()]);
    renderApp("/tools");

    await screen.findByRole("region", { name: "Jira pickup" });
    expect(screen.queryByRole("region", { name: "Agents" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "New agent" })).not.toBeInTheDocument();

    await user.click(
      within(screen.getByRole("navigation", { name: "Main" })).getByRole("link", {
        name: "Agents",
      }),
    );
    const link = await screen.findByRole("link", { name: /Bug triage/ });
    expect(link).toHaveAttribute("href", "/agents/agents/bug-triage");
    await user.click(link);
    expect(await screen.findByRole("tab", { name: "Agent" })).toBeInTheDocument();
    expect(screen.getByRole("navigation", { name: "Breadcrumb" })).toHaveTextContent(
      "DevSpace/Agents/Bug triage",
    );
  });

  it("sends old links to an agent's page under Agents", async () => {
    ipc.listProjects.mockResolvedValue([agents()]);
    renderApp("/tools/agents/bug-triage?tab=agent");
    expect(await screen.findByRole("tab", { name: "Agent" })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    expect(screen.getByRole("navigation", { name: "Breadcrumb" })).toHaveTextContent("Agents");
  });

  it("lists a broken agent with its problem, and opens it to be fixed", async () => {
    const user = userEvent.setup();
    const project = agents();
    project.agentProblems = [{ id: "broken", message: "agent.json: unknown field `colour`" }];
    ipc.listProjects.mockResolvedValue([project]);
    ipc.agentFiles.mockResolvedValue(
      makeAgentFiles({ id: "broken", def: null, outside: "unknown field `colour`" }),
    );
    renderApp("/agents");

    await user.click(await screen.findByRole("link", { name: /broken/ }));
    expect(await screen.findByRole("alert")).toHaveTextContent("unknown field `colour`");
    expect(screen.getByRole("textbox", { name: "SKILL.md" })).toBeInTheDocument();
    expect(ipc.agentFiles).toHaveBeenCalledWith("agents", "broken");
  });

  it("explains where agents come from when there are none", async () => {
    ipc.listProjects.mockResolvedValue([makeProject()]);
    renderApp("/agents");
    expect(await screen.findByText("No agents yet")).toBeInTheDocument();
  });
});

describe("Agents page", () => {
  beforeEach(() => {
    resetIpc();
    ipc.listClients.mockResolvedValue({
      clients: [
        { name: "Chill", set: 0, account: null, repos: [{ name: "Chill_Backend" }] },
        { name: "Fortnum", set: 0, account: null, repos: [{ name: "FP_BAU" }] },
      ],
      strayFiles: [],
      logins: [],
      displayDir: "~/Library/Application Support/DevSpace/clients",
    } as unknown as Awaited<ReturnType<typeof ipc.listClients>>);
    ipc.listProjects.mockResolvedValue([
      makeProject({
        manifest: makeManifest({
          id: "agents",
          name: "Agents",
          agents: "*/agent.json",
          tools: [
            makeTool({
              id: "figma",
              name: "Figma review",
              params: [],
              for: { clients: ["Chill"] },
            }),
            makeTool({ id: "triage", name: "Bug triage", params: [] }),
            makeTool({ id: "bau", name: "BAU sweep", params: [], for: { repos: ["FP_BAU"] } }),
          ],
        }),
      }),
    ]);
  });

  it("lists agents for every client first, then each client's, and filters by client", async () => {
    const user = userEvent.setup();
    renderApp("/agents");

    const project = await screen.findByRole("region", { name: "Agents" });
    await within(project).findByRole("region", { name: "Chill" });
    const names = (group: string) =>
      within(within(project).getByRole("list", { name: `${group} agents` }))
        .getAllByRole("link")
        .map((l) => l.textContent ?? "");
    expect(names("For every client")).toEqual([expect.stringContaining("Bug triage")]);
    expect(names("Chill")).toEqual([expect.stringContaining("Figma review")]);
    // An agent for one repo is under its client, naming the repo.
    expect(names("Fortnum")).toEqual([expect.stringMatching(/BAU sweep.*FP_BAU/)]);

    await user.click(screen.getByRole("combobox", { name: "Client" }));
    await user.click(await screen.findByRole("option", { name: "Fortnum" }));
    await waitFor(() =>
      expect(within(project).queryByRole("region", { name: "Chill" })).toBeNull(),
    );
    expect(within(project).getByRole("region", { name: "For every client" })).toBeInTheDocument();
    expect(within(project).getByRole("region", { name: "Fortnum" })).toBeInTheDocument();
  });
});
