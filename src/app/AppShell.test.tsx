import { beforeEach, describe, expect, it, vi } from "vitest";
import { screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { ipc, resetIpc } from "@/test/ipc-mock";
import { renderApp } from "@/test/render";

vi.mock("@/lib/ipc", () => import("@/test/ipc-mock"));

describe("app shell", () => {
  beforeEach(resetIpc);

  it("opens on Scripts", async () => {
    renderApp("/");
    expect(await screen.findByRole("heading", { level: 1, name: "Scripts" })).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Scripts" })).toHaveAttribute("aria-current", "page");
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
