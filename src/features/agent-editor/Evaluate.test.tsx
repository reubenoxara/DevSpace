import { beforeEach, describe, expect, it, vi } from "vitest";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import {
  makeAgentFiles,
  makeManifest,
  makeProject,
  makeTool,
  makeWorkspace,
} from "@/test/fixtures";
import { ipc, resetIpc } from "@/test/ipc-mock";
import { renderApp } from "@/test/render";
import type { EvaluationView, PairView, TestCase } from "@/lib/ipc";

vi.mock("@/lib/ipc", () => import("@/test/ipc-mock"));
vi.mock("@/features/config/CodeEditor", () => import("@/test/code-editor-mock"));

const agents = () =>
  makeProject({
    agentVariants: { "bug-triage-opus": "bug-triage" },
    manifest: makeManifest({
      id: "agents",
      name: "Agents",
      agents: "*/agent.json",
      tools: [
        makeTool({ id: "bug-triage", name: "Bug triage", params: [] }),
        makeTool({ id: "bug-triage-opus", name: "Bug triage (Opus)", params: [] }),
      ],
    }),
  });

const test1: TestCase = {
  id: "t1",
  client: "FP_BAU",
  ticket: "DE-1",
  inputs: {},
  expected: { size: "S", cause: "Rounding" },
  checks: [],
  note: null,
};

const pair = (agentId: string, overrides: Partial<PairView> = {}): PairView => ({
  position: agentId === "bug-triage" ? 0 : 1,
  agentId,
  test: test1,
  runId: `run-${agentId}`,
  error: null,
  status: "succeeded",
  startedAt: "2026-11-05T10:00:00.000Z",
  endedAt: "2026-11-05T10:01:30.000Z",
  costUsd: agentId === "bug-triage" ? 0.5 : 1.5,
  turns: 18,
  refusals: agentId === "bug-triage" ? 1 : 0,
  fields: [
    { field: "size", expected: "S", got: "S", matches: true },
    { field: "cause", expected: "Rounding", got: "Tax", matches: false },
  ],
  hasReport: true,
  rating: null,
  note: null,
  ...overrides,
});

const view = (pairs: PairView[]): EvaluationView => ({
  id: "e1",
  projectId: "agents",
  agentId: "bug-triage",
  status: "finished",
  concurrency: 2,
  estimatedCost: 2,
  createdAt: new Date().toISOString(),
  pairs,
});

beforeEach(() => {
  resetIpc();
  ipc.listWorkspaces.mockResolvedValue([makeWorkspace()]);
  ipc.listProjects.mockResolvedValue([agents()]);
  ipc.agentFiles.mockResolvedValue(makeAgentFiles());
  ipc.saveAgentFiles.mockImplementation(async () => makeAgentFiles());
  ipc.runReport.mockImplementation(async (id) => ({
    text: `size: S\ncause: from ${id}\n`,
    truncated: false,
  }));
});

async function open(user: ReturnType<typeof userEvent.setup>, item: string) {
  const nav = await screen.findByRole("navigation", { name: "Agent files" });
  await user.click(within(nav).getByRole("button", { name: item }));
}

describe("Tests", () => {
  it("adds a test ticket with its expected answer and saves the set", async () => {
    const user = userEvent.setup();
    ipc.saveAgentTests.mockImplementation(async (_p, _a, _v, tests) => ({
      agentId: "bug-triage",
      displayFile: "~/x/tests.json",
      version: "2",
      tests,
    }));
    renderApp("/agents/agents/bug-triage?tab=agent");
    await open(user, "Tests");
    await user.click(await screen.findByRole("button", { name: "Add test" }));
    const row = within(screen.getByRole("listitem", { name: "Test t1" }));
    await user.type(row.getByLabelText("Ticket"), "de-3102");
    await user.type(row.getByRole("textbox", { name: "Expected size" }), "S");
    await user.click(screen.getByRole("button", { name: "Save tests" }));
    await waitFor(() => expect(ipc.saveAgentTests).toHaveBeenCalled());
    const [, agentId, version, tests] = ipc.saveAgentTests.mock.calls[0];
    expect([agentId, version]).toEqual(["bug-triage", "missing"]);
    expect(tests[0]).toMatchObject({
      id: "t1",
      client: "FP_BAU",
      ticket: "DE-3102",
      expected: { size: "S" },
    });
  });
});

describe("Evaluate", () => {
  it("estimates a comparison, asks, then starts it", async () => {
    const user = userEvent.setup();
    ipc.agentTests.mockResolvedValue({
      agentId: "bug-triage",
      displayFile: "x",
      version: "1",
      tests: [test1],
    });
    ipc.estimateEvaluation.mockResolvedValue({
      runs: 2,
      cost: 1.2,
      agents: [
        { agentId: "bug-triage", averageCost: 0.5, history: 3 },
        { agentId: "bug-triage-opus", averageCost: 0.7, history: 1 },
      ],
    });
    ipc.startEvaluation.mockResolvedValue(view([]).valueOf() as never);
    ipc.evaluationView.mockResolvedValue(view([pair("bug-triage"), pair("bug-triage-opus")]));
    renderApp("/agents/agents/bug-triage?tab=agent");
    await open(user, "Evaluate");

    const panel = await screen.findByRole("region", { name: "Evaluate" });
    expect(
      within(panel).getByRole("checkbox", { name: "Bug triage (Opus) (variant)" }),
    ).toBeChecked();
    await user.click(within(panel).getByRole("button", { name: "Compare…" }));
    expect(ipc.estimateEvaluation).toHaveBeenCalledWith(
      "agents",
      "bug-triage",
      ["bug-triage", "bug-triage-opus"],
      ["t1"],
    );
    const dialog = await screen.findByRole("dialog", { name: "Start this comparison?" });
    expect(dialog).toHaveTextContent("About $1.20");
    expect(ipc.startEvaluation).not.toHaveBeenCalled();
    await user.click(within(dialog).getByRole("button", { name: "Start 2 runs" }));
    await waitFor(() =>
      expect(ipc.startEvaluation).toHaveBeenCalledWith(
        "agents",
        "bug-triage",
        ["bug-triage", "bug-triage-opus"],
        ["t1"],
        2,
      ),
    );
    expect(
      await screen.findByRole("heading", { name: "Comparison of Bug triage" }),
    ).toBeInTheDocument();
  });

  it("shows results by version, and reviews blind until every report is rated", async () => {
    const user = userEvent.setup();
    ipc.evaluationView.mockResolvedValue(view([pair("bug-triage"), pair("bug-triage-opus")]));
    renderApp("/agents/agents/evaluations/e1");

    const table = within(await screen.findByRole("region", { name: "By version" }));
    // Names arrive with the project list.
    await table.findByText("Bug triage (Opus)");
    const rows = table.getAllByRole("row");
    expect(rows[1]).toHaveTextContent(/^Bug triage1\/1/);
    expect(rows[1]).toHaveTextContent("$0.50");
    expect(rows[1]).toHaveTextContent("1/2");
    expect(rows[1]).toHaveTextContent("90s");
    expect(rows[1]).toHaveTextContent("For clients");
    expect(rows[2]).toHaveTextContent(/^Bug triage \(Opus\)1\/1/);
    expect(within(rows[2]).getByRole("button", { name: "Use for clients" })).toBeInTheDocument();

    await user.click(screen.getByRole("tab", { name: "Blind review" }));
    const review = await screen.findByRole("region", { name: "Blind review" });
    expect(within(review).getByRole("article", { name: "Report A" })).toBeInTheDocument();
    expect(within(review).getByRole("article", { name: "Report B" })).toBeInTheDocument();
    expect(review).not.toHaveTextContent("Bug triage (Opus)");
    await user.click(
      within(within(review).getByRole("article", { name: "Report A" })).getByRole("button", {
        name: "4 out of 5",
      }),
    );
    await waitFor(() => expect(ipc.rateRun).toHaveBeenCalled());
    expect(ipc.rateRun.mock.calls[0][0]).toBe("e1");
    expect(ipc.rateRun.mock.calls[0][2]).toBe(4);
  });

  it("names the versions once every report of a test is rated", async () => {
    const user = userEvent.setup();
    ipc.evaluationView.mockResolvedValue(
      view([pair("bug-triage", { rating: 3 }), pair("bug-triage-opus", { rating: 5 })]),
    );
    renderApp("/agents/agents/evaluations/e1");
    await user.click(await screen.findByRole("tab", { name: "Blind review" }));
    const review = await screen.findByRole("region", { name: "Blind review" });
    expect(review).toHaveTextContent("Bug triage (Opus)");
  });

  it("puts a variant's files into the original for clients, after a diff", async () => {
    const user = userEvent.setup();
    const original = makeAgentFiles();
    const variant = {
      ...makeAgentFiles(),
      id: "bug-triage-opus",
      def: { ...original.def!, name: "Bug triage (Opus)", variantOf: "bug-triage", model: "opus" },
      files: original.files.map((f) =>
        f.path === "SKILL.md" ? { ...f, text: "# Better skill\n" } : f,
      ),
    };
    ipc.agentFiles.mockImplementation(async (_p, id) => (id === "bug-triage" ? original : variant));
    ipc.evaluationView.mockResolvedValue(view([pair("bug-triage"), pair("bug-triage-opus")]));
    renderApp("/agents/agents/evaluations/e1");

    await user.click(await screen.findByRole("button", { name: "Use for clients" }));
    const dialog = await screen.findByRole("dialog", {
      name: "Use Bug triage (Opus) for clients?",
    });
    const diff = within(dialog).getByLabelText("Diff");
    expect(diff).toHaveTextContent('+ "model": "opus",');
    expect(diff).toHaveTextContent("+# Better skill");
    expect(diff).not.toHaveTextContent("variantOf");
    await user.click(within(dialog).getByRole("button", { name: "Use for clients" }));
    await waitFor(() => expect(ipc.saveAgentFiles).toHaveBeenCalled());
    const [, agentId, changes] = ipc.saveAgentFiles.mock.calls[0];
    expect(agentId).toBe("bug-triage");
    expect(JSON.parse(changes.find((c) => c.path === "agent.json")!.text!).name).toBe("Bug triage");
  });
});
