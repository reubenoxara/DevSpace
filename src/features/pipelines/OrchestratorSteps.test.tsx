import { beforeEach, describe, expect, it, vi } from "vitest";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { makeManifest, makeParam, makeProject, makeTool } from "@/test/fixtures";
import { ipc, resetIpc } from "@/test/ipc-mock";
import { renderApp } from "@/test/render";
import type {
  Orchestration,
  OrchestrationItem,
  PipelineDef,
  PipelineRunView,
  PipelineView,
} from "@/lib/ipc";

vi.mock("@/lib/ipc", () => import("@/test/ipc-mock"));

const item = (o: Partial<OrchestrationItem>): OrchestrationItem => ({
  position: 0,
  round: 0,
  kind: "run",
  tool: null,
  inputs: null,
  why: null,
  question: null,
  status: "done",
  reason: null,
  runId: null,
  answer: null,
  ...o,
});

const orchestration = (o: Partial<Orchestration> = {}): Orchestration => ({
  id: "o1",
  projectId: "agents",
  agentId: "boss",
  inputs: { params: { client: "FP_BAU" }, env: {} },
  tools: ["agents/bug-triage", "jira-pickup/pickup"],
  status: "waiting",
  reason: "A run that publishes waits for Approve.",
  sessionId: "s1",
  maxSpawns: 5,
  maxCostUsd: 5,
  createdAt: "2026-11-05T10:00:00.000Z",
  endedAt: null,
  pipelineRunId: "r1",
  stepId: "conduct",
  items: [
    item({ position: 0, kind: "orchestrator", tool: "agents/boss", runId: "r0" }),
    item({
      position: 1,
      tool: "agents/bug-triage",
      inputs: { params: { target: "DE-1" }, env: {} },
      why: "size it",
      runId: "r1",
    }),
    item({ position: 2, tool: "jira-pickup/pickup", status: "approval", reason: "It publishes." }),
    item({ position: 3, kind: "ask", question: "Is this in scope?", status: "question" }),
    item({
      position: 4,
      tool: "other/rm",
      status: "refused",
      reason: "other/rm isn't on its list of tools.",
    }),
  ],
  ...o,
});

const def = (): PipelineDef => ({
  name: "Conducted",
  description: null,
  inputs: [{ name: "client", label: "Client", required: true }],
  steps: [
    {
      id: "conduct",
      projectId: "agents",
      toolId: "boss",
      after: [],
      inputs: { client: "{inputs.client}" },
      gate: { manual: false, review: false, condition: null },
    },
  ],
});

const runView = (o: Orchestration): PipelineRunView => ({
  run: {
    id: "r1",
    pipelineId: "p1",
    def: def(),
    inputs: { client: "FP_BAU" },
    status: "waiting",
    createdAt: "2026-11-05T10:00:00.000Z",
    endedAt: null,
    batchId: null,
    scheduleId: null,
    reason: null,
    steps: [
      {
        stepId: "conduct",
        status: "asking",
        runId: "r0",
        reason: o.reason,
        waitingSince: "2026-11-05T10:02:00.000Z",
        continuedAt: null,
        orchestration: o,
      },
    ],
  },
  steps: [
    {
      stepId: "conduct",
      toolName: "Boss",
      publishes: false,
      preview: false,
      fields: {},
      command: null,
      commandError: null,
    },
  ],
  decisions: [],
});

beforeEach(() => {
  resetIpc();
  ipc.listProjects.mockResolvedValue([
    makeProject({
      clients: ["FP_BAU"],
      manifest: makeManifest({
        id: "agents",
        name: "Agents",
        tools: [
          makeTool({
            id: "boss",
            name: "Boss",
            params: [makeParam({ name: "client", type: "client", label: "Client", required: true })],
            env: [
              makeParam({ name: "DEVSPACE_ORCHESTRATION", type: "string" }),
              makeParam({ name: "DEVSPACE_RESUME_SESSION", type: "string" }),
            ],
          }),
        ],
      }),
    }),
  ]);
  ipc.listOrchestrators.mockResolvedValue([
    {
      projectId: "agents",
      agentId: "boss",
      name: "Boss",
      orchestrates: { tools: ["agents/bug-triage"], maxSpawns: 3, maxCostUsd: 2 },
    },
  ]);
});

describe("Orchestrator steps", () => {
  it("shows each request on the run's page, and approves and answers there", async () => {
    const user = userEvent.setup();
    ipc.pipelineRunView.mockResolvedValue(runView(orchestration()));
    renderApp("/pipelines/runs/r1");
    const round = await screen.findByRole("region", { name: "Round 1" });
    expect(
      within(round).getByRole("listitem", { name: "Run agents/bug-triage" }),
    ).toHaveTextContent("Why: size it");
    expect(within(round).getByRole("listitem", { name: "Run other/rm" })).toHaveTextContent(
      "isn't on its list",
    );
    const pickup = within(round).getByRole("listitem", { name: "Run jira-pickup/pickup" });
    await user.click(within(pickup).getByRole("button", { name: "Approve" }));
    expect(ipc.decideStepRequest).toHaveBeenCalledWith("r1", "conduct", 2, true, null);
    const ask = within(round).getByRole("listitem", { name: "Asks: Is this in scope?" });
    await user.type(within(ask).getByLabelText("Your answer"), "Yes");
    await user.click(within(ask).getByRole("button", { name: "Answer" }));
    expect(ipc.decideStepRequest).toHaveBeenCalledWith("r1", "conduct", 3, true, "Yes");
    expect(screen.getByText(/1 of 5 runs/)).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: /Step conduct: Boss \(Waiting for you\)/ }),
    ).toBeInTheDocument();
  });

  it("offers Allow more at the caps", async () => {
    const user = userEvent.setup();
    ipc.pipelineRunView.mockResolvedValue(
      runView(
        orchestration({
          reason: null,
          items: [
            item({ position: 0, kind: "orchestrator" }),
            item({ position: 1, status: "cap" }),
          ],
        }),
      ),
    );
    renderApp("/pipelines/runs/r1");
    await user.click(await screen.findByRole("button", { name: "Allow more" }));
    expect(ipc.allowMoreStep).toHaveBeenCalledWith("r1", "conduct");
  });

  it("lowers an orchestrator step's caps in the editor and hides DevSpace's own inputs", async () => {
    const user = userEvent.setup();
    const view: PipelineView = {
      id: "p1",
      projectId: "agents",
      file: "~/Workspace/oxara/DevSpace/pipelines/p1.json",
      def: def(),
      version: "1",
      updatedAt: "2026-11-05T10:00:00.000Z",
      problems: [],
    };
    ipc.getPipeline.mockResolvedValue(view);
    ipc.listPipelineRuns.mockResolvedValue([]);
    ipc.savePipeline.mockResolvedValue(view);
    renderApp("/pipelines/p1");
    const inspector = await screen.findByRole("complementary", { name: "Step conduct" });
    await waitFor(() =>
      expect(inspector).toHaveTextContent(
        "May ask for agents/bug-triage; at most 3 runs and $2.00 before it waits for you.",
      ),
    );
    expect(within(inspector).queryByLabelText(/DEVSPACE_/)).not.toBeInTheDocument();
    expect(
      screen.getByLabelText(/^Orchestrator: May ask for agents\/bug-triage/),
    ).toBeInTheDocument();
    await user.type(within(inspector).getByLabelText("Most runs"), "2");
    expect(inspector).toHaveTextContent("at most 2 runs and $2.00");
    await user.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(ipc.savePipeline).toHaveBeenCalled());
    const saved = ipc.savePipeline.mock.calls[0][1] as PipelineDef;
    expect(saved.steps[0].caps).toEqual({ maxSpawns: 2 });
  });
});
