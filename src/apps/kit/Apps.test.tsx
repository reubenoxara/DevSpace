import { beforeEach, describe, expect, it, vi } from "vitest";
import { screen, within } from "@testing-library/react";
import { ipc, resetIpc } from "@/test/ipc-mock";
import { makeApp } from "@/test/fixtures";
import { renderApp } from "@/test/render";

vi.mock("@/lib/ipc", () => import("@/test/ipc-mock"));

const triage = makeApp({
  projectId: "agents",
  id: "triage",
  name: "Triage",
  description: "Sorts new bugs.",
  icon: null,
  agents: [],
  tools: [],
  problems: ["Agent `bug-triage` isn't in this project."],
});

describe("Apps", () => {
  beforeEach(() => {
    resetIpc();
    ipc.listApps.mockResolvedValue([makeApp(), triage]);
  });

  it("puts Apps after Home in the sidebar, with each App beneath it", async () => {
    renderApp("/runs");
    const nav = screen.getByRole("navigation", { name: "Main" });
    await within(nav).findByRole("link", { name: "Triage" });
    expect(
      within(nav)
        .getAllByRole("link")
        .map((l) => l.textContent),
    ).toEqual([
      "Home",
      "Apps",
      "Code review",
      "Triage",
      "Scripts",
      "Agents",
      "Plugins",
      "Pipelines",
      "Runs",
      "Schedules",
    ]);
    expect(within(nav).getByRole("link", { name: "Code review" })).toHaveAttribute(
      "href",
      "/apps/code-review",
    );
  });

  it("lists each App with its agents, tools and problems", async () => {
    renderApp("/apps");
    expect(await screen.findByRole("heading", { level: 1, name: "Apps" })).toBeInTheDocument();
    const review = await screen.findByRole("generic", { name: "Code review" });
    const [title, agent] = within(review).getAllByRole("link", { name: "Code review" });
    expect(title).toHaveAttribute("href", "/apps/code-review");
    expect(agent).toHaveAttribute("href", "/agents/agents/code-review");
    expect(within(review).getByRole("link", { name: "Create draft review" })).toHaveAttribute(
      "href",
      "/tools/code-review/post-review",
    );
    expect(within(review).getByRole("link", { name: /Open/ })).toBeInTheDocument();
    expect(within(review).queryByRole("list", { name: "Problems" })).not.toBeInTheDocument();

    const card = screen.getByRole("generic", { name: "Triage" });
    const problems = within(card).getByRole("list", { name: "Problems" });
    expect(problems).toHaveTextContent("This App has no pages yet");
    expect(problems).toHaveTextContent("Agent `bug-triage` isn't in this project.");
    expect(within(card).queryByRole("link", { name: /Open/ })).not.toBeInTheDocument();
  });

  it("says when an App has no pages", async () => {
    renderApp("/apps/triage");
    expect(await screen.findByText("This App has no pages yet")).toBeInTheDocument();
    expect(screen.getByRole("heading", { level: 1, name: "Triage" })).toBeInTheDocument();
    const breadcrumb = screen.getByRole("navigation", { name: "Breadcrumb" });
    expect(breadcrumb).toHaveTextContent("DevSpace/Apps/Triage");
  });

  it("says when a registered App isn't installed", async () => {
    ipc.listApps.mockResolvedValue([]);
    renderApp("/apps/code-review");
    expect(await screen.findByText("This App isn't installed")).toBeInTheDocument();
  });
});
