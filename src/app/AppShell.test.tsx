import { beforeEach, describe, expect, it, vi } from "vitest";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { ipc, resetIpc } from "@/test/ipc-mock";
import { makeHome, makeNeedsYou } from "@/test/fixtures";
import { renderApp } from "@/test/render";

vi.mock("@/lib/ipc", () => import("@/test/ipc-mock"));

describe("app shell", () => {
  beforeEach(resetIpc);

  it("opens on Home", async () => {
    renderApp("/");
    expect(await screen.findByRole("heading", { level: 1, name: "Home" })).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Home" })).toHaveAttribute("aria-current", "page");
    expect(screen.getByRole("link", { name: "Scripts" })).not.toHaveAttribute("aria-current");
    const nav = screen.getByRole("navigation", { name: "Main" });
    expect(within(nav).getAllByRole("link")[0]).toHaveTextContent("Home");
  });

  it("shows how many things need the user beside Home, on every page", async () => {
    ipc.homeSummary.mockResolvedValue(
      makeHome({
        needsYou: [
          makeNeedsYou(),
          makeNeedsYou({ key: "run:r1", kind: "failed", title: "Pickup failed" }),
          makeNeedsYou({
            key: "refusals:r2",
            kind: "refusals",
            title: "Auditor was refused 2 calls",
          }),
        ],
      }),
    );
    renderApp("/runs");
    expect(await screen.findByLabelText("3 need you")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: /^Home/ })).toHaveTextContent("Home3");
  });

  it("shows no count when nothing needs the user", async () => {
    renderApp("/runs");
    await waitFor(() => expect(ipc.homeSummary).toHaveBeenCalled());
    expect(screen.queryByLabelText(/need/)).not.toBeInTheDocument();
  });

  it("navigates from the sidebar and updates the breadcrumbs", async () => {
    const user = userEvent.setup();
    renderApp("/tools");

    await user.click(screen.getByRole("link", { name: "Runs" }));

    expect(screen.getByRole("heading", { level: 1, name: "Runs" })).toBeInTheDocument();
    const breadcrumb = screen.getByRole("navigation", { name: "Breadcrumb" });
    expect(breadcrumb).toHaveTextContent("DevSpace/Runs");
  });

  it("shows the app version in the sidebar", async () => {
    renderApp("/tools");
    expect(await screen.findByText("v0.1.0")).toBeInTheDocument();
  });

  it("listens for manifest changes", () => {
    renderApp("/tools");
    expect(ipc.onProjectsChanged).toHaveBeenCalledOnce();
  });

  it("shows a not-found page for unknown routes", () => {
    renderApp("/nowhere");
    expect(screen.getByRole("heading", { name: "Not found" })).toBeInTheDocument();
  });
});
