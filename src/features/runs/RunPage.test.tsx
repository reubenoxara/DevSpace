import { beforeEach, describe, expect, it, vi } from "vitest";
import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { makeAgentFiles, makeManifest, makeProject, makeRun, makeTool } from "@/test/fixtures";
import { emitRunEvent, ipc, resetIpc } from "@/test/ipc-mock";
import { renderApp } from "@/test/render";
import { typeInTerminal } from "@/test/terminal-mock";

vi.mock("@/lib/ipc", () => import("@/test/ipc-mock"));
vi.mock("@/features/runs/Terminal", () => import("@/test/terminal-mock"));

const RUN_ID = "19a4b2c3d4e-7f3a";

describe("Run page", () => {
  beforeEach(() => {
    resetIpc();
    ipc.listProjects.mockResolvedValue([makeProject()]);
    ipc.getRun.mockResolvedValue(makeRun());
  });

  it("shows the run and streams its output", async () => {
    renderApp(`/runs/${RUN_ID}`);

    expect(await screen.findByRole("heading", { name: "Pick up tickets" })).toBeInTheDocument();
    expect(screen.getByText("Running")).toBeInTheDocument();
    expect(screen.getByText("$ ./agent-pickup.sh FP_BAU")).toBeInTheDocument();
    expect(screen.getByRole("navigation", { name: "Breadcrumb" })).toHaveTextContent(
      "DevSpace/Runs/Pick up tickets",
    );

    act(() =>
      emitRunEvent(RUN_ID, { kind: "output", data: new TextEncoder().encode("PXM-1817\r\n") }),
    );
    expect(screen.getByTestId("terminal")).toHaveTextContent("PXM-1817");
  });

  it("shows the Claude account an agent run used", async () => {
    ipc.getRun.mockResolvedValue(makeRun({ account: "home" }));
    renderApp(`/runs/${RUN_ID}`);

    expect(await screen.findByLabelText("Claude account home")).toHaveTextContent(
      "Claude account home",
    );
  });

  it("sends keystrokes to a running tool", async () => {
    renderApp(`/runs/${RUN_ID}`);
    await screen.findByRole("heading", { name: "Pick up tickets" });

    act(() => typeInTerminal("c\r"));

    await waitFor(() => expect(ipc.sendRunInput).toHaveBeenCalledWith(RUN_ID, "c\r"));
  });

  it("stops a running run", async () => {
    const user = userEvent.setup();
    renderApp(`/runs/${RUN_ID}`);

    await user.click(await screen.findByRole("button", { name: "Stop" }));

    expect(ipc.stopRun).toHaveBeenCalledWith(RUN_ID, expect.anything());
  });

  it("updates when the run ends and can run it again", async () => {
    const user = userEvent.setup();
    ipc.startRun.mockResolvedValue(makeRun({ id: "again" }));
    renderApp(`/runs/${RUN_ID}`);
    await screen.findByRole("button", { name: "Stop" });

    const failed = makeRun({ status: "failed", exitCode: 3, endedAt: new Date().toISOString() });
    ipc.getRun.mockResolvedValue(failed);
    act(() => emitRunEvent(RUN_ID, { kind: "status", run: failed }));

    expect(await screen.findByText("Failed")).toBeInTheDocument();
    expect(screen.getByText("exit 3")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Stop" })).not.toBeInTheDocument();

    ipc.getRun.mockResolvedValue(makeRun({ id: "again" }));
    await user.click(screen.getByRole("button", { name: "Run again" }));
    expect(ipc.startRun).toHaveBeenCalledWith("jira-pickup", "pickup", makeRun().inputs, false);
  });

  it("doesn't send keystrokes once the run has ended", async () => {
    ipc.getRun.mockResolvedValue(makeRun({ status: "succeeded", exitCode: 0 }));
    renderApp(`/runs/${RUN_ID}`);
    await screen.findByText("Succeeded");

    act(() => typeInTerminal("x"));

    expect(ipc.sendRunInput).not.toHaveBeenCalled();
  });

  it("shows a finished run's log read-only and can delete it", async () => {
    const user = userEvent.setup();
    ipc.getRun.mockResolvedValue(
      makeRun({ status: "failed", exitCode: 1, endedAt: new Date().toISOString() }),
    );
    const { router } = renderApp(`/runs/${RUN_ID}`);
    await screen.findByText("Failed");
    expect(screen.getByTestId("terminal")).toHaveAttribute("data-readonly", "true");

    await user.click(screen.getByRole("button", { name: "Delete run" }));
    const dialog = await screen.findByRole("dialog", { name: "Delete this run?" });
    await user.click(within(dialog).getByRole("button", { name: "Delete run" }));

    expect(ipc.deleteRun).toHaveBeenCalledWith(RUN_ID, expect.anything());
    await waitFor(() => expect(router.state.location.pathname).toBe("/runs"));
    expect(await screen.findByText("Run deleted")).toBeInTheDocument();
  });

  it("can't delete a run that's still going", async () => {
    renderApp(`/runs/${RUN_ID}`);
    await screen.findByRole("button", { name: "Stop" });
    expect(screen.queryByRole("button", { name: "Delete run" })).not.toBeInTheDocument();
  });

  it("shows why a run failed to start", async () => {
    ipc.getRun.mockResolvedValue(
      makeRun({
        status: "failed",
        error: "DevSpace couldn't start `./agent-pickup.sh`: not found",
      }),
    );
    renderApp(`/runs/${RUN_ID}`);

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "couldn't start `./agent-pickup.sh`",
    );
  });

  describe("a tool that names a preview", () => {
    const started = "2026-12-09T10:00:00.000Z";
    const ended = "2026-12-09T10:00:21.000Z";
    const preview = (modified: string) => ({
      label: "Tickets",
      title: "What push would write to Jira",
      summary: "1 created",
      also: [],
      items: [
        {
          id: "a",
          key: null,
          title: "Atom - Button",
          action: "Create",
          tags: [],
          reason: null,
          body: "The button.",
          comment: null,
          image: null,
          skipped: false,
        },
      ],
      modified: Date.parse(modified) / 1000,
    });

    beforeEach(() => {
      ipc.listProjects.mockResolvedValue([
        makeProject({
          manifest: makeManifest({
            tools: [makeTool({ kind: "script", preview: "out/preview.json" })],
          }),
        }),
      ]);
      ipc.getRun.mockResolvedValue(
        makeRun({ status: "succeeded", exitCode: 0, startedAt: started, endedAt: ended }),
      );
    });

    it("shows the preview once the run has finished", async () => {
      const user = userEvent.setup();
      ipc.readToolPreview.mockResolvedValue(preview("2026-12-09T10:00:20.000Z"));
      renderApp(`/runs/${RUN_ID}`);

      await user.click(await screen.findByRole("tab", { name: "Tickets" }));

      expect(ipc.readToolPreview).toHaveBeenCalledWith("jira-pickup", "pickup");
      expect(
        screen.getByRole("heading", { name: "What push would write to Jira" }),
      ).toBeInTheDocument();
      expect(screen.getByRole("article", { name: "Atom - Button" })).toHaveTextContent(
        "The button.",
      );
      expect(screen.queryByText(/Written again since this run ended/)).not.toBeInTheDocument();
    });

    it("warns when a later run has written it again", async () => {
      const user = userEvent.setup();
      ipc.readToolPreview.mockResolvedValue(preview("2026-12-09T11:00:00.000Z"));
      renderApp(`/runs/${RUN_ID}`);

      await user.click(await screen.findByRole("tab", { name: "Tickets" }));

      expect(screen.getByText(/Written again since this run ended/)).toBeInTheDocument();
    });

    it("doesn't read it while the run is going", async () => {
      ipc.getRun.mockResolvedValue(makeRun({ startedAt: started }));
      renderApp(`/runs/${RUN_ID}`);
      await screen.findByRole("button", { name: "Stop" });

      expect(ipc.readToolPreview).not.toHaveBeenCalled();
      expect(screen.queryByRole("tab", { name: "Tickets" })).not.toBeInTheDocument();
    });
  });
});

describe("A run of DevSpace's own agent", () => {
  const agentRun = (overrides: Parameters<typeof makeRun>[0] = {}) =>
    makeRun({
      projectId: "agents",
      toolId: "bug-triage",
      toolName: "Bug triage",
      argv: ["/Apps/DevSpace", "__agent", "bug-triage", "--client", "FP_BAU", "--target", "DE-1"],
      ...overrides,
    });
  const ended = { status: "succeeded" as const, exitCode: 0, endedAt: new Date().toISOString() };

  beforeEach(() => {
    resetIpc();
    ipc.listProjects.mockResolvedValue([makeProject()]);
  });

  it("opens on the report it kept, with the output a tab away", async () => {
    const user = userEvent.setup();
    ipc.getRun.mockResolvedValue(agentRun(ended));
    ipc.runReport.mockResolvedValue({
      text: "size: S\ncause: Rounding\n\n## Summary\n\nIt rounds before the discount.\n",
      truncated: false,
    });
    renderApp(`/runs/${RUN_ID}`);

    expect(await screen.findByRole("heading", { name: "Summary" })).toBeInTheDocument();
    expect(screen.getByRole("tab", { name: "Report" })).toHaveAttribute("aria-selected", "true");
    expect(ipc.runReport).toHaveBeenCalledWith(RUN_ID);

    await user.click(screen.getByRole("tab", { name: "Output" }));
    expect(screen.getByTestId("terminal")).toBeVisible();
    expect(screen.queryByRole("heading", { name: "Summary" })).not.toBeInTheDocument();
  });

  it("shows what the connectors read, fetched, skipped and called", async () => {
    const user = userEvent.setup();
    ipc.getRun.mockResolvedValue(agentRun(ended));
    ipc.runReport.mockResolvedValue({ text: "status: done\n", truncated: false });
    ipc.runReads.mockResolvedValue({
      skipped: [{ service: "sigrid", reason: "Not set up for this repo (no SIGRID_SYSTEM)." }],
      before: [
        { status: "read", what: "Linked issue DE-2", read: "jiraIssue", reason: null },
        { status: "failed", what: "Figma frame 1:2", read: null, reason: "403 Forbidden" },
      ],
      during: [
        { read: "jiraSearch", calls: 3 },
        { read: "githubFile", calls: 0 },
      ],
    });
    renderApp(`/runs/${RUN_ID}`);

    await user.click(await screen.findByRole("tab", { name: "Reads" }));
    expect(screen.getByRole("region", { name: "Skipped" })).toHaveTextContent(
      "SigridNot set up for this repo",
    );
    const before = screen.getByRole("region", { name: "Before the run" });
    expect(before).toHaveTextContent("Linked issue DE-2");
    expect(before).toHaveTextContent("403 Forbidden");
    const during = screen.getByRole("region", { name: "During the run" });
    expect(during).toHaveTextContent("3Jira search calls");
    expect(during).toHaveTextContent("0GitHub files calls");
  });

  it("lists refused calls with Allow, and padlocks secret reads", async () => {
    const user = userEvent.setup();
    ipc.getRun.mockResolvedValue(agentRun(ended));
    ipc.runRefusals.mockResolvedValue({
      projectId: "agents",
      agentId: "bug-triage",
      agentName: "Bug triage",
      refused: [
        {
          tool: "Bash",
          detail: "cd src; wc -l *",
          count: 3,
          agents: ["main", "devspace-agent:research"],
          offers: [{ rule: "Bash(wc:*)", allowed: false, caution: null }],
          script: null,
          locked: null,
        },
        {
          tool: "Read",
          detail: "~/Agents/jira-pickup/clients/acme.env",
          count: 1,
          agents: ["main"],
          offers: [],
          script: null,
          locked: "Secret files are never readable, whatever is allowed.",
        },
      ],
    });
    const files = makeAgentFiles();
    ipc.agentFiles.mockResolvedValue(files);
    ipc.saveAgentFiles.mockImplementation(async () => files);
    renderApp(`/runs/${RUN_ID}`);

    // The tab counts every refusal, as the session's header does.
    await user.click(await screen.findByRole("tab", { name: "Refused 4" }));
    const list = screen.getByRole("region", { name: "Refused calls" });
    expect(list).toHaveTextContent("4 calls were refused, 2 different ones");
    expect(within(list).getByLabelText("Refused 3 times")).toBeInTheDocument();
    expect(list).toHaveTextContent("By main agent, research");
    expect(list).toHaveTextContent("Secret files are never readable");
    expect(within(list).getAllByRole("button", { name: /Allow/ })).toHaveLength(1);

    await user.click(within(list).getByRole("button", { name: "Allow Bash(wc:*)" }));
    await waitFor(() => expect(ipc.saveAgentFiles).toHaveBeenCalled());
    const [projectId, agentId, changes] = ipc.saveAgentFiles.mock.calls[0];
    expect([projectId, agentId]).toEqual(["agents", "bug-triage"]);
    expect(changes[0]).toMatchObject({ path: "agent.json", version: "1-100" });
    expect(JSON.parse(changes[0].text!).extraTools).toEqual(["Bash(wc:*)"]);
  });

  it("ticks a refused plugin script rather than allowing its interpreter", async () => {
    const user = userEvent.setup();
    ipc.getRun.mockResolvedValue(agentRun(ended));
    ipc.runRefusals.mockResolvedValue({
      projectId: "agents",
      agentId: "bug-triage",
      agentName: "Bug triage",
      refused: [
        {
          tool: "Bash",
          detail: "node /a/out/.plugins-7/kit/skills/tdd/check.cjs out.json",
          count: 2,
          agents: ["main"],
          offers: [],
          script: { plugin: "kit", id: "skills/tdd/check.cjs", ticked: false },
          locked: null,
        },
      ],
    });
    const files = makeAgentFiles();
    const withKit = { ...files, def: { ...files.def!, plugins: [{ name: "kit" }] } };
    ipc.agentFiles.mockResolvedValue(withKit);
    ipc.saveAgentFiles.mockImplementation(async () => withKit);
    renderApp(`/runs/${RUN_ID}`);

    await user.click(await screen.findByRole("tab", { name: "Refused 2" }));
    const list = screen.getByRole("region", { name: "Refused calls" });
    await user.click(within(list).getByRole("button", { name: "Tick skills/tdd/check.cjs" }));
    await waitFor(() => expect(ipc.saveAgentFiles).toHaveBeenCalled());
    const changes = ipc.saveAgentFiles.mock.calls[0][2];
    expect(JSON.parse(changes[0].text!).plugins).toEqual([
      { name: "kit", tools: ["skills/tdd/check.cjs"] },
    ]);
  });

  it("says when a run succeeded but its report is incomplete", async () => {
    ipc.getRun.mockResolvedValue(
      agentRun({ ...ended, reportStatus: "incomplete: validators_refused" }),
    );
    renderApp(`/runs/${RUN_ID}`);
    const note = await screen.findByText("· report incomplete");
    expect(note.parentElement).toHaveTextContent("Bug triageSucceeded· report incomplete");
  });

  it("compares the run with the last attempt on the same ticket", async () => {
    const user = userEvent.setup();
    ipc.getRun.mockResolvedValue(agentRun(ended));
    ipc.compareWithLastAttempt.mockResolvedValue({
      previous: {
        runId: "r0",
        createdAt: new Date(Date.now() - 3_600_000).toISOString(),
        version: "aaaaaaaaaaaa",
        report: "size: M\ncause: Old guess\n",
        costUsd: 0.75,
        turns: 22,
        refusals: 1,
      },
      this: {
        runId: RUN_ID,
        createdAt: new Date().toISOString(),
        version: "bbbbbbbbbbbb",
        report: "size: S\ncause: Rounding\n",
        costUsd: 0.48,
        turns: 18,
        refusals: 0,
      },
    });
    renderApp(`/runs/${RUN_ID}`);
    await user.click(await screen.findByRole("tab", { name: "Compare with last attempt" }));
    const section = screen.getByRole("region", { name: "Compare with last attempt" });
    expect(section).toHaveTextContent("$0.75$0.48");
    expect(within(section).getByLabelText("Diff")).toHaveTextContent(
      "-size: M-cause: Old guess+size: S",
    );
    expect(within(section).getByRole("link", { name: "previous attempt" })).toHaveAttribute(
      "href",
      "/runs/r0",
    );
  });

  it("opens on the Refused tab from Home and marks its calls as looked at", async () => {
    ipc.getRun.mockResolvedValue(agentRun(ended));
    ipc.runRefusals.mockResolvedValue({
      projectId: "agents",
      agentId: "bug-triage",
      agentName: "Bug triage",
      refused: [
        {
          tool: "WebFetch",
          detail: "https://example.com",
          count: 2,
          agents: ["main"],
          offers: [],
          script: null,
          locked: "The web is never reachable.",
        },
      ],
    });
    ipc.agentFiles.mockResolvedValue(makeAgentFiles());
    renderApp(`/runs/${RUN_ID}?tab=refused`);

    expect(await screen.findByRole("tab", { name: "Refused 2" })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    await waitFor(() => expect(ipc.markRefusalsSeen).toHaveBeenCalledWith(RUN_ID));
    // Opening the finished run counts as seeing it too.
    expect(ipc.markRunSeen).toHaveBeenCalledWith(RUN_ID);
  });

  it("marks a run seen only once it has finished", async () => {
    ipc.getRun.mockResolvedValue(agentRun());
    renderApp(`/runs/${RUN_ID}`);
    expect(await screen.findByRole("button", { name: "Stop" })).toBeInTheDocument();
    expect(ipc.markRunSeen).not.toHaveBeenCalled();
    const failed = agentRun({ status: "failed", exitCode: 1, endedAt: new Date().toISOString() });
    ipc.getRun.mockResolvedValue(failed);
    act(() => emitRunEvent(RUN_ID, { kind: "status", run: failed }));
    await waitFor(() => expect(ipc.markRunSeen).toHaveBeenCalledWith(RUN_ID));
    expect(ipc.markRefusalsSeen).not.toHaveBeenCalled();
  });

  it("has no Refused tab when nothing was refused", async () => {
    ipc.getRun.mockResolvedValue(agentRun(ended));
    ipc.runRefusals.mockResolvedValue({
      projectId: "agents",
      agentId: "bug-triage",
      agentName: "Bug triage",
      refused: [],
    });
    renderApp(`/runs/${RUN_ID}`);
    await screen.findByRole("tab", { name: "Report" });
    await waitFor(() => expect(ipc.runRefusals).toHaveBeenCalledWith(RUN_ID));
    expect(screen.queryByRole("tab", { name: /Refused/ })).not.toBeInTheDocument();
  });

  it("shows the output while it runs, and keeps a picked tab when it ends", async () => {
    const user = userEvent.setup();
    ipc.getRun.mockResolvedValue(agentRun());
    renderApp(`/runs/${RUN_ID}`);

    const output = await screen.findByRole("tab", { name: "Output" });
    expect(output).toHaveAttribute("aria-selected", "true");
    expect(ipc.runReport).not.toHaveBeenCalled();
    await user.click(screen.getByRole("tab", { name: "Report" }));
    expect(screen.getByText("No report yet")).toBeInTheDocument();
    await user.click(output);

    ipc.runReport.mockResolvedValue({ text: "## Likely cause\n", truncated: false });
    ipc.getRun.mockResolvedValue(agentRun(ended));
    act(() => emitRunEvent(RUN_ID, { kind: "status", run: agentRun(ended) }));
    // A tab was picked, so it stays on the output.
    await waitFor(() => expect(ipc.runReport).toHaveBeenCalled());
    expect(output).toHaveAttribute("aria-selected", "true");
    await user.click(screen.getByRole("tab", { name: "Report" }));
    expect(await screen.findByRole("heading", { name: "Likely cause" })).toBeInTheDocument();
  });

  it("says when a finished run wrote no report", async () => {
    const user = userEvent.setup();
    ipc.getRun.mockResolvedValue(agentRun(ended));
    renderApp(`/runs/${RUN_ID}`);

    await waitFor(() => expect(ipc.runReport).toHaveBeenCalled());
    expect(screen.getByRole("tab", { name: "Output" })).toHaveAttribute("aria-selected", "true");
    await user.click(screen.getByRole("tab", { name: "Report" }));
    expect(screen.getByText("This run didn't write one. Its output says why.")).toBeInTheDocument();
  });

  it("isn't offered for a script's run that wrote no report", async () => {
    ipc.getRun.mockResolvedValue(makeRun(ended));
    renderApp(`/runs/${RUN_ID}`);

    expect(await screen.findByTestId("terminal")).toBeInTheDocument();
    await waitFor(() => expect(ipc.runReport).toHaveBeenCalledWith(RUN_ID));
    expect(screen.queryByRole("tab", { name: "Report" })).not.toBeInTheDocument();
  });

  it("shows the report a script's run left, a tab away from its output", async () => {
    const user = userEvent.setup();
    ipc.getRun.mockResolvedValue(makeRun(ended));
    ipc.runReport.mockResolvedValue({ text: "prs: 41 44 47\n", truncated: false });
    renderApp(`/runs/${RUN_ID}`);

    await user.click(await screen.findByRole("tab", { name: "Report" }));
    expect(screen.getByText("prs: 41 44 47")).toBeInTheDocument();
  });

  it("doesn't look for a script's report while it runs", async () => {
    ipc.getRun.mockResolvedValue(makeRun());
    renderApp(`/runs/${RUN_ID}`);

    expect(await screen.findByTestId("terminal")).toBeInTheDocument();
    expect(ipc.runReport).not.toHaveBeenCalled();
  });
});

describe("Runs page", () => {
  beforeEach(resetIpc);

  it("lists runs and opens one", async () => {
    const user = userEvent.setup();
    ipc.listRuns.mockResolvedValue([
      makeRun({ id: "a", status: "succeeded", exitCode: 0, endedAt: new Date().toISOString() }),
      makeRun({
        id: "b",
        toolName: "Sprint sync",
        projectId: "fp-bau",
        client: null,
        status: "failed",
      }),
    ]);
    ipc.getRun.mockResolvedValue(makeRun({ id: "b" }));
    renderApp("/runs");

    const table = await screen.findByRole("table", { name: "Runs" });
    expect(table).toHaveTextContent("Pick up tickets");
    expect(table).toHaveTextContent("Sprint sync");
    expect(table).toHaveTextContent("FP_BAU");

    await user.click(screen.getByText("Sprint sync"));
    expect(await screen.findByTestId("terminal")).toBeInTheDocument();
    expect(ipc.getRun).toHaveBeenCalledWith("b");
  });
});
