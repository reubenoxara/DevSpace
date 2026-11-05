import { beforeEach, describe, expect, it, vi } from "vitest";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { ipc, resetIpc } from "@/test/ipc-mock";
import { renderApp } from "@/test/render";

vi.mock("@/lib/ipc", () => import("@/test/ipc-mock"));

beforeEach(resetIpc);

describe("Queue", () => {
  it("shows queued agent runs with why they wait, and cancels one", async () => {
    const user = userEvent.setup();
    ipc.runQueue.mockResolvedValue({
      limits: { agents: 3, perAccount: 2 },
      running: 3,
      queued: [
        {
          runId: "r9",
          toolName: "Pick up tickets",
          account: "work",
          createdAt: new Date().toISOString(),
          reason: "Waiting: 3 agent runs are going, the most at once (Settings).",
        },
      ],
      paused: { home: "2099-01-01T14:20:00Z" },
    });
    ipc.stopRun.mockResolvedValue(null);
    renderApp("/runs");
    const queue = await screen.findByRole("region", { name: "Queue" });
    expect(queue).toHaveTextContent("3 running · 1 queued");
    expect(queue).toHaveTextContent("the most at once");
    expect(queue).toHaveTextContent("The home account is paused until");
    await user.click(within(queue).getByRole("button", { name: "Cancel" }));
    expect(ipc.stopRun).toHaveBeenCalledWith("r9");
    await user.click(within(queue).getByRole("button", { name: "Resume now" }));
    expect(ipc.resumeAccount).toHaveBeenCalledWith("home");
  });

  it("is hidden when nothing waits", async () => {
    renderApp("/runs");
    await waitFor(() => expect(ipc.runQueue).toHaveBeenCalled());
    expect(screen.queryByRole("region", { name: "Queue" })).toBeNull();
  });

  it("sets the limits in Settings", async () => {
    const user = userEvent.setup();
    renderApp("/settings");
    const all = await screen.findByLabelText("In all");
    await user.clear(all);
    await user.type(all, "5");
    const card = screen.getByRole("region", { name: "Agent runs at once" });
    await user.click(within(card).getByRole("button", { name: "Save limits" }));
    expect(ipc.setRunLimits).toHaveBeenCalledWith({ agents: 5, perAccount: 2 });
  });
});
