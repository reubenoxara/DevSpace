import { beforeEach, describe, expect, it, vi } from "vitest";
import { screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { makeManifest, makeProject, makeRun } from "@/test/fixtures";
import { ipc, resetIpc } from "@/test/ipc-mock";
import { renderApp } from "@/test/render";

vi.mock("@/lib/ipc", () => import("@/test/ipc-mock"));
vi.mock("@/features/runs/Terminal", () => import("@/test/terminal-mock"));

const ended = { exitCode: 1, endedAt: new Date().toISOString() };
const sprintSync = makeRun({
  id: "a",
  projectId: "fp-bau",
  toolId: "sync",
  toolName: "Sprint sync",
  client: null,
  status: "failed",
  ...ended,
});

function lastFilter() {
  return ipc.listRuns.mock.lastCall?.[0];
}

describe("Run history filters", () => {
  beforeEach(() => {
    resetIpc();
    ipc.listProjects.mockResolvedValue([
      makeProject({ manifest: makeManifest({ id: "fp-bau", name: "FP BAU" }) }),
      makeProject(),
    ]);
    ipc.listRuns.mockResolvedValue([
      sprintSync,
      makeRun({ id: "b", status: "succeeded", ...ended }),
    ]);
  });

  it("says which succeeded runs' reports are incomplete", async () => {
    ipc.listRuns.mockResolvedValue([
      makeRun({
        id: "c",
        status: "succeeded",
        reportStatus: "incomplete: validators_refused",
        ...ended,
      }),
      makeRun({ id: "d", status: "succeeded", reportStatus: "complete", ...ended }),
    ]);
    renderApp("/runs");
    expect(
      await screen.findByRole("link", { name: /Pick up tickets, succeeded, report incomplete/ }),
    ).toBeInTheDocument();
    expect(screen.getAllByText("· report incomplete")).toHaveLength(1);
  });

  it("narrows to failed fp-bau runs in two clicks", async () => {
    const user = userEvent.setup();
    const { router } = renderApp("/runs");

    await user.click(await screen.findByRole("radio", { name: "Failed" }));
    await user.click(screen.getByRole("button", { name: "FP BAU" }));

    await waitFor(() =>
      expect(lastFilter()).toMatchObject({
        statuses: ["failed", "lost"],
        projectId: "fp-bau",
        toolId: null,
      }),
    );
    expect(router.state.location.pathname).toBe("/runs");
    expect(router.state.location.search).toBe("?status=failed&tool=fp-bau");
  });

  it("picks one tool from the tools that have runs", async () => {
    const user = userEvent.setup();
    ipc.runFacets.mockResolvedValue({
      tools: [{ projectId: "fp-bau", toolId: "sync", toolName: "Sprint sync", runs: 4 }],
      clients: ["FP_BAU"],
    });
    renderApp("/runs");

    await user.click(await screen.findByRole("combobox", { name: "Tool" }));
    await user.click(await screen.findByRole("option", { name: "Sprint sync" }));

    await waitFor(() =>
      expect(lastFilter()).toMatchObject({ projectId: "fp-bau", toolId: "sync" }),
    );
  });

  it("searches the inputs for a ticket key", async () => {
    const user = userEvent.setup();
    renderApp("/runs");

    await user.type(await screen.findByRole("searchbox", { name: "Search runs" }), "PXM-1817");

    await waitFor(() => expect(lastFilter()).toMatchObject({ search: "PXM-1817" }));
  });

  it("loads older runs a page at a time", async () => {
    const user = userEvent.setup();
    const page = Array.from({ length: 50 }, (_, i) =>
      makeRun({
        id: `r${i}`,
        status: "succeeded",
        ...ended,
        createdAt: new Date(Date.UTC(2026, 10, 3) - i * 60_000).toISOString(),
      }),
    );
    ipc.listRuns.mockReset().mockResolvedValueOnce(page).mockResolvedValueOnce([sprintSync]);
    renderApp("/runs");

    await user.click(await screen.findByRole("button", { name: "Load more" }));

    expect(await screen.findByText("51 runs")).toBeInTheDocument();
    expect(lastFilter()?.before).toEqual({ createdAt: page[49].createdAt, id: "r49" });
    expect(screen.queryByRole("button", { name: "Load more" })).not.toBeInTheDocument();
  });

  it("says when nothing matches and clears the filters", async () => {
    const user = userEvent.setup();
    ipc.listRuns.mockResolvedValue([]);
    const { router } = renderApp("/runs?status=failed&q=nope");

    expect(await screen.findByText("No runs match")).toBeInTheDocument();
    expect(screen.getByRole("searchbox", { name: "Search runs" })).toHaveValue("nope");
    await user.click(screen.getByRole("button", { name: "Clear filters" }));

    expect(await screen.findByText("No runs yet")).toBeInTheDocument();
    expect(router.state.location.search).toBe("");
    expect(screen.getByRole("searchbox", { name: "Search runs" })).toHaveValue("");
  });

  it("keeps the tool page's runs to that tool", async () => {
    renderApp("/tools/jira-pickup/pickup?tab=runs&status=failed");

    await waitFor(() =>
      expect(lastFilter()).toMatchObject({
        projectId: "jira-pickup",
        toolId: "pickup",
        statuses: ["failed", "lost"],
      }),
    );
    expect(screen.queryByRole("combobox", { name: "Tool" })).not.toBeInTheDocument();
    expect(ipc.runFacets).toHaveBeenCalledWith("jira-pickup");
  });
});
