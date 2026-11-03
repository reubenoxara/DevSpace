import { beforeEach, describe, expect, it, vi } from "vitest";
import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { makeProject, makeWorkspace } from "@/test/fixtures";
import { IpcError, ipc, resetIpc } from "@/test/ipc-mock";
import { renderApp } from "@/test/render";

vi.mock("@/lib/ipc", () => import("@/test/ipc-mock"));

describe("Settings", () => {
  beforeEach(resetIpc);

  it("shows where DevSpace keeps its data", async () => {
    renderApp("/settings");

    expect(
      await screen.findByText("/Users/test/Library/Application Support/DevSpace/devspace.db"),
    ).toBeInTheDocument();
    expect(screen.getByText("Schema version").nextElementSibling).toHaveTextContent("3");
  });

  it("shows the error when app details can't be loaded", async () => {
    ipc.appInfo.mockImplementation(() => Promise.reject(new Error("disk full")));
    renderApp("/settings");

    expect(await screen.findByText(/Couldn't load app details: disk full/)).toBeInTheDocument();
  });

  it("shows the PATH runs get from the login shell", async () => {
    renderApp("/settings");

    const path = await screen.findByRole("list", { name: "PATH" });
    expect(
      within(path)
        .getAllByRole("listitem")
        .map((li) => li.textContent),
    ).toEqual(["/opt/homebrew/bin", "/usr/bin", "/bin"]);
  });

  it("says when the login shell couldn't be read, and reads it again on request", async () => {
    const user = userEvent.setup();
    ipc.shellEnvStatus.mockResolvedValue({
      shell: "/bin/zsh",
      path: "/usr/bin:/bin",
      error: "/bin/zsh took more than 5s to start. Check your shell start-up files.",
    });
    renderApp("/settings");

    expect(await screen.findByText(/took more than 5s to start/)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Refresh" }));
    expect(ipc.shellEnvStatus).toHaveBeenLastCalledWith(true);
  });

  it("lists workspace folders with how many manifests each has", async () => {
    ipc.listWorkspaces.mockResolvedValue([makeWorkspace()]);
    ipc.listProjects.mockResolvedValue([makeProject(), makeProject({ id: "other" })]);
    renderApp("/settings");

    const list = await screen.findByRole("list", { name: "Workspace folders" });
    expect(within(list).getByText("~/Workspace/oxara")).toBeInTheDocument();
    expect(await within(list).findByText("2 manifests")).toBeInTheDocument();
  });

  it("adds a folder from the picker", async () => {
    const user = userEvent.setup();
    ipc.pickWorkspace.mockResolvedValue(makeWorkspace());
    renderApp("/settings");

    await user.click(await screen.findByRole("button", { name: "Add folder" }));

    expect(ipc.pickWorkspace).toHaveBeenCalledOnce();
    expect(await screen.findByText("Added ~/Workspace/oxara")).toBeInTheDocument();
    expect(ipc.listWorkspaces).toHaveBeenCalledTimes(2);
  });

  it("explains why a folder was refused", async () => {
    const user = userEvent.setup();
    ipc.pickWorkspace.mockImplementation(() =>
      Promise.reject(new IpcError({ kind: "invalid", message: "~/Workspace is already added" })),
    );
    renderApp("/settings");

    await user.click(await screen.findByRole("button", { name: "Add folder" }));

    expect(await screen.findByText("Couldn't add that folder")).toBeInTheDocument();
    expect(screen.getByText("~/Workspace is already added")).toBeInTheDocument();
  });

  it("removes a folder after confirming", async () => {
    const user = userEvent.setup();
    ipc.listWorkspaces.mockResolvedValue([makeWorkspace({ id: 7 })]);
    renderApp("/settings");

    await user.click(await screen.findByRole("button", { name: "Remove ~/Workspace/oxara" }));
    const dialog = screen.getByRole("dialog", { name: "Remove workspace folder" });
    expect(ipc.removeWorkspace).not.toHaveBeenCalled();

    await user.click(within(dialog).getByRole("button", { name: "Remove" }));

    expect(ipc.removeWorkspace).toHaveBeenCalledWith(7, expect.anything());
    expect(await screen.findByText("Removed ~/Workspace/oxara")).toBeInTheDocument();
  });

  it("shows run history and saves how much to keep", async () => {
    const user = userEvent.setup();
    ipc.historySettings.mockResolvedValue({
      retention: { keepDays: 90, keepPerTool: 500 },
      stats: { runs: 312, logBytes: 4.2 * 1024 * 1024 },
    });
    ipc.setRetention.mockResolvedValue({ runsDeleted: 3, foldersDeleted: 3 });
    renderApp("/settings");

    const days = await screen.findByLabelText("Keep runs for");
    expect(screen.getByText(/of logs/)).toHaveTextContent("312 runs · 4.2 MB of logs");
    const save = screen.getByRole("button", { name: "Save" });
    expect(save).toBeDisabled();

    await user.clear(days);
    await user.type(days, "0");
    expect(screen.getByText("1 to 3650 days")).toBeInTheDocument();
    expect(save).toBeDisabled();

    await user.clear(days);
    await user.type(days, "30");
    await user.click(save);

    expect(ipc.setRetention).toHaveBeenCalledWith({ keepDays: 30, keepPerTool: 500 });
    expect(await screen.findByText("Saved. Deleted 3 old runs.")).toBeInTheDocument();
  });
});
