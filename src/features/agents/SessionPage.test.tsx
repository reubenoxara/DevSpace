import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { IpcError } from "@/lib/ipc-error";
import { at, makeManifest, makeProject, makeSessionView } from "@/test/fixtures";
import { ipc, resetIpc } from "@/test/ipc-mock";
import { renderApp } from "@/test/render";
import {
  agentState,
  clampRange,
  layout,
  MIN_SPAN,
  NODE_H,
  NODE_W,
  COL_GAP,
  parts,
  span,
} from "./model";

vi.mock("@/lib/ipc", () => import("@/test/ipc-mock"));

const PATH = "/runs/sessions/jira-pickup/logs/acme__shop-PXM-1817-20261104-0910.jsonl";

describe("Session page", () => {
  beforeEach(() => {
    resetIpc();
    ipc.listProjects.mockResolvedValue([
      makeProject({ manifest: makeManifest({ agentLogs: "logs/*.jsonl" }) }),
    ]);
    ipc.agentSession.mockResolvedValue(makeSessionView());
  });

  it("loads the session named in the URL and shows its graph, timeline and inspector", async () => {
    renderApp(PATH);

    expect(await screen.findByRole("heading", { level: 1, name: "PXM-1817" })).toBeInTheDocument();
    expect(ipc.agentSession).toHaveBeenCalledWith(
      "jira-pickup",
      "logs/acme__shop-PXM-1817-20261104-0910.jsonl",
    );
    expect(screen.getByRole("navigation", { name: "Breadcrumb" })).toHaveTextContent(
      "Runs/Agent sessions/Jira pickup/PXM-1817",
    );
    expect(screen.getByRole("link", { name: "Open run" })).toHaveAttribute(
      "href",
      "/runs/19a4b2c3d4e-7f3a",
    );

    const graph = screen.getByRole("region", { name: "Graph" });
    expect(within(graph).getByRole("button", { name: /Orchestrator/ })).toBeInTheDocument();
    expect(within(graph).getByRole("button", { name: /^Spec review/ })).toHaveTextContent("Done");

    const timeline = screen.getByRole("list", { name: "Timeline" });
    expect(within(timeline).getAllByRole("listitem")).toHaveLength(3);

    // The orchestrator is selected to start with.
    const inspector = screen.getByRole("complementary", { name: "Inspector" });
    expect(within(inspector).getByRole("heading", { name: "Orchestrator" })).toBeInTheDocument();
    expect(inspector).toHaveTextContent("/review-ticket PXM-1817");
    expect(inspector).toHaveTextContent("1 refused");
  });

  it("shows an agent's task, result and compression when picked", async () => {
    const user = userEvent.setup();
    renderApp(PATH);
    const graph = await screen.findByRole("region", { name: "Graph" });

    await user.click(within(graph).getByRole("button", { name: /^Spec review/ }));

    const inspector = screen.getByRole("complementary", { name: "Inspector" });
    expect(within(inspector).getByRole("heading", { name: "Spec review" })).toBeInTheDocument();
    expect(inspector).toHaveTextContent("Check the change against the ticket.");
    expect(inspector).toHaveTextContent("Two gaps against the acceptance criteria.");
    // Held 46k at its peak, handed back 1.2k.
    expect(inspector).toHaveTextContent("38.3×");
  });

  it("lists an agent's tool calls up to the playhead, newest first", async () => {
    const user = userEvent.setup();
    renderApp(PATH);
    const inspector = await screen.findByRole("complementary", { name: "Inspector" });

    let tools = within(inspector).getByRole("region", { name: "Tool calls" });
    expect(
      within(tools)
        .getAllByRole("button")
        .map((b) => b.textContent),
    ).toEqual(["Bashrm -rf buildrefused", "AgentSpec review1s"]);

    // 50 s in, the refused Bash call (at 100 s) hasn't happened yet.
    fireEvent.change(screen.getByRole("slider", { name: "Playhead" }), {
      target: { value: String(Date.parse(at(50))) },
    });
    tools = within(inspector).getByRole("region", { name: "Tool calls" });
    expect(tools).toHaveTextContent("Tool calls (1 of 2)");

    await user.click(within(tools).getByRole("button", { name: /Spec review/ }));
    expect(within(inspector).getByRole("heading", { name: "Agent" })).toBeInTheDocument();
  });

  it("labels a tool call on the timeline when the pointer is over it", async () => {
    const user = userEvent.setup();
    renderApp(PATH);
    const timeline = await screen.findByRole("list", { name: "Timeline" });

    await user.hover(within(timeline).getByRole("button", { name: "Bash rm -rf build" }));

    expect(screen.getByRole("tooltip")).toHaveTextContent("Bash · 1s · refusedrm -rf build");
  });

  it("zooms the timeline in and back out", async () => {
    const user = userEvent.setup();
    renderApp(PATH);
    await screen.findByRole("list", { name: "Timeline" });
    expect(screen.getByRole("button", { name: "Fit" })).toBeDisabled();

    await user.click(screen.getByRole("button", { name: "Zoom in" }));

    // Half of the two minutes, centred on the playhead at the end.
    expect(screen.getByText(/^Showing 1m 0s–2m 0s of 2m 0s/)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Fit" }));
    expect(screen.getByText(/^Drag across the lanes/)).toBeInTheDocument();
  });

  it("zooms into the stretch dragged across, and seeks on a click", async () => {
    renderApp(PATH);
    const timeline = await screen.findByRole("list", { name: "Timeline" });
    const track = within(timeline).getAllByRole("listitem")[0].querySelector("[data-track]")!;
    // jsdom has no layout: make the lane 1200 px wide, one pixel per 100 ms.
    vi.spyOn(track, "getBoundingClientRect").mockReturnValue(
      DOMRect.fromRect({ x: 0, y: 0, width: 1200, height: 44 }),
    );

    fireEvent.pointerDown(track, { button: 0, clientX: 300, pointerId: 1 });
    fireEvent.pointerMove(track, { clientX: 600, pointerId: 1 });
    fireEvent.pointerUp(track, { clientX: 600, pointerId: 1 });
    expect(screen.getByText(/^Showing 30s–1m 0s of 2m 0s/)).toBeInTheDocument();

    fireEvent.pointerDown(track, { button: 0, clientX: 600, pointerId: 1 });
    fireEvent.pointerUp(track, { clientX: 600, pointerId: 1 });
    // Half-way through the 30 s shown: 45 s in.
    expect(screen.getByText("45s / 2m 0s")).toBeInTheDocument();
  });

  it("lists an edge's handoffs, newest first", async () => {
    const user = userEvent.setup();
    renderApp(PATH);
    await screen.findByRole("region", { name: "Graph" });

    await user.click(screen.getByRole("button", { name: "Handoffs to Spec review" }));

    const inspector = screen.getByRole("complementary", { name: "Inspector" });
    const titles = within(inspector)
      .getAllByText(/Task down|Result up/)
      .map((e) => e.textContent);
    expect(titles).toEqual(["Result up", "Task down"]);
  });

  it("draws the moment the playhead is at", async () => {
    renderApp(PATH);
    const graph = await screen.findByRole("region", { name: "Graph" });

    // 15 s in: the spec reviewer is working; the quality reviewer isn't spawned yet.
    fireEvent.change(screen.getByRole("slider", { name: "Playhead" }), {
      target: { value: String(Date.parse(at(15))) },
    });

    expect(within(graph).getByRole("button", { name: /^Spec review/ })).toHaveTextContent("Active");
    expect(within(graph).getByRole("button", { name: /^Quality review/ })).toHaveTextContent(
      "Not spawned yet",
    );
    expect(screen.getByText("15s / 2m 0s")).toBeInTheDocument();
  });

  it("opens on the timeline alone for a session with one agent", async () => {
    const view = makeSessionView();
    ipc.agentSession.mockResolvedValue({ ...view, agents: view.agents.slice(0, 1) });
    renderApp(PATH);

    expect(await screen.findByRole("list", { name: "Timeline" })).toBeInTheDocument();
    expect(screen.queryByRole("region", { name: "Graph" })).not.toBeInTheDocument();
  });

  it("says when the log isn't one of the project's", async () => {
    ipc.agentSession.mockRejectedValue(new IpcError({ kind: "notFound", message: "agent log x" }));
    renderApp(PATH);

    expect(await screen.findByText("Session not found")).toBeInTheDocument();
  });
});

describe("agent view model", () => {
  const view = makeSessionView();

  it("lays the agents out as a tree, each parent centred on its children", () => {
    const nodes = layout(view, "expanded");
    const [main, spec, quality] = ["0", "1", "2"].map((k) => nodes.find((n) => n.key === k)!);
    expect(spec.x).toBe(NODE_W + COL_GAP);
    expect(quality.y).toBeGreaterThanOrEqual(spec.y + NODE_H);
    expect(main.y).toBe((spec.y + quality.y) / 2);
  });

  it("groups instances of a role under one box when aggregated", () => {
    const nodes = layout(view, "aggregated");
    expect(nodes).toHaveLength(2);
    expect(nodes[1]).toMatchObject({ label: "general-purpose", detail: "×2" });
  });

  it("knows each agent's state at a moment", () => {
    const { start } = span(view, false, Date.now());
    const state = (i: number, s: number) =>
      agentState(view.agents[i], view, false, Date.parse(at(s)), start);
    expect([state(1, 5), state(1, 30), state(1, 61)]).toEqual(["waiting", "active", "done"]);
    expect(state(0, 119)).toBe("active");
    expect(state(0, 120)).toBe("done");
  });

  it("keeps a zoomed stretch inside the session and not too narrow", () => {
    expect(clampRange({ from: -50, to: 2950 }, 0, 10_000)).toEqual({ from: 0, to: 3000 });
    expect(clampRange({ from: 9000, to: 11_000 }, 0, 10_000)).toEqual({ from: 8000, to: 10_000 });
    expect(clampRange({ from: 500, to: 501 }, 0, 60_000)).toEqual({
      from: 500,
      to: 500 + MIN_SPAN,
    });
    expect(clampRange({ from: -1, to: 99 }, 0, 50)).toEqual({ from: 0, to: 50 });
  });

  it("scales an estimate that's over down to the real context", () => {
    const call = {
      ...view.agents[0].calls[0],
      context: 1000,
      breakdown: { sys: 800, task: 400, data: 0, tool: 0, own: 0, unattributed: -200 },
    };
    const total = parts(call).reduce((s, p) => s + p.tokens, 0);
    expect(total).toBeCloseTo(1000);
    expect(parts(call).find((p) => p.part === "unattributed")).toBeUndefined();
  });
});
