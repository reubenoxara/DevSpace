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

describe("Sessions tab", () => {
  beforeEach(resetIpc);

  it("lists the project's sessions with their cost, flags and run", async () => {
    ipc.listProjects.mockResolvedValue([withLogs()]);
    ipc.listAgentSessions.mockResolvedValue([
      makeAgentSession({ ticket: "PXM-1820", refusals: 2, rateLimited: true, runId: null }),
      makeAgentSession(),
      makeAgentSession({
        id: "logs/acme__shop-PXM-1700-20261101-1000.jsonl",
        ticket: "PXM-1700",
        finished: false,
        costUsd: null,
      }),
    ]);
    renderApp("/tools/jira-pickup/pickup?tab=sessions");

    const table = await screen.findByRole("table", { name: "Agent sessions" });
    expect(ipc.listAgentSessions).toHaveBeenCalledWith("jira-pickup", undefined);
    expect(screen.getByText(/3 sessions, \$4\.62 in all/)).toBeInTheDocument();

    const refused = within(table).getByRole("row", { name: /PXM-1820/ });
    expect(refused).toHaveTextContent("2 refused");
    expect(refused).toHaveTextContent("Rate-limited");
    expect(within(refused).queryByRole("link", { name: "Open" })).not.toBeInTheDocument();

    const done = within(table).getByRole("row", { name: /PXM-1817/ });
    expect(done).toHaveTextContent("Finished");
    expect(done).toHaveTextContent("84.2k");
    expect(done).toHaveTextContent("$2.31");
    expect(done).toHaveTextContent("2m 14s");
    expect(within(done).getByRole("link", { name: "Open" })).toHaveAttribute(
      "href",
      "/runs/19a4b2c3d4e-7f3a",
    );

    // Written an hour ago with no closing result: cut off, not running.
    expect(within(table).getByRole("row", { name: /PXM-1700/ })).toHaveTextContent("Cut off");
  });

  it("filters by ticket", async () => {
    const user = userEvent.setup();
    ipc.listProjects.mockResolvedValue([withLogs()]);
    ipc.listAgentSessions.mockResolvedValue([
      makeAgentSession({ id: "a", ticket: "PXM-1820" }),
      makeAgentSession({ id: "b", ticket: "DE-3215" }),
    ]);
    renderApp("/tools/jira-pickup/pickup?tab=sessions");

    await user.type(await screen.findByRole("searchbox", { name: "Filter by ticket" }), "de-32");

    const table = screen.getByRole("table", { name: "Agent sessions" });
    expect(within(table).getByText("DE-3215")).toBeInTheDocument();
    expect(within(table).queryByText("PXM-1820")).not.toBeInTheDocument();
    expect(screen.getByText(/1 session, \$2\.31 in all/)).toBeInTheDocument();
  });

  it("says where sessions come from when there are none", async () => {
    ipc.listProjects.mockResolvedValue([withLogs()]);
    renderApp("/tools/jira-pickup/pickup?tab=sessions");

    expect(await screen.findByText("No agent sessions yet")).toBeInTheDocument();
    expect(screen.getByText("logs/*.jsonl")).toBeInTheDocument();
  });

  it("has no tab for projects without agent logs", async () => {
    ipc.listProjects.mockResolvedValue([makeProject()]);
    renderApp("/tools/jira-pickup/pickup?tab=sessions");

    await screen.findByRole("heading", { level: 1, name: "Pick up tickets" });
    expect(screen.queryByRole("tab", { name: "Sessions" })).not.toBeInTheDocument();
    expect(ipc.listAgentSessions).not.toHaveBeenCalled();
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
