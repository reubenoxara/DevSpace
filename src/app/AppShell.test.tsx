import { describe, expect, it, vi } from "vitest";
import { screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { renderApp } from "@/test/render";

vi.mock("@/lib/ipc", () => ({
  ipc: {
    appInfo: vi.fn().mockResolvedValue({
      version: "0.1.0",
      dataDir: "/Users/test/Library/Application Support/DevSpace",
      dbPath: "/Users/test/Library/Application Support/DevSpace/devspace.db",
      schemaVersion: 1,
    }),
  },
}));

describe("app shell", () => {
  it("opens on Tools", async () => {
    renderApp("/");
    expect(await screen.findByRole("heading", { level: 1, name: "Tools" })).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Tools" })).toHaveAttribute("aria-current", "page");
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

  it("shows a not-found page for unknown routes", () => {
    renderApp("/nowhere");
    expect(screen.getByRole("heading", { name: "Not found" })).toBeInTheDocument();
  });
});
