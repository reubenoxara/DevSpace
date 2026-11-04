import { beforeEach, describe, expect, it, vi } from "vitest";
import { screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { ServiceInfo } from "@/lib/ipc";
import { makeManifest, makeProject, makeWorkspace } from "@/test/fixtures";
import { ipc, resetIpc } from "@/test/ipc-mock";
import { renderApp } from "@/test/render";

vi.mock("@/lib/ipc", () => import("@/test/ipc-mock"));

const URL = "/tools/jira-pickup/services/review-ui";

function service(overrides: Partial<ServiceInfo> = {}): ServiceInfo {
  return {
    id: "review-ui",
    name: "Review UI",
    description: "PRs waiting for your review.",
    status: "idle",
    port: null,
    url: null,
    startedAt: null,
    exitCode: null,
    error: null,
    embeddable: null,
    ...overrides,
  };
}

describe("Service page", () => {
  beforeEach(() => {
    resetIpc();
    ipc.listProjects.mockResolvedValue([
      makeProject({
        manifest: makeManifest({
          services: [
            {
              id: "review-ui",
              name: "Review UI",
              description: null,
              command: ["./review-ui.sh"],
              cwd: null,
              port: { env: "PORT", default: 4780 },
              setEnv: { NO_OPEN: "1" },
              urlPattern: null,
            },
          ],
        }),
      }),
    ]);
  });

  it("starts a service", async () => {
    const user = userEvent.setup();
    ipc.listServices.mockResolvedValue([service()]);
    ipc.startService.mockResolvedValue(service({ status: "starting", port: 4780 }));
    renderApp(URL);

    expect(await screen.findByRole("heading", { level: 1, name: "Review UI" })).toBeInTheDocument();
    expect(screen.getByText("Not running")).toBeInTheDocument();
    expect(screen.getByRole("navigation", { name: "Breadcrumb" })).toHaveTextContent(
      "Scripts/Jira pickup/Review UI",
    );
    await user.click(screen.getByRole("button", { name: "Start" }));

    expect(ipc.startService).toHaveBeenCalledWith("jira-pickup", "review-ui");
  });

  it("shows a running service in the page and stops it", async () => {
    const user = userEvent.setup();
    const url = "http://127.0.0.1:4781/c/FP_BAU?t=abc";
    ipc.listServices.mockResolvedValue([
      service({ status: "running", port: 4781, url, embeddable: true }),
    ]);
    renderApp(URL);

    expect(await screen.findByTitle("Review UI")).toHaveAttribute("src", url);
    expect(screen.getByText("port 4781")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Open in browser" }));
    expect(ipc.openUrl).toHaveBeenCalledWith(url);
    await user.click(screen.getByRole("button", { name: "Stop" }));
    expect(ipc.stopService).toHaveBeenCalledWith("jira-pickup", "review-ui");
  });

  it("offers the browser when the page won't be framed", async () => {
    const user = userEvent.setup();
    const url = "http://127.0.0.1:4780/c/FP_BAU?t=abc";
    ipc.listServices.mockResolvedValue([
      service({ status: "running", port: 4780, url, embeddable: false }),
    ]);
    renderApp(URL);

    expect(await screen.findByText("It opens in your browser")).toBeInTheDocument();
    expect(screen.queryByTitle("Review UI")).not.toBeInTheDocument();
    const buttons = screen.getAllByRole("button", { name: "Open in browser" });
    await user.click(buttons[buttons.length - 1]);
    expect(ipc.openUrl).toHaveBeenCalledWith(url);
  });

  it("shows why a service failed, with its output", async () => {
    ipc.listServices.mockResolvedValue([
      service({ status: "failed", exitCode: 1, error: "It stopped by itself with exit code 1." }),
    ]);
    ipc.serviceLog.mockResolvedValue(
      "node v20.1.0 is too old: the review UI needs 23.6 or later\n",
    );
    renderApp(URL);

    expect(await screen.findByRole("alert")).toHaveTextContent("exit code 1");
    expect(await screen.findByLabelText("Output")).toHaveTextContent("needs 23.6 or later");
    expect(screen.getByRole("button", { name: "Start" })).toBeInTheDocument();
  });

  it("is listed on the Scripts page with its status", async () => {
    const user = userEvent.setup();
    ipc.listWorkspaces.mockResolvedValue([makeWorkspace()]);
    ipc.listServices.mockResolvedValue([service({ status: "running", port: 4781 })]);
    const { router } = renderApp("/tools");

    const row = await screen.findByRole("link", { name: /Review UI/ });
    expect(row).toHaveTextContent("Service");
    expect(await screen.findByText("Running")).toBeInTheDocument();
    expect(screen.getByText("1 tool · 1 service")).toBeInTheDocument();

    await user.click(row);
    expect(router.state.location.pathname).toBe("/tools/jira-pickup/services/review-ui");
  });
});
