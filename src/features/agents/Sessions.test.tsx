import { beforeEach, describe, expect, it, vi } from "vitest";
import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { makeAgentSession, makeManifest, makeProject, makeRun } from "@/test/fixtures";
import { ipc, resetIpc } from "@/test/ipc-mock";
import { renderApp } from "@/test/render";
import { formatTokens, sessionStatus, LIVE_FOR_MS } from "./format";

vi.mock("@/lib/ipc", () => import("@/test/ipc-mock"));
vi.mock("@/features/runs/Terminal", () => import("@/test/terminal-mock"));

const withLogs = () => makeProject({ manifest: makeManifest({ agentLogs: "logs/*.jsonl" }) });
const review = () =>
  makeProject({
    manifest: makeManifest({ id: "code-review", name: "Code review", agentLogs: "logs/*.jsonl" }),
  });

describe("Agent sessions on the Runs page", () => {
  beforeEach(resetIpc);

  it("lists every project's sessions with their cost, flags and run", async () => {
    ipc.listProjects.mockResolvedValue([withLogs(), review()]);
    ipc.listAgentSessions.mockImplementation(async (projectId) =>
      projectId === "code-review"
        ? [
            makeAgentSession({
              id: "logs/r.jsonl",
              ticket: "DE-3215",
              runId: null,
              refusals: 2,
              rateLimited: true,
              startedAt: new Date(Date.now() - 60_000).toISOString(),
            }),
          ]
        : [
            makeAgentSession(),
            makeAgentSession({
              id: "logs/acme__shop-PXM-1700-20261101-1000.jsonl",
              ticket: "PXM-1700",
              finished: false,
              costUsd: null,
              startedAt: new Date(Date.now() - 7_200_000).toISOString(),
              endedAt: new Date(Date.now() - 7_000_000).toISOString(),
            }),
          ],
    );
    renderApp("/runs?view=sessions");

    const table = await screen.findByRole("table", { name: "Agent sessions" });
    expect(screen.getByRole("tab", { name: "Agent sessions" })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    expect(screen.getByText(/3 sessions, \$4\.62 in all/)).toBeInTheDocument();
    const rows = within(table).getAllByRole("row").slice(1);
    expect(rows.map((r) => within(r).getByRole("link", { name: /-/ }).textContent)).toEqual([
      "DE-3215",
      "PXM-1817",
      "PXM-1700",
    ]);

    const outside = rows[0];
    expect(outside).toHaveTextContent("Code review");
    expect(outside).toHaveTextContent("2 refused");
    expect(outside).toHaveTextContent("Rate-limited");
    expect(within(outside).queryByRole("link", { name: "Open" })).not.toBeInTheDocument();
    expect(within(outside).getByRole("link", { name: "DE-3215" })).toHaveAttribute(
      "href",
      "/runs/sessions/code-review/logs/r.jsonl",
    );

    const done = rows[1];
    expect(done).toHaveTextContent("Jira pickup");
    expect(done).toHaveTextContent("Finished");
    expect(done).toHaveTextContent("84.2k");
    expect(done).toHaveTextContent("$2.31");
    expect(done).toHaveTextContent("2m 14s");
    expect(within(done).getByRole("link", { name: "Open" })).toHaveAttribute(
      "href",
      "/runs/19a4b2c3d4e-7f3a",
    );

    // Written two hours ago with no closing result: cut off, not running.
    expect(rows[2]).toHaveTextContent("Cut off");
  });

  it("filters by ticket and by project", async () => {
    const user = userEvent.setup();
    ipc.listProjects.mockResolvedValue([withLogs(), review()]);
    ipc.listAgentSessions.mockImplementation(async (projectId) =>
      projectId === "code-review"
        ? [makeAgentSession({ id: "b", ticket: "DE-3215" })]
        : [makeAgentSession({ id: "a", ticket: "PXM-1820" })],
    );
    renderApp("/runs?view=sessions");

    await user.type(await screen.findByRole("searchbox", { name: "Filter by ticket" }), "de-32");
    let table = screen.getByRole("table", { name: "Agent sessions" });
    expect(within(table).getByText("DE-3215")).toBeInTheDocument();
    expect(within(table).queryByText("PXM-1820")).not.toBeInTheDocument();
    expect(screen.getByText(/1 session, \$2\.31 in all/)).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Clear" }));
    await user.click(within(table).getByRole("button", { name: "Jira pickup" }));
    table = screen.getByRole("table", { name: "Agent sessions" });
    expect(within(table).getByText("PXM-1820")).toBeInTheDocument();
    expect(within(table).queryByText("DE-3215")).not.toBeInTheDocument();
  });

  it("switches between runs and sessions", async () => {
    const user = userEvent.setup();
    ipc.listProjects.mockResolvedValue([withLogs()]);
    ipc.listAgentSessions.mockResolvedValue([makeAgentSession()]);
    renderApp("/runs");

    await user.click(await screen.findByRole("tab", { name: "Agent sessions" }));

    expect(await screen.findByRole("table", { name: "Agent sessions" })).toBeInTheDocument();
  });

  it("says how to add agent logs when no project names any", async () => {
    ipc.listProjects.mockResolvedValue([makeProject()]);
    renderApp("/runs?view=sessions");

    expect(await screen.findByText("No agent logs to read")).toBeInTheDocument();
    expect(ipc.listAgentSessions).not.toHaveBeenCalled();
  });

  it("shows a run's agents and cost in the runs list", async () => {
    ipc.listProjects.mockResolvedValue([withLogs()]);
    ipc.listRuns.mockResolvedValue([makeRun({ status: "succeeded" })]);
    ipc.listAgentSessions.mockResolvedValue([makeAgentSession()]);
    renderApp("/runs");

    const runs = await screen.findByRole("table", { name: "Runs" });
    expect(await within(runs).findByText("3 agents · $2.31")).toBeInTheDocument();
  });

  it("has no Sessions tab on a tool's page", async () => {
    ipc.listProjects.mockResolvedValue([withLogs()]);
    renderApp("/tools/jira-pickup/pickup");

    await screen.findByRole("heading", { level: 1, name: "Pick up tickets" });
    expect(screen.queryByRole("tab", { name: "Sessions" })).not.toBeInTheDocument();
  });
});

describe("Run page sessions", () => {
  beforeEach(resetIpc);

  it("shows the run's agent sessions under its header", async () => {
    ipc.listProjects.mockResolvedValue([withLogs()]);
    ipc.getRun.mockResolvedValue(
      makeRun({ status: "succeeded", endedAt: new Date().toISOString() }),
    );
    ipc.listAgentSessions.mockResolvedValue([makeAgentSession({ refusals: 1 })]);
    renderApp("/runs/19a4b2c3d4e-7f3a");

    const strip = await screen.findByRole("region", { name: "Agent sessions" });
    expect(ipc.listAgentSessions).toHaveBeenCalledWith("jira-pickup", "19a4b2c3d4e-7f3a");
    expect(strip).toHaveTextContent("PXM-1817");
    expect(strip).toHaveTextContent("3 agents, 57 model calls");
    expect(strip).toHaveTextContent("peak context 84.2k");
    expect(strip).toHaveTextContent("$2.31");
    expect(strip).toHaveTextContent("1 refused");
  });

  it("shows nothing for a run without sessions", async () => {
    ipc.listProjects.mockResolvedValue([withLogs()]);
    ipc.getRun.mockResolvedValue(makeRun());
    renderApp("/runs/19a4b2c3d4e-7f3a");

    await screen.findByRole("heading", { name: "Pick up tickets" });
    expect(screen.queryByRole("region", { name: "Agent sessions" })).not.toBeInTheDocument();
  });
});

describe("session formatting", () => {
  it("formats token counts", () => {
    expect(formatTokens(850)).toBe("850");
    expect(formatTokens(12_000)).toBe("12k");
    expect(formatTokens(84_210)).toBe("84.2k");
    expect(formatTokens(184_400)).toBe("184k");
    expect(formatTokens(1_250_000)).toBe("1.3M");
  });

  it("tells a running session from a cut-off one by when it was last written", () => {
    const now = Date.parse("2026-11-04T10:00:00Z");
    const open = (msAgo: number) =>
      makeAgentSession({ finished: false, endedAt: new Date(now - msAgo).toISOString() });

    expect(sessionStatus(open(30_000), now)).toEqual({ status: "running", label: "Running" });
    expect(sessionStatus(open(LIVE_FOR_MS + 1000), now)).toEqual({
      status: "lost",
      label: "Cut off",
    });
    expect(sessionStatus(makeAgentSession({ isError: true }), now).label).toBe("Failed");
  });
});
