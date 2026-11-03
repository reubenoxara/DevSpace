import { beforeEach, describe, expect, it, vi } from "vitest";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { OutputFile } from "@/lib/ipc";
import { makeManifest, makeProject } from "@/test/fixtures";
import { ipc, resetIpc } from "@/test/ipc-mock";
import { renderApp } from "@/test/render";

vi.mock("@/lib/ipc", () => import("@/test/ipc-mock"));

const URL = "/tools/code-review/review?tab=outputs";
const now = Math.floor(Date.now() / 1000);

function out(id: string, overrides: Partial<OutputFile> = {}): OutputFile {
  const name = id.split("/").pop()!;
  return {
    id,
    entry: 0,
    name,
    kind: "markdown",
    size: 2048,
    modified: now - 60,
    ticket: null,
    round: null,
    base: name,
    ...overrides,
  };
}

const latest = out("reports/fp-DE-3215-pr3610.md", { ticket: "DE-3215", modified: now - 60 });
const round1 = out("reports/fp-DE-3215-pr3610.round1.md", {
  ticket: "DE-3215",
  round: 1,
  base: "fp-DE-3215-pr3610.md",
  modified: now - 3600,
});
const older = out("reports/fp-DE-3204-pr3609.md", { ticket: "DE-3204", modified: now - 7200 });
const pdf = out("sprint.pdf", { entry: 1, kind: "pdf", modified: now - 86400 });

describe("Outputs tab", () => {
  beforeEach(() => {
    resetIpc();
    ipc.listProjects.mockResolvedValue([
      makeProject({
        manifest: makeManifest({
          id: "code-review",
          name: "Code review",
          tools: [
            {
              ...makeManifest().tools[0],
              id: "review",
              name: "Review a PR",
            },
          ],
          outputs: [
            { label: "Reports", glob: "reports/*.md" },
            { label: "PDFs", glob: "*.pdf" },
          ],
          worktrees: "worktrees/*",
        }),
      }),
    ]);
    ipc.listOutputs.mockResolvedValue({
      entries: [
        { label: "Reports", glob: "reports/*.md", truncated: false },
        { label: "PDFs", glob: "*.pdf", truncated: false },
      ],
      files: [latest, round1, older, pdf],
    });
    ipc.readOutput.mockImplementation(async (_p, id) =>
      id === pdf.id
        ? { type: "external" }
        : {
            type: "text",
            text:
              id === round1.id
                ? "# Round one\n"
                : "# Review of DE-3215\n\n| File | Note |\n| --- | --- |\n| a.ts | ok |\n\nSee [the PR](https://github.com/x/y/pull/3610).\n",
            truncated: false,
          },
    );
  });

  it("groups outputs by ticket and renders the newest report", async () => {
    renderApp(URL);

    const nav = await screen.findByRole("navigation", { name: "Outputs" });
    const groups = within(nav).getAllByRole("region");
    expect(groups.map((g) => g.getAttribute("aria-label"))).toEqual([
      "DE-3215",
      "DE-3204",
      "No ticket",
    ]);
    // The round sits under its report rather than as its own row.
    expect(within(groups[0]).getAllByRole("button")).toHaveLength(1);
    expect(within(groups[0]).getByRole("button")).toHaveTextContent("2 rounds");

    expect(await screen.findByRole("heading", { name: "Review of DE-3215" })).toBeInTheDocument();
    expect(screen.getByRole("table")).toHaveTextContent("a.ts");
  });

  it("switches to an earlier round", async () => {
    const user = userEvent.setup();
    renderApp(URL);

    await user.click(await screen.findByRole("radio", { name: "Round 1" }));

    expect(await screen.findByRole("heading", { name: "Round one" })).toBeInTheDocument();
    expect(ipc.readOutput).toHaveBeenCalledWith("code-review", round1.id);
  });

  it("opens links in the browser and files in Finder", async () => {
    const user = userEvent.setup();
    renderApp(URL);

    await user.click(await screen.findByRole("link", { name: "the PR" }));
    expect(ipc.openUrl).toHaveBeenCalledWith("https://github.com/x/y/pull/3610");

    await user.click(screen.getByRole("button", { name: "Show in Finder" }));
    expect(ipc.showOutput).toHaveBeenCalledWith("code-review", "file", latest.id, "finder");
  });

  it("filters by kind and name, and sends PDFs to another app", async () => {
    const user = userEvent.setup();
    renderApp(URL);

    await user.type(await screen.findByRole("searchbox", { name: "Search outputs" }), "3204");
    const nav = screen.getByRole("navigation", { name: "Outputs" });
    expect(
      within(nav)
        .getAllByRole("region")
        .map((g) => g.getAttribute("aria-label")),
    ).toEqual(["DE-3204"]);

    await user.clear(screen.getByRole("searchbox", { name: "Search outputs" }));
    await user.click(screen.getByRole("button", { name: /sprint\.pdf/ }));
    expect(await screen.findByText("Opens in another app")).toBeInTheDocument();
  });

  it("shows worktrees with their branch and diff", async () => {
    const user = userEvent.setup();
    ipc.listWorktrees.mockResolvedValue([
      {
        id: "worktrees/fp-DE-3215-pr3610",
        name: "fp-DE-3215-pr3610",
        ticket: "DE-3215",
        branch: null,
        head: "a1b2c3d",
        base: "origin/staging",
        ahead: 3,
        uncommitted: 1,
        modified: now,
        error: null,
      },
    ]);
    ipc.worktreeDiff.mockResolvedValue({
      base: "origin/staging",
      files: [{ path: "src/a.ts", added: 4, removed: 1 }],
      diff: "diff --git a/src/a.ts b/src/a.ts\n@@ -1 +1 @@\n-old\n+new\n",
      truncated: false,
    });
    const { router } = renderApp(URL);

    await user.click(await screen.findByRole("radio", { name: "Worktrees" }));
    await waitFor(() => expect(router.state.location.search).toContain("view=worktrees"));

    const tree = await screen.findByRole("article", { name: "fp-DE-3215-pr3610" });
    expect(tree).toHaveTextContent("detached at a1b2c3d");
    expect(tree).toHaveTextContent("3 commits ahead of origin/staging");
    expect(await within(tree).findByRole("list", { name: "Changed files" })).toHaveTextContent(
      "src/a.ts+4 −1",
    );
    expect(within(tree).getByLabelText("Diff")).toHaveTextContent("+new");
  });
});
