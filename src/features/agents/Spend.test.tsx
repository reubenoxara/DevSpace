import { beforeEach, describe, expect, it, vi } from "vitest";
import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { makeAgentSession, makeManifest, makeProject, makeSessionView } from "@/test/fixtures";
import { ipc, resetIpc } from "@/test/ipc-mock";
import { renderApp } from "@/test/render";
import type { SessionRow } from "./queries";
import { byWeek, groupBy, niceMax, refusedByTool, weekStart } from "./spending";

vi.mock("@/lib/ipc", () => import("@/test/ipc-mock"));

const DAY = 86_400_000;
const ago = (days: number) => new Date(Date.now() - days * DAY).toISOString();

const pickup = () => makeProject({ manifest: makeManifest({ agentLogs: "logs/*.jsonl" }) });
const review = () =>
  makeProject({
    manifest: makeManifest({ id: "code-review", name: "Code review", agentLogs: "logs/*.jsonl" }),
  });

describe("Spend", () => {
  beforeEach(() => {
    resetIpc();
    ipc.listProjects.mockResolvedValue([pickup(), review()]);
    ipc.listAgentSessions.mockImplementation(async (projectId) =>
      projectId === "code-review"
        ? [
            makeAgentSession({
              id: "r1",
              ticket: "DE-3215",
              repo: "acme/web",
              costUsd: 3,
              startedAt: ago(1),
              refusals: 2,
              refusedTools: ["Bash", "Bash"],
            }),
            makeAgentSession({
              id: "r2",
              ticket: "DE-3215",
              repo: "acme/web",
              costUsd: 1.5,
              startedAt: ago(100),
              refusedTools: [],
            }),
          ]
        : [
            makeAgentSession({
              id: "p1",
              costUsd: 2,
              startedAt: ago(2),
              refusals: 1,
              refusedTools: ["Read"],
            }),
            makeAgentSession({ id: "p2", costUsd: null, finished: false, startedAt: ago(3) }),
          ],
    );
  });

  it("adds up every session's cost, with tiles, a weekly chart and tables", async () => {
    renderApp("/runs?view=spend");

    expect(await screen.findByRole("group", { name: "Spent" })).toHaveTextContent("$6.50");
    expect(screen.getByRole("tab", { name: "Spend" })).toHaveAttribute("aria-selected", "true");
    expect(screen.getByRole("group", { name: "Sessions" })).toHaveTextContent(
      "1 without a cost yet",
    );
    // Three sessions reported a cost: $6.50 / 3.
    expect(screen.getByRole("group", { name: "Per session" })).toHaveTextContent("$2.17");

    const byProject = screen.getByRole("region", { name: "By project" });
    const rows = within(byProject).getAllByRole("row").slice(1);
    expect(rows.map((r) => r.textContent)).toEqual(["Code review2$4.50", "Jira pickup2$2.00"]);

    const byTicket = screen.getByRole("region", { name: "By ticket" });
    expect(within(byTicket).getByRole("link", { name: "DE-3215" })).toHaveAttribute(
      "href",
      "/runs?view=sessions&ticket=DE-3215",
    );

    const refused = screen.getByRole("region", { name: "Refused tool calls" });
    expect(
      within(refused)
        .getAllByRole("row")
        .slice(1)
        .map((r) => r.textContent),
    ).toEqual(["Bash21", "Read11"]);

    expect(screen.getByRole("list", { name: "Spend per week" })).toBeInTheDocument();
  });

  it("narrows to a period and a project", async () => {
    const user = userEvent.setup();
    renderApp("/runs?view=spend");
    const spent = await screen.findByRole("group", { name: "Spent" });

    await user.click(screen.getByRole("radio", { name: "4 weeks" }));
    // The 100-day-old review drops out.
    expect(spent).toHaveTextContent("$5.00");
    const chart = screen.getByRole("list", { name: "Spend per week" });
    expect(within(chart).getAllByRole("listitem")).toHaveLength(4);

    const byProject = screen.getByRole("region", { name: "By project" });
    await user.click(within(byProject).getByRole("button", { name: "Code review" }));
    expect(screen.getByRole("group", { name: "Spent" })).toHaveTextContent("$3.00");
    expect(screen.queryByRole("region", { name: "By project" })).not.toBeInTheDocument();
  });

  it("shows each agent's share of a session's cost in the inspector", async () => {
    const view = makeSessionView();
    view.agents[0].costUsd = 1.2;
    ipc.agentSession.mockResolvedValue(view);
    renderApp("/runs/sessions/jira-pickup/logs/x.jsonl");

    const inspector = await screen.findByRole("complementary", { name: "Inspector" });
    expect(inspector).toHaveTextContent("Cost~$1.20");
  });
});

describe("spend sums", () => {
  const row = (
    projectId: string,
    overrides: Parameters<typeof makeAgentSession>[0],
  ): SessionRow => ({
    projectId,
    session: makeAgentSession(overrides),
  });

  it("starts weeks on Monday", () => {
    // Thursday 5 November 2026.
    const monday = new Date(2026, 10, 2).getTime();
    expect(weekStart(new Date(2026, 10, 5, 15).getTime())).toBe(monday);
    expect(weekStart(monday)).toBe(monday);
  });

  it("puts each session in its week, with empty weeks as zero", () => {
    const now = new Date(2026, 10, 5, 12).getTime();
    const weeks = byWeek(
      [
        row("a", { startedAt: new Date(2026, 10, 4).toISOString(), costUsd: 2 }),
        row("a", { startedAt: new Date(2026, 9, 21).toISOString(), costUsd: 1 }),
      ],
      null,
      now,
    );
    expect(weeks.map((w) => w.cost)).toEqual([1, 0, 2]);
    expect(byWeek([], 4, now)).toHaveLength(4);
  });

  it("groups by a key, most expensive first, leaving out rows without one", () => {
    const groups = groupBy(
      [
        row("a", { ticket: "X-1", costUsd: 1 }),
        row("a", { ticket: "X-2", costUsd: 3 }),
        row("a", { ticket: "X-1", costUsd: 1 }),
        row("a", { ticket: null, costUsd: 9 }),
      ],
      (r) => r.session.ticket,
    );
    expect(groups.map((g) => [g.key, g.cost, g.sessions])).toEqual([
      ["X-2", 3, 1],
      ["X-1", 2, 2],
    ]);
  });

  it("counts refusals by tool and the sessions they happened in", () => {
    expect(
      refusedByTool([
        row("a", { refusedTools: ["Bash", "Bash", "Read"] }),
        row("a", { refusedTools: ["Bash"] }),
      ]),
    ).toEqual([
      { tool: "Bash", count: 3, sessions: 2 },
      { tool: "Read", count: 1, sessions: 1 },
    ]);
  });

  it("rounds the chart's top up", () => {
    expect([niceMax(0), niceMax(7.3), niceMax(14), niceMax(120)]).toEqual([1, 10, 20, 200]);
  });
});
