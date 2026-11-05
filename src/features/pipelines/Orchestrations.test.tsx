import { beforeEach, describe, expect, it, vi } from "vitest";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { makeManifest, makeParam, makeProject, makeTool } from "@/test/fixtures";
import { ipc, resetIpc } from "@/test/ipc-mock";
import { renderApp } from "@/test/render";
import type { Orchestration, OrchestrationItem } from "@/lib/ipc";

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
            params: [
              makeParam({ name: "client", type: "client", label: "Client", required: true }),
              makeParam({ name: "target", type: "string", label: "Ticket" }),
            ],
            env: [],
          }),
        ],
      }),
    }),
  ]);
});

describe("Orchestrations", () => {
  it("shows each request with what waits for you, and approves and answers", async () => {
    const user = userEvent.setup();
    ipc.getOrchestration.mockResolvedValue(orchestration());
    renderApp("/pipelines/orchestrations/o1");
    const round = await screen.findByRole("region", { name: "Round 1" });
    expect(
      within(round).getByRole("listitem", { name: "Run agents/bug-triage" }),
    ).toHaveTextContent("Why: size it");
    expect(within(round).getByRole("listitem", { name: "Run other/rm" })).toHaveTextContent(
      "isn't on its list",
    );
    const pickup = within(round).getByRole("listitem", { name: "Run jira-pickup/pickup" });
    await user.click(within(pickup).getByRole("button", { name: "Approve" }));
    expect(ipc.decideOrchestrationItem).toHaveBeenCalledWith("o1", 2, true, null);
    const ask = within(round).getByRole("listitem", { name: "Asks: Is this in scope?" });
    await user.type(within(ask).getByLabelText("Your answer"), "Yes");
    await user.click(within(ask).getByRole("button", { name: "Answer" }));
    expect(ipc.decideOrchestrationItem).toHaveBeenCalledWith("o1", 3, true, "Yes");
    expect(screen.getByText(/1 of 5 runs/)).toBeInTheDocument();
  });

  it("offers Allow more at the caps", async () => {
    const user = userEvent.setup();
    ipc.getOrchestration.mockResolvedValue(
      orchestration({
        items: [item({ position: 0, kind: "orchestrator" }), item({ position: 1, status: "cap" })],
      }),
    );
    renderApp("/pipelines/orchestrations/o1");
    await user.click(await screen.findByRole("button", { name: "Allow more" }));
    expect(ipc.allowMoreOrchestration).toHaveBeenCalledWith("o1");
  });

  it("starts one from the Pipelines page", async () => {
    const user = userEvent.setup();
    ipc.listOrchestrators.mockResolvedValue([
      {
        projectId: "agents",
        agentId: "boss",
        name: "Boss",
        orchestrates: { tools: ["agents/bug-triage"], maxSpawns: 3, maxCostUsd: 2 },
      },
    ]);
    ipc.startOrchestration.mockResolvedValue(orchestration());
    ipc.getOrchestration.mockResolvedValue(orchestration());
    renderApp("/pipelines");
    const section = await screen.findByRole("region", { name: "Orchestrations" });
    await user.click(within(section).getByRole("button", { name: "New orchestration" }));
    const dialog = await screen.findByRole("dialog", { name: "New orchestration" });
    await user.click(within(dialog).getByRole("combobox", { name: "Orchestrator" }));
    await user.click(await screen.findByRole("option", { name: "Boss" }));
    expect(dialog).toHaveTextContent("May ask for agents/bug-triage; at most 3 runs and $2.00");
    await user.click(within(dialog).getByRole("combobox", { name: "Client" }));
    await user.click(await screen.findByRole("option", { name: "FP_BAU" }));
    await user.type(within(dialog).getByLabelText("Ticket"), "de-7");
    await user.click(within(dialog).getByRole("button", { name: "Start" }));
    await waitFor(() =>
      expect(ipc.startOrchestration).toHaveBeenCalledWith("agents", "boss", {
        params: { client: "FP_BAU", target: "DE-7" },
        env: {},
      }),
    );
  });
});
