import { beforeEach, describe, expect, it, vi } from "vitest";
import { act, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { makeProject, makeRun } from "@/test/fixtures";
import { emitNavigate, ipc, resetIpc } from "@/test/ipc-mock";
import { renderApp } from "@/test/render";

vi.mock("@/lib/ipc", () => import("@/test/ipc-mock"));
vi.mock("@/features/runs/Terminal", () => import("@/test/terminal-mock"));

describe("Notifications and menu bar", () => {
  beforeEach(() => {
    resetIpc();
    ipc.listProjects.mockResolvedValue([makeProject()]);
  });

  it("turns failure notifications and open at login on and off", async () => {
    const user = userEvent.setup();
    renderApp("/settings");

    const failures = await screen.findByRole("switch", { name: /Notify when a run fails/ });
    expect(failures).toBeChecked();
    await user.click(failures);
    expect(ipc.setNotificationSettings).toHaveBeenCalledWith({ failures: false, successTools: [] });

    await user.click(screen.getByRole("switch", { name: /Open at login/ }));
    expect(ipc.setLaunchAtLogin).toHaveBeenCalledWith(true);
  });

  it("asks for approval, and can't open at login outside Applications", async () => {
    const user = userEvent.setup();
    ipc.launchAtLogin.mockResolvedValue("needsApproval");
    const { unmount } = renderApp("/settings");

    expect(await screen.findByText(/allow it in System Settings/)).toBeInTheDocument();
    expect(screen.getByRole("switch", { name: /Open at login/ })).toBeChecked();
    await user.click(screen.getByRole("button", { name: "Open Login Items" }));
    expect(ipc.openLoginItemsSettings).toHaveBeenCalled();
    unmount();

    ipc.launchAtLogin.mockResolvedValue("unavailable");
    renderApp("/settings");
    expect(await screen.findByText(/installed in Applications/)).toBeInTheDocument();
    expect(screen.getByRole("switch", { name: /Open at login/ })).toBeDisabled();
  });

  it("explains the dev build's notifications", async () => {
    ipc.notificationsFromApp.mockResolvedValue(false);
    renderApp("/settings");
    expect(await screen.findByText(/notifications come from Script Editor/)).toBeInTheDocument();
  });

  it("stars a tool for the menu bar and rings its bell for successes", async () => {
    const user = userEvent.setup();
    ipc.favourites.mockResolvedValue([]);
    renderApp("/tools/jira-pickup/pickup");

    const star = await screen.findByRole("button", { name: "In the menu bar" });
    await waitFor(() => expect(star).toBeEnabled());
    expect(star).toHaveAttribute("aria-pressed", "false");
    await user.click(star);
    expect(ipc.setFavourite).toHaveBeenCalledWith("jira-pickup", "pickup", true);

    const bell = screen.getByRole("button", { name: "Notify when it succeeds" });
    await user.click(bell);
    expect(ipc.setNotificationSettings).toHaveBeenCalledWith({
      failures: true,
      successTools: ["jira-pickup/pickup"],
    });
  });

  it("opens the run a notification asks for", async () => {
    ipc.getRun.mockResolvedValue(makeRun({ id: "r42", status: "failed" }));
    const { router } = renderApp("/tools");
    await screen.findByRole("heading", { name: "Scripts" });

    act(() => emitNavigate("/runs/r42"));
    await waitFor(() => expect(router.state.location.pathname).toBe("/runs/r42"));
  });

  it("opens a run asked for before the page loaded", async () => {
    ipc.takeNavigation.mockResolvedValue("/runs/r7");
    ipc.getRun.mockResolvedValue(makeRun({ id: "r7" }));
    const { router } = renderApp("/tools");
    await waitFor(() => expect(router.state.location.pathname).toBe("/runs/r7"));
  });
});
