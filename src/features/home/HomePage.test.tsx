import { beforeEach, describe, expect, it, vi } from "vitest";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { makeHome, makeNeedsYou } from "@/test/fixtures";
import { ipc, resetIpc } from "@/test/ipc-mock";
import { renderApp } from "@/test/render";
import { formatClock, formatWait } from "./format";

vi.mock("@/lib/ipc", () => import("@/test/ipc-mock"));

const minutesAgo = (m: number) => new Date(Date.now() - m * 60_000).toISOString();
const inMinutes = (m: number) => new Date(Date.now() + m * 60_000).toISOString();

function section(name: string) {
  return screen.getByRole("region", { name });
}

describe("Home", () => {
  beforeEach(resetIpc);

  it("says to add a workspace folder first when there's none", async () => {
    ipc.homeSummary.mockResolvedValue(
      makeHome({ setup: { workspaces: 0, projects: 0, projectsWithErrors: 0, tools: 0, runs: 0 } }),
    );
    renderApp("/");
    expect(await screen.findByText("Add a workspace folder first")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Open Settings" })).toHaveAttribute(
      "href",
      "/settings",
    );
    expect(screen.queryByRole("region", { name: "Needs you" })).not.toBeInTheDocument();
  });

  it("says no tools were found when the folders hold no manifests", async () => {
    ipc.homeSummary.mockResolvedValue(
      makeHome({ setup: { workspaces: 1, projects: 0, projectsWithErrors: 0, tools: 0, runs: 0 } }),
    );
    renderApp("/");
    expect(await screen.findByText("No tools found yet")).toBeInTheDocument();
  });

  it("says when nothing needs the user and nothing has run", async () => {
    ipc.homeSummary.mockResolvedValue(
      makeHome({ setup: { workspaces: 1, projects: 1, projectsWithErrors: 0, tools: 3, runs: 0 } }),
    );
    renderApp("/");
    expect(await screen.findByText(/Nothing needs you/)).toBeInTheDocument();
    expect(section("Running and queued")).toHaveTextContent("Nothing has run yet");
    expect(section("Coming up today")).toHaveTextContent("Nothing else is scheduled today");
    expect(section("Claude accounts")).toHaveTextContent("No agent runs in the last 7 days");
  });

  it("lists what waits, for what and how long, each opening the page where it's answered", async () => {
    ipc.homeSummary.mockResolvedValue(
      makeHome({
        needsYou: [
          makeNeedsYou({ since: minutesAgo(125) }),
          makeNeedsYou({
            key: "orchestration:o1:0",
            kind: "question",
            title: "conductor asks: Is this in scope?",
            detail: "Waits for an answer · round 2",
            ticket: "DE-77",
            since: minutesAgo(30),
            link: "/pipelines/orchestrations/o1",
          }),
          makeNeedsYou({
            key: "run:r1",
            kind: "failed",
            title: "Pickup failed",
            detail: "Scheduled · ACME · exit code 1",
            ticket: null,
            since: minutesAgo(3 * 24 * 60 + 60),
            link: "/runs/r1",
            scheduled: true,
          }),
          makeNeedsYou({
            key: "refusals:r2",
            kind: "refusals",
            title: "Security Auditor was refused 2 calls",
            detail: "ACME",
            ticket: null,
            since: minutesAgo(5),
            link: "/runs/r2?tab=refused",
          }),
        ],
      }),
    );
    renderApp("/");

    const needs = await screen.findByRole("region", { name: "Needs you" });
    const rows = within(needs).getAllByRole("listitem");
    expect(rows).toHaveLength(4);

    const gate = within(needs).getByRole("listitem", {
      name: "Bug to draft PR waits for Continue",
    });
    expect(gate).toHaveTextContent("DE-3215");
    expect(gate).toHaveTextContent("Step publish");
    expect(gate).toHaveTextContent("waiting 2h 5m");
    expect(within(gate).getByRole("link", { name: "Review" })).toHaveAttribute(
      "href",
      "/pipelines/runs/p1",
    );
    // Home never continues a gate itself.
    expect(within(gate).queryByRole("button", { name: /Continue/ })).not.toBeInTheDocument();

    const question = rows[1];
    expect(within(question).getByRole("link", { name: "Answer" })).toHaveAttribute(
      "href",
      "/pipelines/orchestrations/o1",
    );
    expect(question).toHaveTextContent("round 2");

    expect(rows[2]).toHaveTextContent("Scheduled · ACME · exit code 1");
    expect(rows[2]).toHaveTextContent("waiting 3d 1h");
    expect(within(rows[2]).getByRole("link", { name: "Open run" })).toHaveAttribute(
      "href",
      "/runs/r1",
    );
    expect(within(rows[3]).getByRole("link", { name: "Review" })).toHaveAttribute(
      "href",
      "/runs/r2?tab=refused",
    );
  });

  it("resumes a paused account from its row", async () => {
    const user = userEvent.setup();
    const until = inMinutes(40);
    ipc.homeSummary.mockResolvedValue(
      makeHome({
        needsYou: [
          makeNeedsYou({
            key: "paused:work",
            kind: "paused",
            title: "The work account is paused",
            detail: "It hit its rate limit; its queued runs wait.",
            ticket: null,
            since: null,
            until,
            link: "/runs",
            action: { kind: "resumeAccount", account: "work" },
          }),
        ],
      }),
    );
    renderApp("/");

    const row = await screen.findByRole("listitem", { name: "The work account is paused" });
    expect(row).toHaveTextContent(`until ${formatClock(until)}`);
    ipc.homeSummary.mockResolvedValue(makeHome());
    await user.click(within(row).getByRole("button", { name: "Resume now" }));
    expect(ipc.resumeAccount).toHaveBeenCalledWith("work");
    await waitFor(() =>
      expect(screen.queryByRole("listitem", { name: "The work account is paused" })).toBeNull(),
    );
  });

  it("warns before an account's token expires, and opens Claude accounts", async () => {
    ipc.homeSummary.mockResolvedValue(
      makeHome({
        needsYou: [
          makeNeedsYou({
            key: "token:work",
            kind: "tokenExpiry",
            title: "The work account's Claude token expires on 2026-11-20",
            detail: "Run `claude setup-token` in your terminal and replace the token.",
            ticket: null,
            since: null,
            until: "2026-11-20T00:00:00.000Z",
            link: "/settings/claude-accounts",
            action: null,
          }),
        ],
      }),
    );
    renderApp("/");

    const row = await screen.findByRole("listitem", {
      name: "The work account's Claude token expires on 2026-11-20",
    });
    expect(row).toHaveTextContent("Token");
    // The date is in the title; no "until" clock time beside it.
    expect(row).not.toHaveTextContent("until");
    expect(within(row).getByRole("link", { name: "Claude accounts" })).toHaveAttribute(
      "href",
      "/settings/claude-accounts",
    );
  });

  it("shows runs going and waiting beside the Claude accounts", async () => {
    ipc.homeSummary.mockResolvedValue(
      makeHome({
        running: 1,
        queued: 3,
        active: [
          {
            runId: "a",
            toolName: "Bug triage",
            status: "running",
            ticket: "DE-10",
            client: "ACME",
            account: "work",
            createdAt: minutesAgo(3),
            startedAt: minutesAgo(3),
            reason: null,
          },
          {
            runId: "b",
            toolName: "Code review",
            status: "queued",
            ticket: null,
            client: null,
            account: "work",
            createdAt: minutesAgo(1),
            startedAt: null,
            reason: "Waiting: 1 run is on the work account, the most at once (Settings).",
          },
        ],
        accounts: [
          {
            name: "home",
            running: 0,
            queued: 0,
            pausedUntil: inMinutes(30),
            devspace: false,
            model: null,
            effort: null,
            expiresOn: null,
          },
          {
            name: "work",
            running: 1,
            queued: 3,
            pausedUntil: null,
            devspace: true,
            model: "Opus (latest)",
            effort: "high",
            expiresOn: "2027-11-06",
          },
          {
            name: "default",
            running: 1,
            queued: 0,
            pausedUntil: null,
            devspace: false,
            model: null,
            effort: null,
            expiresOn: null,
          },
        ],
        perAccountLimit: 1,
      }),
    );
    renderApp("/");

    const running = await screen.findByRole("region", { name: "1 running · 3 queued" });
    expect(within(running).getByRole("link", { name: "Bug triage" })).toHaveAttribute(
      "href",
      "/runs/a",
    );
    expect(running).toHaveTextContent("DE-10");
    expect(running).toHaveTextContent("3m 0s");
    expect(running).toHaveTextContent("1 run is on the work account");
    expect(running).toHaveTextContent("and 2 more on the Runs page");

    const accounts = section("Claude accounts");
    expect(within(accounts).getByRole("listitem", { name: "work" })).toHaveTextContent(
      "1 of 1 going · 3 queued",
    );
    expect(within(accounts).getByRole("listitem", { name: "work" })).toHaveTextContent(
      "Opus (latest) · high",
    );
    // Runs with no account: Claude Code's own login, not a third account.
    expect(within(accounts).getByRole("listitem", { name: "default" })).toHaveTextContent(
      "Claude Code's own login",
    );
    expect(within(accounts).getByRole("listitem", { name: "home" })).toHaveTextContent(
      "Paused until",
    );
    // Not one of DevSpace's: no defaults to show.
    expect(within(accounts).getByRole("listitem", { name: "home" })).not.toHaveTextContent(
      "default model",
    );
    expect(accounts).toHaveTextContent("isn't estimated yet");
  });

  it("lists what's scheduled for later today", async () => {
    const at = inMinutes(90);
    ipc.homeSummary.mockResolvedValue(
      makeHome({
        comingUp: [
          {
            scheduleId: "s1",
            projectId: "agents",
            toolId: "bug-triage",
            toolName: "Bug triage",
            name: "Morning triage",
            client: "FP_BAU",
            at,
            everyMinutes: null,
          },
          {
            scheduleId: "s2",
            projectId: "workflows",
            toolId: "sync",
            toolName: "Sync",
            name: null,
            client: null,
            at: null,
            everyMinutes: 15,
          },
        ],
      }),
    );
    renderApp("/");

    const coming = await screen.findByRole("region", { name: "Coming up today" });
    const rows = within(coming).getAllByRole("listitem");
    expect(rows[0]).toHaveTextContent(`${formatClock(at)}Bug triageMorning triageFP_BAU`);
    expect(rows[1]).toHaveTextContent("Every 15mSync");
  });

  it("sums up the week, each tile opening Runs or Spend", async () => {
    ipc.homeSummary.mockResolvedValue(
      makeHome({
        week: {
          since: "2026-11-02T00:00:00.000Z",
          runs: 12,
          succeeded: 8,
          failed: 2,
          successShare: 0.8,
          spendUsd: 12.5,
          sessions: 6,
          tickets: ["DE-1", "DE-2"],
        },
      }),
    );
    renderApp("/");

    const week = await screen.findByRole("region", { name: "This week" });
    expect(within(week).getByRole("link", { name: /^Runs: 12/ })).toHaveAttribute("href", "/runs");
    expect(within(week).getByRole("link", { name: /^Succeeded: 80%, 8 of 10/ })).toHaveAttribute(
      "href",
      "/runs?status=succeeded",
    );
    expect(within(week).getByRole("link", { name: /^Agent spend: \$12\.50/ })).toHaveAttribute(
      "href",
      "/runs?view=spend&period=4w",
    );
    expect(within(week).getByRole("link", { name: "Tickets: 2, DE-1 and 1 more" })).toHaveAttribute(
      "href",
      "/runs",
    );
  });
});

describe("formatWait", () => {
  it("says how long something has waited", () => {
    expect(formatWait(20_000)).toBe("under a minute");
    expect(formatWait(12 * 60_000)).toBe("12m");
    expect(formatWait(60 * 60_000)).toBe("1h");
    expect(formatWait(185 * 60_000)).toBe("3h 5m");
    expect(formatWait((2 * 24 + 4) * 60 * 60_000)).toBe("2d 4h");
  });
});
