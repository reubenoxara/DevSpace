import { describe, expect, it, vi } from "vitest";
import { screen } from "@testing-library/react";
import { ipc } from "@/lib/ipc";
import { renderApp } from "@/test/render";

vi.mock("@/lib/ipc", () => ({ ipc: { appInfo: vi.fn() } }));

const appInfo = vi.mocked(ipc.appInfo);

describe("Settings", () => {
  it("shows where DevSpace keeps its data", async () => {
    appInfo.mockResolvedValue({
      version: "0.1.0",
      dataDir: "/Users/test/Library/Application Support/DevSpace",
      dbPath: "/Users/test/Library/Application Support/DevSpace/devspace.db",
      schemaVersion: 1,
    });
    renderApp("/settings");

    expect(
      await screen.findByText("/Users/test/Library/Application Support/DevSpace/devspace.db"),
    ).toBeInTheDocument();
    expect(screen.getByText("Schema version").nextElementSibling).toHaveTextContent("1");
  });

  it("shows the error when app details can't be loaded", async () => {
    appInfo.mockImplementation(() => Promise.reject(new Error("disk full")));
    renderApp("/settings");

    expect(await screen.findByText(/Couldn't load app details: disk full/)).toBeInTheDocument();
  });
});
