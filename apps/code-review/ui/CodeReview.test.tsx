import { beforeEach, describe, expect, it, vi } from "vitest";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { emitChatEvent, ipc, resetIpc } from "@/test/ipc-mock";
import { renderApp } from "@/test/render";
import {
  DIFF,
  draftResult,
  mockCodeReview,
  NAME,
  PULL,
  REPORT,
  RESULT_PATH,
  reviewRun,
  SHA,
  STATE,
  waiting,
  waitingPull,
  waitingRepo,
} from "./testing";
import { makeRun } from "@/test/fixtures";
import { parseReport } from "./report";

vi.mock("@/lib/ipc", () => import("@/test/ipc-mock"));

const REPORT_PAGE = `/apps/code-review/r/${NAME}`;
const ids = parseReport(REPORT);
const [first, second] = ids.comments;

describe("the code review App's Reviews page", () => {
  beforeEach(resetIpc);

  it("starts a review of the agent's tool with the client, target and notes", async () => {
    const user = userEvent.setup();
    mockCodeReview({
      appFiles: { [`discussed/${NAME}.md`]: { text: "Agreed.\n", version: "d1" } },
    });
    ipc.lastInputs.mockResolvedValue({ params: { client: "Chill_Backend" }, env: {} });
    ipc.startRun.mockResolvedValue(makeRun({ status: "queued" }));
    renderApp("/apps/code-review");

    expect(
      await screen.findByRole("heading", { level: 1, name: "Code review" }),
    ).toBeInTheDocument();
    const breadcrumb = screen.getByRole("navigation", { name: "Breadcrumb" });
    expect(breadcrumb).toHaveTextContent("DevSpace/Apps/Code review");

    const start = await screen.findByRole("region", { name: "Start a review" });
    expect(within(start).getByRole("combobox", { name: "Client" })).toHaveTextContent(
      "Chill › Chill_Backend",
    );
    await user.type(within(start).getByRole("textbox", { name: "Ticket or PR" }), "abc-1 pr7");
    await user.click(within(start).getByRole("checkbox"));
    // The reports list has loaded, so the notes for this PR are found.
    await screen.findByRole("table", { name: "acme/site" });
    await user.click(within(start).getByRole("button", { name: "Review" }));

    await waitFor(() =>
      expect(ipc.startRun).toHaveBeenCalledWith(
        "agents",
        "code-review",
        {
          params: {
            client: "Chill_Backend",
            target: "abc-1 pr7",
            in_notes: `/apps/code-review/out/discussed/${NAME}.md`,
          },
          env: { FULL: true },
        },
        false,
      ),
    );
    expect(await screen.findByText("Review started")).toBeInTheDocument();
  });

  it("asks for a client and a target before starting", async () => {
    const user = userEvent.setup();
    mockCodeReview();
    renderApp("/apps/code-review");
    const start = await screen.findByRole("region", { name: "Start a review" });
    await user.click(within(start).getByRole("button", { name: "Review" }));
    expect(within(start).getByText("Choose a client.")).toBeInTheDocument();
    expect(within(start).getByText("Name a ticket, a PR or both.")).toBeInTheDocument();
    expect(ipc.startRun).not.toHaveBeenCalled();
  });

  it("groups reports by repository, with their verdict, round and decisions", async () => {
    mockCodeReview({
      outputs: {
        [`reports/${NAME}.md`]: REPORT,
        [`reports/${NAME}.round1.md`]: REPORT,
        [`pulls/${NAME}.json`]: JSON.stringify(PULL),
        [`pulls/${NAME}.sha`]: SHA,
        "reports/acme__web-NOTICKET-9-pr9.md":
          "status: done\nverdict: approve\n\n**Verdict:** approve\n",
        "reports/acme__web-NOTICKET-9-pr9.before-revise.md": "old",
      },
      appFiles: {
        [STATE]: {
          text: JSON.stringify({ comments: { [first.id]: { status: "approved" } } }),
          version: "s1",
        },
      },
    });
    renderApp("/apps/code-review");

    const site = await screen.findByRole("table", { name: "acme/site" });
    const row = within(site).getAllByRole("row")[1];
    expect(row).toHaveTextContent("ABC-1");
    await waitFor(() => expect(row).toHaveTextContent("#7 Make it better"));
    expect(row).toHaveTextContent("request-changes");
    expect(row).toHaveTextContent("Round 2");
    await waitFor(() => expect(row).toHaveTextContent("1 approved · 1 pending"));

    const web = screen.getByRole("table", { name: "acme/web" });
    const other = within(web).getAllByRole("row");
    expect(other).toHaveLength(2);
    expect(other[1]).toHaveTextContent("PR #9");
    await waitFor(() => expect(other[1]).toHaveTextContent("approve"));
    expect(other[1]).toHaveTextContent("Round 1");
  });

  it("shows the agent's runs that are going", async () => {
    mockCodeReview({
      runs: {
        "code-review": [reviewRun({ id: "going-1", status: "running", endedAt: null })],
      },
    });
    renderApp("/apps/code-review");
    const going = await screen.findByRole("region", { name: "Running and queued" });
    expect(await within(going).findByText(/ABC-1 pr7 · Chill_Backend/)).toBeInTheDocument();
    expect(within(going).getByRole("link", { name: "Open run" })).toHaveAttribute(
      "href",
      "/runs/going-1",
    );
  });
});

describe("waiting on your review", () => {
  beforeEach(resetIpc);

  const region = () => screen.findByRole("region", { name: "Waiting on your review" });

  it("lists each repo's PRs with why they wait, and when it was checked", async () => {
    mockCodeReview({ outputs: {} });
    ipc.waitingPullRequests.mockResolvedValue(
      waiting([
        waitingRepo({
          pulls: [
            waitingPull({ number: 8, title: "Fix the footer", ticketKey: "ABC-2" }),
            waitingPull({
              number: 9,
              title: "Tidy up",
              author: "sam",
              ticketKey: null,
              isDraft: true,
              reasons: ["review", "assigned"],
            }),
          ],
        }),
      ]),
    );
    renderApp("/apps/code-review");

    const box = await region();
    expect(ipc.waitingPullRequests).toHaveBeenCalledWith(false);
    const group = await within(box).findByRole("group", { name: "acme/site" });
    expect(group).toHaveTextContent("Acme › Acme_Site");
    expect(within(box).getByText(/^Checked 3m ago$/)).toBeInTheDocument();

    const footer = within(group).getByRole("row", { name: /#8 Fix the footer/ });
    expect(footer).toHaveTextContent("Review requested");
    expect(footer).not.toHaveTextContent("Assigned");
    expect(footer).toHaveTextContent("ABC-2");
    expect(footer).toHaveTextContent("bob");
    expect(footer).toHaveTextContent("2h ago");

    const tidy = within(group).getByRole("row", { name: /#9 Tidy up/ });
    expect(tidy).toHaveTextContent("Review requested");
    expect(tidy).toHaveTextContent("Assigned");
    expect(tidy).toHaveTextContent("Draft");
    expect(tidy).toHaveTextContent("None found");

    const user = userEvent.setup();
    await user.click(within(footer).getByRole("button", { name: "Fix the footer" }));
    expect(ipc.openUrl).toHaveBeenCalledWith("https://github.com/acme/site/pull/7");
  });

  it("starts a review of a PR with no report on its repo, by key and PR", async () => {
    const user = userEvent.setup();
    mockCodeReview({ outputs: {} });
    ipc.waitingPullRequests.mockResolvedValue(
      waiting([waitingRepo({ pulls: [waitingPull({ number: 8, ticketKey: "ABC-2" })] })]),
    );
    ipc.startRun.mockResolvedValue(reviewRun({ status: "queued" }, "ABC-2 pr8"));
    renderApp("/apps/code-review");

    const row = await within(await region()).findByRole("row", { name: /#8/ });
    await user.click(within(row).getByRole("button", { name: "Review" }));
    await waitFor(() =>
      expect(ipc.startRun).toHaveBeenCalledWith(
        "agents",
        "code-review",
        { params: { client: "Acme_Site", target: "ABC-2 pr8" }, env: { FULL: false } },
        false,
      ),
    );
  });

  it("opens the report of a PR already reviewed, and offers Re-review after new commits", async () => {
    const user = userEvent.setup();
    mockCodeReview();
    ipc.waitingPullRequests.mockResolvedValue(
      waiting([
        waitingRepo({
          pulls: [
            waitingPull({ number: 7, ticketKey: "ABC-1", headSha: "fedcba9876543210" }),
            waitingPull({ number: 9, title: "Old one", ticketKey: null }),
          ],
        }),
      ]),
    );
    ipc.startRun.mockResolvedValue(reviewRun({ status: "queued" }));
    renderApp("/apps/code-review");

    const box = await region();
    const row = await within(box).findByRole("row", { name: /#7 Make it better/ });
    expect(await within(row).findByText("New commits")).toBeInTheDocument();
    expect(within(row).getByRole("link", { name: "Open report" })).toHaveAttribute(
      "href",
      `/apps/code-review/r/${NAME}`,
    );
    expect(within(row).queryByRole("button", { name: "Review" })).not.toBeInTheDocument();
    // No report for #9 yet.
    const other = within(box).getByRole("row", { name: /#9 Old one/ });
    expect(within(other).getByRole("button", { name: "Review" })).toBeInTheDocument();

    await user.click(within(row).getByRole("button", { name: "Re-review" }));
    await waitFor(() =>
      expect(ipc.startRun).toHaveBeenCalledWith(
        "agents",
        "code-review",
        { params: { client: "Acme_Site", target: "ABC-1 pr7" }, env: { FULL: false } },
        false,
      ),
    );
  });

  it("shows no Re-review when the report saw the PR's head", async () => {
    mockCodeReview();
    ipc.waitingPullRequests.mockResolvedValue(
      waiting([waitingRepo({ pulls: [waitingPull({ number: 7, headSha: SHA })] })]),
    );
    renderApp("/apps/code-review");
    const row = await within(await region()).findByRole("row", { name: /#7/ });
    expect(await within(row).findByRole("link", { name: "Open report" })).toBeInTheDocument();
    expect(within(row).queryByText("New commits")).not.toBeInTheDocument();
    expect(within(row).queryByRole("button", { name: "Re-review" })).not.toBeInTheDocument();
  });

  it("shows the run of a PR whose review is going instead of its buttons", async () => {
    mockCodeReview({
      outputs: {},
      runs: {
        "code-review": [
          reviewRun(
            { id: "going-8", status: "running", endedAt: null, client: "Acme_Site" },
            "ABC-2 pr8",
          ),
        ],
      },
    });
    ipc.waitingPullRequests.mockResolvedValue(
      waiting([waitingRepo({ pulls: [waitingPull({ number: 8, ticketKey: "ABC-2" })] })]),
    );
    renderApp("/apps/code-review");

    const row = await within(await region()).findByRole("row", { name: /#8/ });
    expect(await within(row).findByRole("link", { name: "Open run" })).toHaveAttribute(
      "href",
      "/runs/going-8",
    );
    expect(within(row).queryByRole("button", { name: "Review" })).not.toBeInTheDocument();
  });

  it("shows a repo that couldn't be read beside the ones that could", async () => {
    mockCodeReview({ outputs: {} });
    ipc.waitingPullRequests.mockResolvedValue(
      waiting([
        waitingRepo({
          repo: "Chill_Backend",
          client: "Chill",
          slug: "chill/backend",
          error: "gh: Could not resolve to a Repository",
        }),
        waitingRepo({ pulls: [waitingPull({ number: 8 })] }),
      ]),
    );
    renderApp("/apps/code-review");

    const box = await region();
    const broken = await within(box).findByRole("group", { name: "chill/backend" });
    expect(broken).toHaveTextContent("Chill › Chill_Backend");
    expect(broken).toHaveTextContent("gh: Could not resolve to a Repository");
    expect(within(broken).queryByRole("table")).not.toBeInTheDocument();
    expect(within(box).getByRole("table", { name: "Waiting in acme/site" })).toBeInTheDocument();
    expect(within(box).queryByText("Nothing waiting on your review.")).not.toBeInTheDocument();
  });

  it("refreshes from GitHub", async () => {
    const user = userEvent.setup();
    mockCodeReview({ outputs: {} });
    ipc.waitingPullRequests.mockImplementation(async (refresh) =>
      waiting([
        waitingRepo({
          pulls: refresh ? [waitingPull({ number: 12, title: "Fresh one" })] : [],
        }),
      ]),
    );
    renderApp("/apps/code-review");

    const box = await region();
    expect(await within(box).findByText("Nothing waiting on your review.")).toBeInTheDocument();
    await user.click(within(box).getByRole("button", { name: "Refresh" }));
    expect(ipc.waitingPullRequests).toHaveBeenLastCalledWith(true);
    expect(await within(box).findByRole("row", { name: /#12 Fresh one/ })).toBeInTheDocument();
  });

  it("says where to set up repos when there are none", async () => {
    mockCodeReview({ outputs: {} });
    renderApp("/apps/code-review");
    const box = await region();
    expect(
      await within(box).findByText(/No client repos with a GitHub remote: set REPO_DIR in/),
    ).toBeInTheDocument();
    expect(within(box).getByRole("link", { name: "Settings › Clients" })).toHaveAttribute(
      "href",
      "/settings/clients",
    );
  });
});

describe("filtering reviews", () => {
  beforeEach(resetIpc);

  const SAM = "chill__backend-XY-3-pr3";
  const setUp = () => {
    mockCodeReview({
      outputs: {
        [`reports/${NAME}.md`]: REPORT,
        [`pulls/${NAME}.json`]: JSON.stringify(PULL),
        [`reports/${SAM}.md`]: "status: done\nverdict: approve\n\n**Verdict:** approve\n",
        [`pulls/${SAM}.json`]: JSON.stringify({ ...PULL, number: 3, author: { login: "sam" } }),
      },
    });
    ipc.waitingPullRequests.mockResolvedValue(
      waiting([
        waitingRepo({
          pulls: [
            waitingPull({ number: 8, title: "Fix the footer", ticketKey: "ABC-2" }),
            waitingPull({ number: 9, title: "Tidy up", author: "sam", ticketKey: null }),
          ],
        }),
        waitingRepo({
          repo: "Chill_Backend",
          client: "Chill",
          slug: "chill/backend",
          pulls: [waitingPull({ number: 4, title: "Faster quotes", ticketKey: "XY-4" })],
        }),
      ]),
    );
  };
  const pick = async (user: ReturnType<typeof userEvent.setup>, name: string, option: string) => {
    const filters = await screen.findByRole("group", { name: "Filter reviews" });
    await user.click(within(filters).getByRole("combobox", { name }));
    await user.click(await screen.findByRole("option", { name: option }));
  };
  const rows = (name: RegExp) => screen.queryAllByRole("row", { name });

  it("narrows the waiting PRs and the reports to one requester", async () => {
    const user = userEvent.setup();
    setUp();
    renderApp("/apps/code-review");
    await screen.findByRole("row", { name: /#8 Fix the footer/ });
    await screen.findByRole("table", { name: "chill/backend" });

    await pick(user, "Requester", "sam");

    expect(screen.getByRole("row", { name: /#9 Tidy up/ })).toBeInTheDocument();
    expect(rows(/#8 Fix the footer/)).toHaveLength(0);
    expect(rows(/#4 Faster quotes/)).toHaveLength(0);
    expect(screen.queryByRole("group", { name: "chill/backend" })).not.toBeInTheDocument();
    // Reports: sam's only, counted against them all.
    expect(screen.getByRole("table", { name: "chill/backend" })).toBeInTheDocument();
    expect(screen.queryByRole("table", { name: "acme/site" })).not.toBeInTheDocument();
    expect(screen.getByRole("region", { name: "Reports" })).toHaveTextContent("1 of 2");

    const filters = screen.getByRole("group", { name: "Filter reviews" });
    await user.click(within(filters).getByRole("button", { name: "Clear" }));
    expect(await screen.findByRole("row", { name: /#8 Fix the footer/ })).toBeInTheDocument();
    expect(screen.getByRole("table", { name: "acme/site" })).toBeInTheDocument();
  });

  it("narrows both to one client, and with a requester to what has both", async () => {
    const user = userEvent.setup();
    setUp();
    renderApp("/apps/code-review");
    await screen.findByRole("row", { name: /#8 Fix the footer/ });

    await pick(user, "Client", "Chill › Chill_Backend");

    expect(screen.getByRole("row", { name: /#4 Faster quotes/ })).toBeInTheDocument();
    expect(rows(/#8 Fix the footer/)).toHaveLength(0);
    expect(screen.getByRole("table", { name: "chill/backend" })).toBeInTheDocument();
    expect(screen.queryByRole("table", { name: "acme/site" })).not.toBeInTheDocument();

    // sam has nothing waiting in Chill_Backend, but a report there.
    await pick(user, "Requester", "sam");
    expect(
      screen.getByText("Nothing waiting on your review matches the filter."),
    ).toBeInTheDocument();
    expect(screen.getByRole("table", { name: "chill/backend" })).toBeInTheDocument();

    await pick(user, "Requester", "bob");
    expect(screen.getByRole("row", { name: /#4 Faster quotes/ })).toBeInTheDocument();
    expect(screen.getByText("No reports match the filter.")).toBeInTheDocument();
  });

  it("reads the filter from the URL", async () => {
    setUp();
    renderApp("/apps/code-review?requester=SAM&client=Acme_Site");

    expect(await screen.findByRole("row", { name: /#9 Tidy up/ })).toBeInTheDocument();
    expect(rows(/#8 Fix the footer/)).toHaveLength(0);
    const filters = screen.getByRole("group", { name: "Filter reviews" });
    expect(within(filters).getByRole("combobox", { name: "Requester" })).toHaveTextContent("sam");
    expect(within(filters).getByRole("combobox", { name: "Client" })).toHaveTextContent(
      "Acme › Acme_Site",
    );
  });
});

describe("a report", () => {
  beforeEach(resetIpc);

  it("shows the report beside its diff with the comments on their lines", async () => {
    const user = userEvent.setup();
    mockCodeReview();
    renderApp(REPORT_PAGE);
    expect(
      await screen.findByRole("heading", { level: 1, name: /Make it better/ }),
    ).toBeInTheDocument();
    expect(screen.getByText("Reviewed at")).toHaveTextContent("Reviewed at 0123456");
    expect(screen.getByRole("navigation", { name: "Breadcrumb" })).toHaveTextContent(
      "DevSpace/Apps/Code review/ABC-1 · PR #7",
    );

    await user.click(screen.getByRole("tab", { name: /Files/ }));
    const file = screen.getByRole("region", { name: "web/middleware.ts" });
    expect(
      within(file).getByRole("article", { name: "Comment on web/middleware.ts:12" }),
    ).toBeInTheDocument();
    expect(DIFF).toContain("+const D = 5;");
    expect(within(file).getByText("+const D = 5;")).toBeInTheDocument();
  });

  it("copies the path of the round's report", async () => {
    const user = userEvent.setup();
    mockCodeReview({
      outputs: {
        [`reports/${NAME}.md`]: REPORT,
        [`reports/${NAME}.round1.md`]: REPORT,
        [`pulls/${NAME}.json`]: JSON.stringify(PULL),
        [`pulls/${NAME}.diff`]: DIFF,
        [`pulls/${NAME}.sha`]: `${SHA}\n`,
      },
    });
    renderApp(REPORT_PAGE);
    // The path is read with the page, so the click writes it while it's still a click.
    const copied = async () => {
      const button = await screen.findByRole("button", { name: "Copy report path" });
      await waitFor(() => expect(button).toBeEnabled());
      await user.click(button);
      return navigator.clipboard.readText();
    };
    expect(await copied()).toBe(`/agents/code-review/out/reports/${NAME}.md`);

    await user.click(screen.getByRole("combobox", { name: "Round" }));
    await user.click(await screen.findByRole("option", { name: "Round 1" }));
    expect(await copied()).toBe(`/agents/code-review/out/reports/${NAME}.round1.md`);
  });

  it("shows a reply with the whole conversation it answers", async () => {
    const thread = (id: number, reply: number | null, user: string, body: string, at: string) => ({
      id,
      in_reply_to_id: reply,
      user,
      path: "web/middleware.ts",
      line: 12,
      original_line: 12,
      side: "RIGHT",
      diff_hunk: null,
      body,
      created_at: at,
      thread_resolved: false,
      thread_outdated: true,
    });
    const report = REPORT.replace(
      "## Questions for you",
      "`web/middleware.ts:12` reply to 21\nticket says the pill shows on new in gifts - can we keep it?\n\n## Questions for you",
    );
    mockCodeReview({
      outputs: {
        [`reports/${NAME}.md`]: report,
        [`pulls/${NAME}.json`]: JSON.stringify({
          ...PULL,
          viewer: "reuben",
          review_threads: [
            thread(
              21,
              20,
              "aaron",
              "It looks odd with every item having the pill.",
              "2026-11-03T10:00:00Z",
            ),
            thread(20, null, "reuben", "has trading agreed this?", "2026-11-02T10:00:00Z"),
          ],
        }),
        [`pulls/${NAME}.diff`]: DIFF,
        [`pulls/${NAME}.sha`]: `${SHA}\n`,
      },
    });
    renderApp(REPORT_PAGE);

    await screen.findByRole("region", { name: "The conversation" });
    const replies = screen
      .getAllByRole("article", { name: "Comment on web/middleware.ts:12" })
      .find((a) => within(a).queryByText("Reply in an existing thread"));
    expect(replies).toBeDefined();
    const conversation = within(replies!).getByRole("region", { name: "The conversation" });
    const lines = within(conversation).getAllByRole("paragraph");
    expect(lines[0]).toHaveTextContent("You: has trading agreed this?");
    expect(lines[1]).toHaveTextContent("aaron: It looks odd with every item having the pill.");
    expect(conversation).toHaveTextContent("Outdated");
    expect(conversation).not.toHaveTextContent("Resolved");
  });

  it("saves approve and edit to the state file with its version", async () => {
    const user = userEvent.setup();
    mockCodeReview({ appFiles: { [STATE]: { text: "{}", version: "s1" } } });
    ipc.writeAppFile.mockImplementation(async (_p, _a, path) => ({
      version: ipc.writeAppFile.mock.calls.length === 1 ? "s2" : "s3",
      absPath: `/apps/code-review/out/${path}`,
    }));
    renderApp(REPORT_PAGE);

    const comments = await screen.findByRole("region", { name: "Suggested comments" });
    const card = within(comments).getByRole("article", { name: "Comment on web/middleware.ts:12" });
    await user.click(within(card).getByRole("button", { name: "Approve" }));

    await waitFor(() => expect(ipc.writeAppFile).toHaveBeenCalledTimes(1), { timeout: 2000 });
    const [, , path, text, version] = ipc.writeAppFile.mock.calls[0];
    expect(path).toBe(STATE);
    expect(version).toBe("s1");
    expect(JSON.parse(text).comments).toEqual({ [first.id]: { status: "approved" } });
    expect(await screen.findByText("Saved")).toBeInTheDocument();

    const other = within(comments).getByRole("article", { name: "Comment on web/new.ts:2" });
    await user.click(within(other).getByRole("button", { name: "Edit" }));
    const box = within(other).getByRole("textbox", { name: "Comment" });
    await user.clear(box);
    await user.type(box, "name this one, please");
    await user.click(within(other).getByRole("button", { name: "Save" }));

    await waitFor(() => expect(ipc.writeAppFile).toHaveBeenCalledTimes(2), { timeout: 2000 });
    const [, , , text2, version2] = ipc.writeAppFile.mock.calls[1];
    expect(version2).toBe("s2");
    expect(JSON.parse(text2).comments[second.id]).toEqual({
      status: "pending",
      body: "name this one, please",
    });
    expect(within(other).getByText("Edited")).toBeInTheDocument();
  });

  it("revises with the saved answers on the client and target of the last run", async () => {
    const user = userEvent.setup();
    mockCodeReview({ runs: { "code-review": [reviewRun()] } });
    ipc.startRun.mockResolvedValue(reviewRun({ id: "revise-1", status: "queued" }));
    renderApp(REPORT_PAGE);

    const notes = await screen.findByRole("generic", { name: "Discussed notes" });
    expect(within(notes).getByRole("button", { name: "Revise" })).toBeDisabled();

    const question = screen.getByRole("article", { name: "Was the CDN plan dropped?" });
    await user.type(within(question).getByRole("textbox", { name: "Answer" }), "Yes, in May");
    await user.click(within(notes).getByRole("button", { name: "Revise" }));

    await waitFor(() =>
      expect(ipc.startRun).toHaveBeenCalledWith(
        "agents",
        "code-review",
        {
          params: {
            client: "Chill_Backend",
            target: "ABC-1 pr7",
            in_notes: `/apps/code-review/out/discussed/${NAME}.md`,
          },
          env: { REVISE: true },
        },
        false,
      ),
    );
    const notesWrite = ipc.writeAppFile.mock.calls.find(
      ([, , path]) => path === `discussed/${NAME}.md`,
    );
    expect(notesWrite?.[3]).toContain("- Q: Was the CDN plan dropped?\n  A: Yes, in May");
    expect(notesWrite?.[4]).toBeNull();
  });

  it("won't create a draft review that mentions Claude", async () => {
    const user = userEvent.setup();
    mockCodeReview({
      appFiles: {
        [STATE]: {
          text: JSON.stringify({
            comments: { [first.id]: { status: "approved", body: "Claude thinks so" } },
          }),
          version: "s1",
        },
      },
    });
    renderApp(REPORT_PAGE);
    await user.click(await screen.findByRole("button", { name: /Create draft review/ }));

    const dialog = await screen.findByRole("dialog");
    expect(
      within(dialog).getByText(/mentions Claude, Anthropic or AI where the PR doesn.t/),
    ).toBeInTheDocument();
    expect(within(dialog).getByRole("list", { name: "Attribution" })).toHaveTextContent(
      "web/middleware.ts:12: Claude thinks so",
    );
    expect(within(dialog).getByRole("button", { name: "Post draft review" })).toBeDisabled();
  });

  it("writes the draft and runs post-review, confirmed", async () => {
    const user = userEvent.setup();
    mockCodeReview({
      appFiles: {
        [STATE]: {
          text: JSON.stringify({
            comments: { [first.id]: { status: "approved" } },
            summary: "Two small things.",
          }),
          version: "s1",
        },
      },
    });
    ipc.startRun.mockResolvedValue(
      makeRun({ id: "post-1", projectId: "code-review", toolId: "post-review", status: "queued" }),
    );
    renderApp(REPORT_PAGE);
    await user.click(await screen.findByRole("button", { name: /Create draft review/ }));

    const dialog = await screen.findByRole("dialog");
    expect(dialog).toHaveTextContent("Only you can see it until you submit it on GitHub.");
    expect(dialog).toHaveTextContent("web/middleware.ts:12");
    expect(dialog).toHaveTextContent("Two small things.");
    await user.click(within(dialog).getByRole("button", { name: "Post draft review" }));

    await waitFor(() =>
      expect(ipc.startRun).toHaveBeenCalledWith(
        "code-review",
        "post-review",
        { params: { review: `/apps/code-review/out/drafts/${NAME}.json` }, env: {} },
        true,
      ),
    );
    const draft = ipc.writeAppFile.mock.calls.find(([, , path]) => path === `drafts/${NAME}.json`);
    expect(draft?.[4]).toBeNull();
    expect(JSON.parse(draft?.[3] ?? "")).toEqual({
      repo: "acme/site",
      pr: 7,
      commit_id: SHA,
      body: "Two small things.",
      comments: [
        {
          path: "web/middleware.ts",
          line: 12,
          side: "RIGHT",
          body: "this now runs middleware on every image - can we keep the old exclusions?",
        },
      ],
      replies: [],
    });
    expect(await within(dialog).findByRole("link", { name: "Open the run" })).toHaveAttribute(
      "href",
      "/runs/post-1",
    );
  });

  it("submits the draft review as the chosen event with the text written there, confirmed", async () => {
    const user = userEvent.setup();
    mockCodeReview({ appFiles: { [RESULT_PATH]: { text: draftResult(), version: "r1" } } });
    ipc.startRun.mockResolvedValue(
      makeRun({
        id: "submit-1",
        projectId: "code-review",
        toolId: "submit-review",
        status: "running",
        startedAt: new Date().toISOString(),
        endedAt: null,
      }),
    );
    renderApp(REPORT_PAGE);

    expect(await screen.findByText("Draft review on GitHub")).toBeInTheDocument();
    await user.click(screen.getAllByRole("button", { name: "Open it on GitHub" })[0]);
    expect(ipc.openUrl).toHaveBeenCalledWith(
      "https://github.com/acme/site/pull/7#pullrequestreview-99",
    );

    const submit = screen.getByRole("region", { name: "Submit review" });
    const text = within(submit).getByRole("textbox", { name: "Review text" });
    expect(text).toHaveValue("Two small things on the **middleware**.");
    await user.clear(text);
    await user.type(text, "Good to go, **thanks**.");
    await user.click(within(submit).getByRole("tab", { name: "Preview" }));
    expect(within(submit).getByText("thanks").tagName).toBe("STRONG");
    await user.click(within(submit).getByRole("radio", { name: "Approve" }));
    await user.click(within(submit).getByRole("button", { name: "Submit" }));

    const dialog = await screen.findByRole("dialog");
    expect(dialog).toHaveTextContent("Everyone on the PR will see it.");
    expect(dialog).toHaveTextContent("acme/site#7");
    await user.click(within(dialog).getByRole("button", { name: "Submit as Approve" }));

    await waitFor(() =>
      expect(ipc.startRun).toHaveBeenCalledWith(
        "code-review",
        "submit-review",
        {
          params: { result: `/apps/code-review/out/${RESULT_PATH}`, event: "APPROVE" },
          env: {},
        },
        true,
      ),
    );
    const saved = ipc.writeAppFile.mock.calls.find(([, , path]) => path === RESULT_PATH);
    expect(saved?.[4]).toBe("r1");
    expect(JSON.parse(saved?.[3] ?? "")).toEqual({
      ...JSON.parse(draftResult()),
      body: "Good to go, **thanks**.",
    });
    expect(await within(submit).findByRole("link", { name: "Open run" })).toHaveAttribute(
      "href",
      "/runs/submit-1",
    );
  });

  it("shows how a submitted review went, with no Submit", async () => {
    mockCodeReview({
      appFiles: {
        [RESULT_PATH]: {
          text: draftResult({
            submitted: {
              event: "APPROVE",
              at: "2026-11-06T11:00:00Z",
              url: "https://github.com/acme/site/pull/7#pullrequestreview-99",
            },
          }),
          version: "r1",
        },
      },
    });
    renderApp(REPORT_PAGE);
    expect(await screen.findByText(/Submitted as Approve ·/)).toBeInTheDocument();
    expect(screen.queryByRole("region", { name: "Submit review" })).not.toBeInTheDocument();
    expect(screen.queryByText("Draft review on GitHub")).not.toBeInTheDocument();
  });

  it("won't submit review text that mentions Claude until it's edited out", async () => {
    const user = userEvent.setup();
    mockCodeReview({
      appFiles: {
        [RESULT_PATH]: {
          text: draftResult({ body: "Looks fine.\n\nGenerated with Claude Code" }),
          version: "r1",
        },
      },
    });
    renderApp(REPORT_PAGE);
    const submit = await screen.findByRole("region", { name: "Submit review" });
    expect(within(submit).getByRole("list", { name: "Attribution" })).toHaveTextContent(
      "Generated with Claude Code",
    );
    expect(within(submit).getByRole("list", { name: "Attribution" })).not.toHaveTextContent(
      "Looks fine.",
    );
    expect(within(submit).getByRole("button", { name: "Submit" })).toBeDisabled();

    const text = within(submit).getByRole("textbox", { name: "Review text" });
    await user.clear(text);
    await user.type(text, "Looks fine.");
    expect(within(submit).queryByRole("list", { name: "Attribution" })).not.toBeInTheDocument();
    expect(within(submit).getByRole("button", { name: "Submit" })).toBeEnabled();
  });
});

describe("asking about a comment", () => {
  beforeEach(resetIpc);

  const CHAT = `chats/${NAME}/${first.id}.json`;

  async function openChat() {
    const user = userEvent.setup();
    renderApp(REPORT_PAGE);
    const comments = await screen.findByRole("region", { name: "Suggested comments" });
    const card = within(comments).getByRole("article", { name: "Comment on web/middleware.ts:12" });
    await user.click(within(card).getByRole("button", { name: "Ask" }));
    const panel = await screen.findByRole("dialog", { name: "Ask about this comment" });
    return { user, panel, card };
  }

  it("opens a panel with the comment", async () => {
    mockCodeReview();
    const { panel } = await openChat();
    const comment = within(panel).getByRole("region", { name: "The comment" });
    expect(comment).toHaveTextContent("web/middleware.ts:12");
    expect(comment).toHaveTextContent("can we keep the old exclusions?");
    expect(within(panel).getByText(/Ask why it matters/)).toBeInTheDocument();
    expect(ipc.readAppFile).toHaveBeenCalledWith("agents", "code-review", CHAT);
  });

  it("sends the question with the chat's path and context, and streams the answer", async () => {
    mockCodeReview({ runs: { "code-review": [reviewRun({ account: "work" })] } });
    const { user, panel } = await openChat();
    const box = within(panel).getByRole("textbox", { name: "Question" });
    await user.type(box, "Why does this matter?");
    await user.keyboard("{Enter}");

    await waitFor(() => expect(ipc.appChatSend).toHaveBeenCalledTimes(1));
    const [projectId, appId, agentId, path, context, message] = ipc.appChatSend.mock.calls[0];
    expect([projectId, appId, agentId, path, message]).toEqual([
      "agents",
      "code-review",
      "code-review",
      CHAT,
      "Why does this matter?",
    ]);
    expect(context).toMatchObject({
      reportName: NAME,
      client: "Chill_Backend",
      account: "work",
      voiceGuide: "skills/review-comments.md",
    });
    expect(context.prompt).toContain("web/middleware.ts:12");
    expect(context.prompt).toContain("can we keep the old exclusions?");
    expect(context.prompt).toContain('#7 "Make it better"');
    expect(context.prompt).toContain("ticket ABC-1");
    expect(context.prompt).toContain(`pulls/${NAME}.diff`);
    expect(context.prompt).toContain(`reports/${NAME}.md`);

    const messages = within(panel).getByRole("list", { name: "Messages" });
    expect(within(messages).getByRole("listitem", { name: "You" })).toHaveTextContent(
      "Why does this matter?",
    );
    expect(box).toHaveValue("");
    expect(within(panel).getByRole("button", { name: "Stop" })).toBeInTheDocument();

    emitChatEvent(CHAT, { kind: "text", delta: "Images skip " });
    emitChatEvent(CHAT, { kind: "text", delta: "the middleware today." });
    expect(
      await within(messages).findByText("Images skip the middleware today."),
    ).toBeInTheDocument();

    emitChatEvent(CHAT, { kind: "done", text: "Images skip the middleware today." });
    expect(await within(panel).findByRole("button", { name: "Send" })).toBeInTheDocument();
    expect(within(messages).getAllByRole("listitem")).toHaveLength(2);
    expect(within(messages).getByRole("listitem", { name: "Claude" })).toHaveTextContent(
      "Images skip the middleware today.",
    );
  });

  it("stops an answer with Stop, and shows errors in the panel", async () => {
    mockCodeReview();
    const { user, panel } = await openChat();
    await user.type(within(panel).getByRole("textbox", { name: "Question" }), "Is it right?");
    await user.click(within(panel).getByRole("button", { name: "Send" }));
    await user.click(await within(panel).findByRole("button", { name: "Stop" }));
    expect(ipc.appChatStop).toHaveBeenCalledWith("agents", "code-review", CHAT);

    emitChatEvent(CHAT, { kind: "error", message: "Stopped before Claude answered." });
    expect(await within(panel).findByRole("alert")).toHaveTextContent(
      "Stopped before Claude answered.",
    );
    expect(within(panel).getByRole("button", { name: "Send" })).toBeDisabled();
  });

  it("shows a saved chat and its count, and clears it after a confirm", async () => {
    const chat = {
      sessionId: "sess-1",
      account: null,
      messages: [
        { role: "user", text: "Why?", at: "2026-11-07T09:00:00Z" },
        { role: "assistant", text: "Because the **matcher** changed.", at: "2026-11-07T09:00:05Z" },
      ],
    };
    mockCodeReview({ appFiles: { [CHAT]: { text: JSON.stringify(chat), version: "c1" } } });
    const { user, panel, card } = await openChat();
    expect(within(card).getByText("2 messages")).toBeInTheDocument();

    const messages = within(panel).getByRole("list", { name: "Messages" });
    expect(await within(messages).findByRole("listitem", { name: "You" })).toHaveTextContent(
      "Why?",
    );
    expect(within(messages).getByRole("listitem", { name: "Claude" })).toHaveTextContent(
      "Because the matcher changed.",
    );

    await user.click(within(panel).getByRole("button", { name: "New chat" }));
    const confirm = within(panel).getByRole("group", { name: "Start a new chat" });
    await user.click(within(confirm).getByRole("button", { name: "Clear chat" }));
    await waitFor(() =>
      expect(ipc.writeAppFile).toHaveBeenCalledWith(
        "agents",
        "code-review",
        CHAT,
        expect.stringContaining('"messages": []'),
        null,
      ),
    );
    await waitFor(() => expect(within(messages).queryAllByRole("listitem")).toHaveLength(0));
  });
});
