import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { makeManifest, makeParam, makeProject, makeTool } from "@/test/fixtures";
import { ipc, resetIpc } from "@/test/ipc-mock";
import { renderApp } from "@/test/render";
import type { PipelineDef, PipelineRunView, PipelineView, StepStatus } from "@/lib/ipc";
import {
  BOX_H,
  BOX_W,
  addBox,
  boxItems,
  clientChoices,
  inputHints,
  onlyChoices,
  layoutCanvas,
  layoutSteps,
  moveStep,
  nextStepId,
  removeBox,
  removeStep,
  renameStep,
  stepsBefore,
} from "./model";

vi.mock("@/lib/ipc", () => import("@/test/ipc-mock"));

const projects = () => [
  makeProject({
    manifest: makeManifest({ tools: [makeTool({ publishes: true })] }),
  }),
  makeProject({
    manifest: makeManifest({
      id: "agents",
      name: "Agents",
      tools: [
        makeTool({
          id: "bug-triage",
          name: "Bug triage",
          params: [
            makeParam({ name: "client", type: "client", label: "Client", required: true }),
            makeParam({ name: "target", type: "string", label: "Ticket" }),
          ],
          env: [],
        }),
      ],
    }),
  }),
];

const def = (): PipelineDef => ({
  name: "Bug to draft PR",
  description: null,
  inputs: [
    { name: "client", label: "Client", required: true },
    { name: "ticket", label: "Ticket", required: true },
  ],
  steps: [
    {
      id: "triage",
      projectId: "agents",
      toolId: "bug-triage",
      after: [],
      inputs: { client: "{inputs.client}", target: "{inputs.ticket}" },
      gate: { manual: false, review: false, condition: null },
    },
    {
      id: "pickup",
      projectId: "jira-pickup",
      toolId: "pickup",
      after: ["triage"],
      inputs: { client: "{inputs.client}", tickets: "{inputs.ticket}", DRY_RUN: "true" },
      gate: {
        manual: false,
        review: false,
        condition: { step: "triage", field: "size", op: "isNot", value: "L" },
      },
    },
  ],
});

const view = (overrides: Partial<PipelineView> = {}): PipelineView => ({
  id: "p1",
  projectId: "agents",
  file: "~/Workspace/oxara/DevSpace/pipelines/p1.json",
  def: def(),
  version: "1",
  updatedAt: "2026-11-05T10:00:00.000Z",
  problems: [],
  ...overrides,
});

beforeEach(() => {
  resetIpc();
  ipc.listProjects.mockResolvedValue(projects());
});

describe("Pipelines page", () => {
  it("lists pipelines for every client first, then each client's, and filters by client", async () => {
    const user = userEvent.setup();
    const named = (id: string, name: string, only?: PipelineDef["for"]) =>
      view({ id, def: { ...def(), name, for: only } });
    ipc.listPipelines.mockResolvedValue([
      named("p1", "Chill review", { clients: ["Chill"] }),
      named("p2", "Shared"),
      named("p3", "BAU only", { repos: ["FP_BAU"] }),
      named("p4", "Old one", { clients: ["Gone"] }),
    ]);
    ipc.listClients.mockResolvedValue({
      clients: [
        { name: "Chill", set: 0, account: null, repos: [{ name: "Chill_Backend" }] },
        { name: "Fortnum", set: 0, account: null, repos: [{ name: "FP_BAU" }, { name: "FP_WEB" }] },
      ],
      strayFiles: [],
      logins: [],
      displayDir: "~/Library/Application Support/DevSpace/clients",
    } as unknown as Awaited<ReturnType<typeof ipc.listClients>>);
    renderApp("/pipelines");

    const sections = await screen.findAllByRole("region", {
      name: /^(For every client|Chill|Fortnum|Not in your clients)$/,
    });
    expect(sections.map((s) => s.getAttribute("aria-label"))).toEqual([
      "For every client",
      "Chill",
      "Fortnum",
      "Not in your clients",
    ]);
    const names = (section: string) =>
      within(screen.getByRole("list", { name: `${section} pipelines` }))
        .getAllByRole("link")
        .map((l) => l.textContent ?? "");
    expect(names("For every client")).toEqual([expect.stringContaining("Shared")]);
    expect(names("Chill")).toEqual([expect.stringContaining("Chill review")]);
    // A pipeline for one repo is under its client, naming the repo.
    expect(names("Fortnum")).toEqual([expect.stringContaining("FP_BAU")]);
    expect(names("Not in your clients")).toEqual([expect.stringContaining("Gone")]);

    await user.click(screen.getByRole("combobox", { name: "Client" }));
    await user.click(await screen.findByRole("option", { name: "Chill" }));
    await waitFor(() => expect(screen.queryByRole("region", { name: "Fortnum" })).toBeNull());
    expect(screen.getByRole("region", { name: "For every client" })).toBeInTheDocument();
    expect(screen.getByRole("region", { name: "Chill" })).toBeInTheDocument();
  });
});

describe("Pipeline schedules", () => {
  it("schedules the pipeline with its inputs and lanes", async () => {
    const user = userEvent.setup();
    ipc.getPipeline.mockResolvedValue(view());
    ipc.saveSchedule.mockImplementation(async (input) => ({
      schedule: {
        id: "s1",
        projectId: "",
        toolId: "",
        name: input.name ?? null,
        shape: input.shape,
        inputs: { params: {}, env: {} },
        enabled: true,
        skipIfRunning: input.skipIfRunning,
        confirmed: false,
        createdAt: "",
        updatedAt: "",
        lastSkippedAt: null,
        pipeline: input.pipeline
          ? {
              id: input.pipeline.id,
              inputs: (input.pipeline.inputs ?? {}) as Record<string, string>,
              lanes: input.pipeline.lanes ?? null,
              query: input.pipeline.query
                ? {
                    input: input.pipeline.query.input,
                    jql: input.pipeline.query.jql ?? null,
                    max: input.pipeline.query.max ?? 2,
                  }
                : null,
            }
          : null,
      },
      toolName: null,
      projectName: null,
      lastRun: null,
      pipelineName: "Bug to draft PR",
      lastPipelineRun: null,
      agent: "loaded",
    }));
    renderApp("/pipelines/p1");

    const section = await screen.findByRole("region", { name: "Schedules" });
    expect(within(section).getByText(/Not scheduled/)).toBeInTheDocument();
    await user.click(within(section).getByRole("button", { name: "New schedule" }));
    const dialog = await screen.findByRole("dialog", { name: "New schedule" });

    // The ticket is required.
    await user.click(within(dialog).getByRole("button", { name: "Add schedule" }));
    expect(within(dialog).getByText("Ticket is needed.")).toBeInTheDocument();
    expect(ipc.saveSchedule).not.toHaveBeenCalled();

    // A lane per client: the client picker becomes a list to type.
    await user.click(within(dialog).getByRole("combobox", { name: "Lanes" }));
    await user.click(await screen.findByRole("option", { name: "One lane per client" }));
    await user.type(within(dialog).getByLabelText("Client *"), "FP_BAU, CHILL_FE_CMS");
    await user.type(within(dialog).getByLabelText("Ticket *"), "DE-1");
    await user.click(within(dialog).getByRole("button", { name: "Add schedule" }));

    await waitFor(() =>
      expect(ipc.saveSchedule.mock.lastCall?.[0]).toMatchObject({
        projectId: "",
        toolId: "",
        shape: { kind: "weekdays", hour: 8, minute: 30 },
        pipeline: {
          id: "p1",
          inputs: { client: "FP_BAU, CHILL_FE_CMS", ticket: "DE-1" },
          lanes: "client",
        },
      }),
    );
  });
});

describe("Pipeline schedules from a ticket query", () => {
  it("picks tickets from Jira instead of a ticket input", async () => {
    const user = userEvent.setup();
    ipc.getPipeline.mockResolvedValue(view());
    ipc.saveSchedule.mockRejectedValue(new Error("not saved in this test"));
    renderApp("/pipelines/p1");

    const section = await screen.findByRole("region", { name: "Schedules" });
    await user.click(within(section).getByRole("button", { name: "New schedule" }));
    const dialog = await screen.findByRole("dialog", { name: "New schedule" });
    await user.click(within(dialog).getByRole("checkbox", { name: /Tickets from a Jira query/ }));
    expect(within(dialog).queryByLabelText("Ticket *")).toBeNull();
    expect(within(dialog).queryByRole("combobox", { name: "Lanes" })).toBeNull();
    await user.clear(within(dialog).getByLabelText("At most"));
    await user.type(within(dialog).getByLabelText("At most"), "3");
    await user.click(within(dialog).getByRole("combobox", { name: /Client/ }));
    await user.click(await screen.findByRole("option", { name: "FP_BAU" }));
    await user.click(within(dialog).getByRole("button", { name: "Add schedule" }));

    await waitFor(() =>
      expect(ipc.saveSchedule.mock.lastCall?.[0].pipeline).toEqual({
        id: "p1",
        inputs: { client: "FP_BAU" },
        lanes: "ticket",
        query: { input: "ticket", jql: null, max: 3 },
      }),
    );
  });
});

describe("Pipeline canvas extras", () => {
  it("wires a step after another by dragging, never into a loop", async () => {
    const user = userEvent.setup();
    const three: PipelineDef = {
      ...def(),
      steps: [
        ...def().steps,
        {
          id: "qa",
          projectId: "agents",
          toolId: "bug-triage",
          after: [],
          inputs: { client: "{inputs.client}" },
          gate: { manual: false, review: false, condition: null },
        },
      ],
    };
    ipc.getPipeline.mockResolvedValue(view({ def: three }));
    ipc.savePipeline.mockImplementation(async (_id, d) => view({ def: d }));
    renderApp("/pipelines/p1");
    const canvas = await screen.findByRole("group", { name: "Pipeline canvas" });
    const placed = layoutSteps(three.steps).placed;
    const centre = (id: string) => {
      const p = placed.find((p) => p.step.id === id)!;
      return { clientX: p.x + BOX_W / 2, clientY: p.y + BOX_H / 2 };
    };

    // pickup comes after triage: triage after pickup would loop.
    fireEvent.pointerDown(within(canvas).getByRole("button", { name: /Drag from pickup/ }));
    fireEvent.pointerUp(canvas, centre("triage"));
    expect(screen.getByRole("button", { name: "Save" })).toBeDisabled();

    fireEvent.pointerDown(within(canvas).getByRole("button", { name: /Drag from triage/ }));
    fireEvent.pointerUp(canvas, centre("qa"));
    await user.click(screen.getByRole("button", { name: "Save" }));
    expect(ipc.savePipeline.mock.lastCall?.[1].steps.find((s) => s.id === "qa")?.after).toEqual([
      "triage",
    ]);
  });

  it("runs one step on its own", async () => {
    const user = userEvent.setup();
    ipc.getPipeline.mockResolvedValue(view());
    ipc.startPipelineStep.mockResolvedValue({
      id: "r9",
      pipelineId: "p1",
      def: def(),
      inputs: {},
      status: "running",
      createdAt: "2026-11-05T10:00:00.000Z",
      endedAt: null,
      batchId: null,
      scheduleId: null,
      reason: null,
      steps: [],
    });
    renderApp("/pipelines/p1");
    await user.click(await screen.findByRole("button", { name: /Step pickup/ }));
    await user.click(screen.getByRole("button", { name: "Run this step only" }));
    const dialog = await screen.findByRole("dialog", { name: "Run pickup only" });
    expect(dialog).toHaveTextContent("This step publishes");
    expect(within(dialog).queryByRole("combobox", { name: "Lanes" })).toBeNull();
    await user.type(within(dialog).getByLabelText("Ticket *"), "DE-1");
    await user.click(within(dialog).getByRole("button", { name: "Start" }));
    expect(ipc.startPipelineStep).toHaveBeenCalledWith("p1", "pickup", { ticket: "DE-1" });
  });
});

describe("Pipeline editor", () => {
  it("draws the steps, padlocks the one that publishes, and saves edits", async () => {
    const user = userEvent.setup();
    ipc.getPipeline.mockResolvedValue(view());
    ipc.savePipeline.mockImplementation(async (_id, d) => view({ def: d }));
    renderApp("/pipelines/p1");

    const canvas = await screen.findByRole("group", { name: "Pipeline canvas" });
    const pickup = await within(canvas).findByRole("button", {
      name: "Step pickup: Pick up tickets",
    });
    expect(
      within(pickup).getByLabelText("Publishes: always waits for Continue"),
    ).toBeInTheDocument();
    expect(within(pickup).getByLabelText("Has a condition")).toBeInTheDocument();

    await user.click(pickup);
    const inspector = screen.getByRole("complementary", { name: "Step pickup" });
    expect(inspector).toHaveTextContent("always waits for Continue");
    expect(within(inspector).queryByRole("checkbox", { name: "Wait for Continue" })).toBeNull();
    expect(within(inspector).getByLabelText("Condition field")).toHaveValue("size");

    const tickets = within(inspector).getByLabelText("Tickets");
    await user.clear(tickets);
    await user.type(tickets, "{{triage.ticket}");
    await user.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(ipc.savePipeline).toHaveBeenCalled());
    const [id, saved, version] = ipc.savePipeline.mock.calls[0];
    expect(id).toBe("p1");
    expect(version).toBe("1");
    expect(saved.steps[1].inputs.tickets).toBe("{triage.ticket}");
    expect(screen.getByText("~/Workspace/oxara/DevSpace/pipelines/p1.json")).toBeInTheDocument();
  });

  it("won't run with problems, and shows them on the step", async () => {
    ipc.getPipeline.mockResolvedValue(
      view({ problems: ["steps.triage.inputs.target: the pipeline has no input nope."] }),
    );
    renderApp("/pipelines/p1");
    expect(await screen.findByRole("button", { name: "Run…" })).toBeDisabled();
    expect(await screen.findByRole("button", { name: "Step triage: Bug triage" })).toContainElement(
      screen.getByLabelText("1 problem"),
    );
  });

  it("asks for the pipeline's inputs and starts it", async () => {
    const user = userEvent.setup();
    ipc.getPipeline.mockResolvedValue(view());
    ipc.startPipeline.mockResolvedValue({
      id: "r1",
      pipelineId: "p1",
      def: def(),
      inputs: {},
      status: "running",
      createdAt: "2026-11-05T10:00:00.000Z",
      endedAt: null,
      batchId: null,
      scheduleId: null,
      reason: null,
      steps: [],
    });
    ipc.pipelineRunView.mockResolvedValue(runView());
    renderApp("/pipelines/p1");
    await user.click(await screen.findByRole("button", { name: "Run…" }));
    const dialog = await screen.findByRole("dialog", { name: "Run Bug to draft PR" });
    await user.click(within(dialog).getByLabelText("Client *"));
    await user.click(await screen.findByRole("option", { name: "FP_BAU" }));
    await user.type(within(dialog).getByLabelText("Ticket *"), "DE-1");
    await user.click(within(dialog).getByRole("button", { name: "Start" }));
    expect(ipc.startPipeline).toHaveBeenCalledWith(
      "p1",
      { client: "FP_BAU", ticket: "DE-1" },
      null,
    );
    expect(await screen.findByRole("complementary", { name: "Step pickup" })).toBeInTheDocument();
  });

  it("types the clients in when they're the lanes", async () => {
    const user = userEvent.setup();
    ipc.getPipeline.mockResolvedValue(view());
    renderApp("/pipelines/p1");
    await user.click(await screen.findByRole("button", { name: "Run…" }));
    const dialog = await screen.findByRole("dialog", { name: "Run Bug to draft PR" });
    expect(within(dialog).getByLabelText("Client *")).toHaveRole("combobox");
    await user.click(within(dialog).getByRole("combobox", { name: "Lanes" }));
    await user.click(await screen.findByRole("option", { name: "One lane per client" }));
    await user.type(within(dialog).getByLabelText("Client *"), "FP_BAU, CHILL_FE_CMS");
    await user.type(within(dialog).getByLabelText("Ticket *"), "DE-1");
    await user.click(within(dialog).getByRole("button", { name: "Start" }));
    expect(ipc.startPipeline).toHaveBeenCalledWith(
      "p1",
      { client: "FP_BAU, CHILL_FE_CMS", ticket: "DE-1" },
      "client",
    );
  });
});

const runView = (): PipelineRunView => ({
  run: {
    id: "r1",
    pipelineId: "p1",
    def: def(),
    inputs: { client: "FP_BAU", ticket: "DE-1" },
    status: "waiting",
    createdAt: "2026-11-05T10:00:00.000Z",
    endedAt: null,
    batchId: null,
    scheduleId: null,
    reason: null,
    steps: [
      {
        stepId: "triage",
        status: "succeeded",
        runId: "run-1",
        reason: null,
        waitingSince: null,
        continuedAt: null,
      },
      {
        stepId: "pickup",
        status: "waiting",
        runId: null,
        reason: null,
        waitingSince: "2026-11-05T10:02:00.000Z",
        continuedAt: null,
      },
    ],
  },
  steps: [
    {
      stepId: "triage",
      toolName: "Bug triage",
      publishes: false,
      preview: false,
      fields: { status: "succeeded", size: "S" },
      command: null,
      commandError: null,
    },
    {
      stepId: "pickup",
      toolName: "Pick up tickets",
      publishes: true,
      preview: false,
      fields: {},
      command: ["./agent-pickup.sh", "FP_BAU", "DE-1"],
      commandError: null,
    },
  ],
  decisions: [],
});

describe("Pipeline run", () => {
  it("asks for review: changes need feedback, and earlier decisions show", async () => {
    const user = userEvent.setup();
    const v = runView();
    v.run.steps[0] = {
      ...v.run.steps[0],
      status: "review",
      runId: "run-1b",
      waitingSince: "2026-11-05T10:05:00.000Z",
    };
    v.run.steps[1] = { ...v.run.steps[1], status: "pending" };
    v.decisions = [
      {
        stepId: "triage",
        position: 0,
        runId: "run-1",
        decision: "changes",
        feedback: "Check the mobile layout too.",
        waitingSince: "2026-11-05T10:00:00.000Z",
        decidedAt: "2026-11-05T10:04:00.000Z",
      },
    ];
    ipc.pipelineRunView.mockResolvedValue(v);
    renderApp("/pipelines/runs/r1");

    const panel = await screen.findByRole("complementary", { name: "Step triage" });
    expect(panel).toHaveTextContent("Waiting for your review");
    const history = within(panel).getByRole("region", { name: "Your decisions" });
    expect(history).toHaveTextContent("Asked for changes");
    expect(history).toHaveTextContent("Check the mobile layout too.");
    expect(history).toHaveTextContent("waited 4m");

    const changes = within(panel).getByRole("button", { name: "Request changes" });
    expect(changes).toBeDisabled();
    await user.type(within(panel).getByLabelText("What to change"), "Add a test.");
    await user.click(changes);
    expect(ipc.decidePipelineStep).toHaveBeenCalledWith("r1", "triage", "changes", "Add a test.");
    await user.click(within(panel).getByRole("button", { name: "Approve" }));
    expect(ipc.decidePipelineStep).toHaveBeenLastCalledWith("r1", "triage", "approved", null);
  });

  it("shows the waiting gate with the command it will run, and continues it", async () => {
    const user = userEvent.setup();
    ipc.pipelineRunView.mockResolvedValue(runView());
    renderApp("/pipelines/runs/r1");
    const panel = await screen.findByRole("complementary", { name: "Step pickup" });
    expect(panel).toHaveTextContent("Pick up tickets publishes");
    expect(panel).toHaveTextContent("./agent-pickup.sh FP_BAU DE-1");
    expect(
      screen.getByRole("button", { name: "Step triage: Bug triage (Succeeded)" }),
    ).toBeInTheDocument();
    await user.click(within(panel).getByRole("button", { name: "Continue" }));
    expect(ipc.continuePipelineStep).toHaveBeenCalledWith("r1", "pickup");
  });

  it("offers Retry and Skip for a failed step", async () => {
    const user = userEvent.setup();
    const v = runView();
    v.run.status = "failed";
    v.run.steps[1] = {
      ...v.run.steps[1],
      status: "failed",
      reason: "Its run failed.",
      runId: "run-2",
    };
    ipc.pipelineRunView.mockResolvedValue(v);
    renderApp("/pipelines/runs/r1");
    const panel = await screen.findByRole("complementary", { name: "Step pickup" });
    expect(panel).toHaveTextContent("Its run failed.");
    expect(within(panel).getByRole("link", { name: "Open its run" })).toHaveAttribute(
      "href",
      "/runs/run-2",
    );
    await user.click(within(panel).getByRole("button", { name: "Skip" }));
    expect(ipc.skipPipelineStep).toHaveBeenCalledWith("r1", "pickup");
    expect(screen.queryByRole("button", { name: "Stop pipeline" })).toBeNull();
  });

  it("shows the report and what it would publish before Continue", async () => {
    const user = userEvent.setup();
    const v = runView();
    v.steps[1].preview = true;
    ipc.pipelineRunView.mockResolvedValue(v);
    ipc.runReport.mockImplementation(async (id) =>
      id === "run-1" ? { text: "batch: b1\n\n## Summary\n\nTwo tickets.", truncated: false } : null,
    );
    ipc.readToolPreview.mockResolvedValue({
      label: "Tickets",
      title: "What push would write to Jira",
      summary: "1 created, 1 updated",
      also: ["Link CDC-1 as blocking CDC-2"],
      modified: Date.parse("2026-11-05T10:01:00.000Z") / 1000,
      items: [
        {
          id: "a",
          key: "CDC-1",
          title: "Atom - Button",
          action: "Update",
          tags: ["Done → To Do"],
          reason: "Rebuilt the layout.",
          body: "### Acceptance criteria\n- The button shows its label.",
          comment: "The design changed.",
          image: "images/a.png",
          skipped: false,
        },
        {
          id: "b",
          key: null,
          title: "Block - Hero",
          action: "Create",
          tags: [],
          reason: null,
          body: "New hero.",
          comment: null,
          image: null,
          skipped: false,
        },
        {
          id: "c",
          key: "CDC-3",
          title: "Page - Products",
          action: "Left alone",
          tags: [],
          reason: "Skipped by the review: placeholder copy.",
          body: null,
          comment: null,
          image: null,
          skipped: true,
        },
      ],
    });
    ipc.readToolPreviewImage.mockResolvedValue({ type: "image", dataUrl: "data:image/png;base64,AA==" });
    renderApp("/pipelines/runs/r1");

    const section = await screen.findByRole("region", { name: "Before you continue" });
    expect(await within(section).findByRole("heading", { name: "Summary" })).toBeInTheDocument();
    await user.click(within(section).getByRole("tab", { name: "Tickets 2" }));
    expect(ipc.readToolPreview).toHaveBeenCalledWith("jira-pickup", "pickup");
    expect(within(section).getByText("Link CDC-1 as blocking CDC-2")).toBeInTheDocument();

    const first = within(section).getByRole("article", { name: "Atom - Button" });
    expect(first).toHaveTextContent("Done → To Do");
    expect(first).toHaveTextContent("Rebuilt the layout.");
    expect(within(first).getByRole("heading", { name: "Acceptance criteria" })).toBeInTheDocument();
    expect(first).toHaveTextContent("The design changed.");
    expect(await within(first).findByRole("img")).toHaveAttribute("src", "data:image/png;base64,AA==");
    expect(ipc.readToolPreviewImage).toHaveBeenCalledWith("jira-pickup", "pickup", "images/a.png");

    await user.click(within(section).getByRole("radio", { name: "Left alone 1" }));
    const left = within(section).getByRole("article", { name: "Page - Products" });
    expect(left).toHaveTextContent("Skipped by the review: placeholder copy.");
  });

  it("warns when the preview is older than the run", async () => {
    const user = userEvent.setup();
    const v = runView();
    v.steps[1].preview = true;
    ipc.pipelineRunView.mockResolvedValue(v);
    ipc.readToolPreview.mockResolvedValue({
      label: null,
      title: null,
      summary: null,
      also: [],
      modified: Date.parse("2026-11-04T10:00:00.000Z") / 1000,
      items: [],
    });
    renderApp("/pipelines/runs/r1");
    const section = await screen.findByRole("region", { name: "Before you continue" });
    await user.click(within(section).getByRole("tab", { name: /Preview/ }));
    expect(section).toHaveTextContent("Written before this pipeline run started");
    expect(section).toHaveTextContent("Nothing to publish.");
  });
});

describe("Lanes", () => {
  it("lists the lanes started together and continues every waiting one", async () => {
    const user = userEvent.setup();
    const v = runView();
    v.run.batchId = "b1";
    const lane = (id: string, ticket: string, waiting: boolean) => ({
      ...v.run,
      id,
      inputs: { client: "FP_BAU", ticket },
      status: waiting ? ("waiting" as const) : ("finished" as const),
      steps: v.run.steps.map((s) =>
        s.stepId === "pickup"
          ? { ...s, status: waiting ? ("waiting" as const) : ("notRun" as const) }
          : s,
      ),
    });
    ipc.pipelineRunView.mockResolvedValue(v);
    ipc.pipelineLanes.mockResolvedValue([
      lane("r1", "DE-1", true),
      lane("r2", "DE-2", true),
      lane("r3", "DE-3", false),
    ]);
    ipc.continueLanes.mockResolvedValue(2);
    renderApp("/pipelines/runs/r1");
    const lanes = await screen.findByRole("region", { name: "Lanes" });
    expect(within(lanes).getAllByRole("listitem")).toHaveLength(3);
    expect(lanes).toHaveTextContent("Waiting before pickup");
    await user.click(within(lanes).getByRole("button", { name: "Continue all 2 waiting" }));
    expect(ipc.continueLanes).toHaveBeenCalledWith("b1");
  });
});

describe("pipeline model", () => {
  it("puts each step right of what it waits for", () => {
    const d = def();
    d.steps.push(
      { ...d.steps[1], id: "review", after: ["pickup"] },
      { ...d.steps[1], id: "qa", after: ["pickup"] },
    );
    const { placed } = layoutSteps(d.steps);
    const at = (id: string) => placed.find((p) => p.step.id === id)!;
    expect(at("triage").x).toBeLessThan(at("pickup").x);
    expect(at("review").x).toBe(at("qa").x);
    expect(at("review").y).not.toBe(at("qa").y);
  });

  it("offers the clients every step's project has for an input that is a step's client", () => {
    const d = def();
    d.inputs.push({ name: "notes", label: "Notes", required: false });
    const [jiraPickup, agents] = projects();
    agents.clients = ["fp_bau", "ACME"];
    // The first step's spelling is kept.
    expect(clientChoices(d, [jiraPickup, agents])).toEqual({ client: ["fp_bau"] });
    // A step whose project isn't found doesn't narrow it.
    expect(clientChoices(d, [agents])).toEqual({ client: ["fp_bau", "ACME"] });
  });

  it("explains an input from the step param it's the whole value of", () => {
    const d = def();
    d.inputs.push({ name: "cover", label: "Cover", required: false });
    d.steps[0].inputs.in_cover = "{inputs.cover}";
    // Part of a value, not the whole of it: no hint.
    d.inputs.push({ name: "notes", label: "Notes", required: false });
    d.steps[0].inputs.in_notes = "For {inputs.notes}";
    const [jiraPickup, agents] = projects();
    agents.manifest?.tools[0].params.push(
      makeParam({
        name: "in_cover",
        type: "enum",
        label: "Cover",
        description: "What to look at.",
        options: ["security", "everything"],
        default: "security",
      }),
      makeParam({ name: "in_notes", type: "string", label: "Notes", description: "Anything." }),
    );
    agents.manifest!.tools[0].params[1].description = "The Jira ticket to work on.";
    expect(inputHints(d, [jiraPickup, agents])).toEqual({
      ticket: {
        description: "The Jira ticket to work on.",
        options: [],
        fallback: null,
        placeholder: null,
      },
      cover: {
        description: "What to look at.",
        options: ["security", "everything"],
        fallback: "security",
        placeholder: null,
      },
    });
  });

  it("offers only the repos a pipeline marked for a client is for, and picks the only one", () => {
    const d = def();
    const [jiraPickup, agents] = projects();
    const options = [
      { name: "fp_bau", group: "Fortnum" },
      { name: "CHILL_FE", group: "Chill" },
    ];
    for (const p of [jiraPickup, agents]) {
      p.clients = options.map((o) => o.name);
      p.clientOptions = options;
    }
    expect(clientChoices(d, [jiraPickup, agents])).toEqual({ client: ["fp_bau", "CHILL_FE"] });
    d.for = { clients: ["chill"] };
    const choices = clientChoices(d, [jiraPickup, agents]);
    expect(choices).toEqual({ client: ["CHILL_FE"] });
    expect(onlyChoices(choices)).toEqual({ client: "CHILL_FE" });
  });

  it("renames and removes steps with their references", () => {
    const renamed = renameStep(def(), "triage", "size-up");
    expect(renamed.steps[1].after).toEqual(["size-up"]);
    expect(renamed.steps[1].gate.condition?.step).toBe("size-up");
    const removed = removeStep(def(), "triage");
    expect(removed.steps[0].after).toEqual([]);
    expect(removed.steps[0].gate.condition).toBeNull();
    expect(nextStepId(def().steps, "triage")).toBe("triage-2");
    expect(nextStepId([], "Bug Triage!")).toBe("bug-triage");
  });
});

/** find → for each PR in {find.prs}: review → summary. */
const boxed = (): PipelineDef => ({
  name: "Review open PRs",
  description: null,
  inputs: [],
  forEach: [
    { id: "each", after: ["find"], items: "{find.prs}", oneAtATime: false, carryOn: false, max: 20 },
  ],
  steps: [
    {
      id: "find",
      projectId: "agents",
      toolId: "bug-triage",
      after: [],
      inputs: {},
      gate: { manual: false, review: false, condition: null },
    },
    {
      id: "review",
      projectId: "agents",
      toolId: "bug-triage",
      after: [],
      inputs: { target: "{each.item}" },
      gate: { manual: false, review: false, condition: null },
      in: "each",
    },
    {
      id: "summary",
      projectId: "agents",
      toolId: "bug-triage",
      after: ["each"],
      inputs: { target: "{each.count}" },
      gate: { manual: false, review: false, condition: null },
    },
  ],
});

describe("for-each boxes in the model", () => {
  it("draws a box as a frame round its steps, between what it comes after and before", () => {
    const { steps, boxes } = layoutCanvas(boxed().steps, boxed().forEach!);
    const at = (id: string) => steps.find((p) => p.step.id === id)!;
    const frame = boxes[0];
    expect(at("find").x + BOX_W).toBeLessThan(frame.x);
    expect(at("review").x).toBeGreaterThan(frame.x);
    expect(at("review").y).toBeGreaterThan(frame.y);
    expect(at("review").x + BOX_W).toBeLessThan(frame.x + frame.w);
    expect(at("summary").x).toBeGreaterThan(frame.x + frame.w);
    // Without boxes, steps sit where layoutSteps puts them.
    const flat = def();
    expect(layoutCanvas(flat.steps, []).steps).toEqual(layoutSteps(flat.steps).placed);
  });

  it("renames, removes and moves boxes with their references", () => {
    const renamed = renameStep(boxed(), "each", "every-pr");
    expect(renamed.steps[1].in).toBe("every-pr");
    expect(renamed.steps[1].inputs.target).toBe("{every-pr.item}");
    expect(renamed.steps[2].after).toEqual(["every-pr"]);
    expect(renameStep(boxed(), "find", "list").forEach![0]).toMatchObject({
      after: ["list"],
      items: "{list.prs}",
    });

    const removed = removeBox(boxed(), "each");
    expect(removed.forEach).toEqual([]);
    expect(removed.steps[1].in).toBeUndefined();
    expect(removed.steps[2].after).toEqual([]);

    const out = moveStep(boxed(), "review", null);
    expect(out.steps[1].in).toBeUndefined();
    const into = moveStep(boxed(), "find", "each");
    expect(into.steps[0].in).toBe("each");
    expect(into.forEach![0].after).toEqual([]);

    const added = addBox(boxed(), ["summary"]);
    expect(added.id).toBe("for-each");
    expect(added.def.forEach![1]).toMatchObject({ after: ["summary"], max: 20 });
  });

  it("knows a box's steps come after what the box comes after", () => {
    expect(stepsBefore(boxed(), "review")).toEqual(["find"]);
    expect(stepsBefore(boxed(), "summary")).toEqual(["find", "each"]);
  });

  it("sums up each item of a running box", () => {
    const d = boxed();
    d.steps.push(
      { ...d.steps[1], id: "review#1", copy: { item: 1, value: "41", of: "review", afterEnded: [] } },
      { ...d.steps[1], id: "review#2", copy: { item: 2, value: "44", of: "review", afterEnded: [] } },
    );
    const items = boxItems(
      d.steps,
      { "review#1": { status: "failed" }, "review#2": { status: "running" } },
      "each",
    );
    expect(items.map((i) => [i.value, i.outcome])).toEqual([
      ["41", "failed"],
      ["44", null],
    ]);
  });
});

describe("for-each boxes in the editor", () => {
  it("adds a box after the step picked and a step into it, and saves both", async () => {
    const user = userEvent.setup();
    const d = boxed();
    d.forEach = [];
    d.steps = [d.steps[0]];
    ipc.getPipeline.mockResolvedValue(view({ def: d }));
    ipc.savePipeline.mockImplementation(async (_id, saved) => view({ def: saved }));
    renderApp("/pipelines/p1");

    const canvas = await screen.findByRole("group", { name: "Pipeline canvas" });
    await user.click(await within(canvas).findByRole("button", { name: /^Step find/ }));
    await user.click(screen.getByRole("button", { name: "Add for each" }));
    const inspector = screen.getByRole("complementary", { name: "Box for-each" });
    await user.type(within(inspector).getByLabelText("For each of"), "{{find.prs}");
    await user.click(within(inspector).getByRole("checkbox", { name: /One at a time/ }));
    await user.click(screen.getByRole("button", { name: "Add step to box" }));
    expect(screen.getByRole("complementary", { name: "Step step" })).toHaveTextContent(
      "{for-each.item} is the item",
    );

    await user.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(ipc.savePipeline).toHaveBeenCalled());
    const saved = ipc.savePipeline.mock.calls[0][1];
    expect(saved.forEach).toEqual([
      {
        id: "for-each",
        after: ["find"],
        items: "{find.prs}",
        oneAtATime: true,
        carryOn: false,
        max: 20,
      },
    ]);
    expect(saved.steps[1]).toMatchObject({ id: "step", in: "for-each", after: [] });
  });

  it("shows a box's problems and won't run a step in it on its own", async () => {
    const user = userEvent.setup();
    ipc.getPipeline.mockResolvedValue(
      view({ def: boxed(), problems: ["forEach.each.max: between 1 and 20."] }),
    );
    renderApp("/pipelines/p1");
    const canvas = await screen.findByRole("group", { name: "Pipeline canvas" });
    const box = within(canvas).getByRole("group", { name: "For each box each" });
    expect(within(box).getByLabelText("1 problem")).toBeInTheDocument();
    await user.click(within(box).getByRole("button", { name: /^Box each/ }));
    expect(screen.getByRole("complementary", { name: "Box each" })).toHaveTextContent(
      "between 1 and 20.",
    );
    await user.click(within(canvas).getByRole("button", { name: /^Step review/ }));
    expect(screen.getByRole("button", { name: "Run this step only" })).toBeDisabled();
  });
});

describe("for-each boxes in a run", () => {
  it("lists each item's steps, opens one, and continues every waiting item", async () => {
    const user = userEvent.setup();
    const d = boxed();
    d.steps.push(
      { ...d.steps[1], id: "review#1", copy: { item: 1, value: "41", of: "review", afterEnded: [] } },
      { ...d.steps[1], id: "review#2", copy: { item: 2, value: "44", of: "review", afterEnded: [] } },
    );
    const state = (stepId: string, status: StepStatus) => ({
      stepId,
      status,
      runId: null,
      reason: null,
      waitingSince: null,
      continuedAt: null,
    });
    const v = runView();
    v.run.def = d;
    v.run.steps = [
      state("find", "succeeded"),
      state("summary", "pending"),
      state("each", "running"),
      state("review#1", "waiting"),
      state("review#2", "waiting"),
    ];
    v.steps = d.steps.map((s) => ({
      stepId: s.id,
      toolName: "Bug triage",
      publishes: false,
      preview: false,
      fields: {},
      command: null,
      commandError: null,
    }));
    ipc.pipelineRunView.mockResolvedValue(v);
    renderApp("/pipelines/runs/r1");

    const items = await screen.findByRole("region", { name: "Items of each" });
    expect(within(items).getAllByRole("listitem")).toHaveLength(2);
    await user.click(within(items).getByRole("button", { name: "review for 44 (Waiting for you)" }));
    const panel = screen.getByRole("complementary", { name: "Step review#2" });
    expect(within(panel).getByRole("button", { name: "Continue" })).toBeInTheDocument();

    await user.click(within(items).getByRole("button", { name: "Continue all 2 waiting" }));
    await waitFor(() => expect(ipc.continuePipelineStep).toHaveBeenCalledTimes(2));
    expect(ipc.continuePipelineStep).toHaveBeenCalledWith("r1", "review#1");
    expect(ipc.continuePipelineStep).toHaveBeenCalledWith("r1", "review#2");

    await user.click(
      within(screen.getByRole("group", { name: "Pipeline canvas" })).getByRole("button", {
        name: /^Box each/,
      }),
    );
    expect(screen.getByRole("complementary", { name: "Box each" })).toHaveTextContent(
      "all at once",
    );
  });
});
