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
    expect(screen.getByText("Schema version").nextElementSibling).toHaveTextContent("2");
  });

  it("shows the error when app details can't be loaded", async () => {
    ipc.appInfo.mockImplementation(() => Promise.reject(new Error("disk full")));
    renderApp("/settings");

    expect(await screen.findByText(/Couldn't load app details: disk full/)).toBeInTheDocument();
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
});
