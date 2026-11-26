import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { Schedule, ScheduleView } from "@/lib/ipc";
import { makeManifest, makeProject, makeRun, makeTool } from "@/test/fixtures";
import { ipc, resetIpc } from "@/test/ipc-mock";
import { renderApp } from "@/test/render";

vi.mock("@/lib/ipc", () => import("@/test/ipc-mock"));

const TAB = "/tools/jira-pickup/pickup?tab=schedules";

function schedule(overrides: Partial<Schedule> = {}): Schedule {
  return {
    id: "s1",
    projectId: "jira-pickup",
    toolId: "pickup",
    name: "Morning pickup",
    shape: { kind: "weekdays", hour: 8, minute: 30 },
    inputs: { params: { client: "FP_BAU" }, env: { DRY_RUN: true } },
    enabled: true,
    skipIfRunning: true,
    confirmed: false,
    createdAt: "2026-11-01T09:00:00.000Z",
    updatedAt: "2026-11-01T09:00:00.000Z",
    lastSkippedAt: null,
    pipeline: null,
    ...overrides,
  };
}

function view(overrides: Partial<ScheduleView> = {}): ScheduleView {
  return {
    schedule: schedule(),
    toolName: "Pick up tickets",
    projectName: "Jira pickup",
    lastRun: null,
    pipelineName: null,
    lastPipelineRun: null,
    agent: "loaded",
    ...overrides,
  };
}

describe("Schedules", () => {
  beforeEach(() => {
    resetIpc();
    ipc.listProjects.mockResolvedValue([makeProject()]);
    ipc.saveSchedule.mockImplementation(async (input) =>
      view({
        schedule: schedule({
          id: input.id ?? "new",
          name: input.name ?? null,
          shape: input.shape,
          skipIfRunning: input.skipIfRunning,
        }),
      }),
    );
  });

  it("adds a weekday schedule with the tool's inputs", async () => {
    const user = userEvent.setup();
    ipc.lastInputs.mockResolvedValue({ params: { client: "FP_BAU" }, env: { DRY_RUN: true } });
    renderApp(TAB);

    await user.click(await screen.findByRole("button", { name: "New schedule" }));
    const dialog = await screen.findByRole("dialog", { name: "New schedule" });
    expect(within(dialog).getByText(/Weekdays at 08:30\. Next:/)).toBeInTheDocument();
    await user.type(within(dialog).getByLabelText("Name"), "Morning pickup");
    fireEvent.change(within(dialog).getByLabelText("At"), { target: { value: "07:45" } });
    await user.click(within(dialog).getByRole("button", { name: "Add schedule" }));

    await waitFor(() =>
      expect(ipc.saveSchedule).toHaveBeenCalledWith({
        id: null,
        projectId: "jira-pickup",
        toolId: "pickup",
        name: "Morning pickup",
        shape: { kind: "weekdays", hour: 7, minute: 45 },
        inputs: { params: { client: "FP_BAU" }, env: { DRY_RUN: true } },
        enabled: true,
        skipIfRunning: true,
        confirmed: false,
      }),
    );
    expect(await screen.findByText("Schedule added")).toBeInTheDocument();
  });

  it("picks days, and needs at least one", async () => {
    const user = userEvent.setup();
    renderApp(TAB);

    await user.click(await screen.findByRole("button", { name: "New schedule" }));
    const dialog = await screen.findByRole("dialog");
    await user.click(within(dialog).getByRole("combobox", { name: "Repeat" }));
    await user.click(await screen.findByRole("option", { name: "On chosen days" }));
    const days = within(dialog).getByRole("toolbar", { name: "Days" });
    // Mon, Wed and Fri to start with; turn them off and pick Tuesday.
    for (const d of ["Mon", "Wed", "Fri"])
      await user.click(within(days).getByRole("button", { name: d }));
    expect(within(dialog).getByText("Pick at least one day.")).toBeInTheDocument();
    await user.click(within(days).getByRole("button", { name: "Tue" }));
    await user.click(within(dialog).getByRole("button", { name: "Add schedule" }));

    await waitFor(() =>
      expect(ipc.saveSchedule.mock.lastCall?.[0].shape).toEqual({
        kind: "days",
        days: [2],
        hour: 8,
        minute: 30,
      }),
    );
  });

  it("needs the warning accepted for a tool that asks first", async () => {
    const user = userEvent.setup();
    ipc.listProjects.mockResolvedValue([
      makeProject({
        manifest: makeManifest({ tools: [makeTool({ confirm: "Deletes Jira tickets." })] }),
      }),
    ]);
    renderApp(TAB);

    await user.click(await screen.findByRole("button", { name: "New schedule" }));
    const dialog = await screen.findByRole("dialog");
    await user.click(within(dialog).getByRole("button", { name: "Add schedule" }));
    expect(
      within(dialog).getByText("Tick this to schedule a tool that asks first."),
    ).toBeInTheDocument();
    expect(ipc.saveSchedule).not.toHaveBeenCalled();

    await user.click(within(dialog).getByRole("checkbox", { name: /without asking each time/ }));
    await user.click(within(dialog).getByRole("button", { name: "Add schedule" }));
    await waitFor(() => expect(ipc.saveSchedule.mock.lastCall?.[0].confirmed).toBe(true));
  });

  it("won't schedule a tool that asks questions", async () => {
    ipc.listProjects.mockResolvedValue([
      makeProject({ manifest: makeManifest({ tools: [makeTool({ interactive: true })] }) }),
    ]);
    renderApp(TAB);
    expect(await screen.findByText("This tool can't be scheduled")).toBeInTheDocument();
  });

  it("lists every schedule with its next and last run", async () => {
    const user = userEvent.setup();
    const lastRun = makeRun({ id: "r9", status: "failed", trigger: "schedule", scheduleId: "s1" });
    ipc.listSchedules.mockResolvedValue([
      view({ lastRun }),
      view({
        schedule: schedule({
          id: "s2",
          name: null,
          enabled: false,
          shape: { kind: "everyMinutes", minutes: 15 },
        }),
        agent: "off",
      }),
      view({
        schedule: schedule({ id: "s3", name: null, toolId: "gone" }),
        toolName: null,
        agent: "needsRepair",
      }),
    ]);
    ipc.setScheduleEnabled.mockResolvedValue(view());
    renderApp("/schedules");

    const table = await screen.findByRole("table", { name: "Schedules" });
    const rows = within(table).getAllByRole("row").slice(1);
    expect(rows[0]).toHaveTextContent("Weekdays at 08:30");
    expect(rows[0]).toHaveTextContent("Morning pickup");
    expect(rows[0]).toHaveTextContent("Pick up tickets");
    expect(within(rows[0]).getByRole("link", { name: /ago|just now/ })).toHaveAttribute(
      "href",
      "/runs/r9",
    );
    expect(rows[1]).toHaveTextContent("Off");
    expect(rows[2]).toHaveTextContent("gone isn't in a manifest now");
    expect(rows[2]).toHaveTextContent("Not loaded");

    await user.click(within(rows[1]).getByRole("switch"));
    expect(ipc.setScheduleEnabled).toHaveBeenCalledWith("s2", true);

    await user.click(within(rows[0]).getByRole("button", { name: /Actions/ }));
    await user.click(await screen.findByRole("menuitem", { name: "Run now" }));
    expect(ipc.runScheduleNow).toHaveBeenCalledWith("s1", expect.anything());
  });

  it("deletes a schedule after asking", async () => {
    const user = userEvent.setup();
    ipc.listSchedules.mockResolvedValue([view()]);
    renderApp("/schedules");

    await user.click(await screen.findByRole("button", { name: /Actions/ }));
    await user.click(await screen.findByRole("menuitem", { name: "Delete" }));
    const dialog = await screen.findByRole("dialog", { name: "Delete this schedule?" });
    await user.click(within(dialog).getByRole("button", { name: "Delete schedule" }));

    expect(ipc.deleteSchedule).toHaveBeenCalledWith("s1", expect.anything());
    expect(await screen.findByText("Schedule deleted")).toBeInTheDocument();
  });

  describe("reordering", () => {
    // Three schedules whose list follows each move, as the app's does.
    const listed = () => {
      const all = ["Alpha", "Beta", "Gamma"].map((name, i) =>
        view({ schedule: schedule({ id: `s${i + 1}`, name }) }),
      );
      let order = all;
      ipc.listSchedules.mockImplementation(async () => order);
      ipc.moveSchedule.mockImplementation(async (id, target, after) => {
        const moved = order.find((v) => v.schedule.id === id)!;
        const rest = order.filter((v) => v !== moved);
        rest.splice(rest.findIndex((v) => v.schedule.id === target) + (after ? 1 : 0), 0, moved);
        order = rest;
        return null;
      });
    };
    const names = () =>
      screen
        .getAllByRole("button", { name: /^Move / })
        .map((b) => b.getAttribute("aria-label")?.slice("Move ".length));

    it("moves a schedule with the arrow keys", async () => {
      const user = userEvent.setup();
      listed();
      renderApp("/schedules");

      (await screen.findByRole("button", { name: "Move Alpha" })).focus();
      await user.keyboard("{ArrowDown}");
      expect(ipc.moveSchedule).toHaveBeenLastCalledWith("s1", "s2", true);
      await waitFor(() => expect(names()).toEqual(["Beta", "Alpha", "Gamma"]));
      expect(screen.getByRole("button", { name: "Move Alpha" })).toHaveFocus();

      await user.keyboard("{ArrowUp}");
      await waitFor(() => expect(names()).toEqual(["Alpha", "Beta", "Gamma"]));
      // Already first.
      await user.keyboard("{ArrowUp}");
      expect(ipc.moveSchedule).toHaveBeenCalledTimes(2);
    });

    it("drags a schedule by its grip to where it's dropped", async () => {
      listed();
      renderApp("/schedules");
      await screen.findByRole("button", { name: "Move Alpha" });
      // Rows 40px high, one under another.
      ["Alpha", "Beta", "Gamma"].forEach((name, i) => {
        const row = screen.getByRole("button", { name: `Move ${name}` }).closest("tr")!;
        row.getBoundingClientRect = () =>
          ({ top: i * 40, bottom: i * 40 + 40, height: 40 }) as DOMRect;
      });

      const grip = screen.getByRole("button", { name: "Move Gamma" });
      fireEvent.pointerDown(grip, { button: 0, pointerId: 1, clientY: 100 });
      // The top half of Alpha's row: before it.
      fireEvent.pointerMove(grip, { pointerId: 1, clientY: 10 });
      fireEvent.pointerUp(grip, { pointerId: 1, clientY: 10 });
      await waitFor(() => expect(ipc.moveSchedule).toHaveBeenCalledWith("s3", "s1", false));
      await waitFor(() => expect(names()).toEqual(["Gamma", "Alpha", "Beta"]));

      // Let go over its own row: nothing moves.
      const alpha = screen.getByRole("button", { name: "Move Alpha" });
      fireEvent.pointerDown(alpha, { button: 0, pointerId: 1, clientY: 60 });
      fireEvent.pointerMove(alpha, { pointerId: 1, clientY: 60 });
      fireEvent.pointerUp(alpha, { pointerId: 1, clientY: 60 });
      expect(ipc.moveSchedule).toHaveBeenCalledTimes(1);
    });
  });

  it("edits a schedule from the Schedules page", async () => {
    const user = userEvent.setup();
    ipc.listSchedules.mockResolvedValue([view()]);
    renderApp("/schedules");

    await user.click(await screen.findByRole("button", { name: /Actions/ }));
    await user.click(await screen.findByRole("menuitem", { name: "Edit" }));
    const dialog = await screen.findByRole("dialog", { name: "Edit schedule" });
    expect(within(dialog).getByLabelText("Name")).toHaveValue("Morning pickup");
    await user.click(within(dialog).getByRole("switch", { name: /Skip a run/ }));
    await user.click(within(dialog).getByRole("button", { name: "Save" }));

    await waitFor(() =>
      expect(ipc.saveSchedule.mock.lastCall?.[0]).toMatchObject({ id: "s1", skipIfRunning: false }),
    );
  });

  it("duplicates a schedule as a new one, leaving the original alone", async () => {
    const user = userEvent.setup();
    ipc.listSchedules.mockResolvedValue([view()]);
    renderApp("/schedules");

    await user.click(await screen.findByRole("button", { name: /Actions/ }));
    await user.click(await screen.findByRole("menuitem", { name: "Duplicate" }));
    const dialog = await screen.findByRole("dialog", { name: "Duplicate schedule" });
    expect(within(dialog).getByLabelText("Name")).toHaveValue("Morning pickup (copy)");
    await user.click(within(dialog).getByRole("button", { name: "Add schedule" }));

    await waitFor(() =>
      expect(ipc.saveSchedule.mock.lastCall?.[0]).toMatchObject({
        id: null,
        projectId: "jira-pickup",
        toolId: "pickup",
        name: "Morning pickup (copy)",
        shape: { kind: "weekdays", hour: 8, minute: 30 },
        inputs: { params: { client: "FP_BAU" }, env: { DRY_RUN: true } },
      }),
    );
  });

  it("duplicates a pipeline schedule with its inputs", async () => {
    const user = userEvent.setup();
    ipc.getPipeline.mockResolvedValue({
      id: "p1",
      projectId: "jira-pickup",
      file: "~/p1.json",
      def: {
        name: "Pick up a ticket",
        description: null,
        inputs: [{ name: "note", label: "Note", required: false }],
        steps: [],
      },
      version: "1",
      updatedAt: "2026-11-05T10:00:00.000Z",
      problems: [],
    });
    ipc.listSchedules.mockResolvedValue([
      view({
        schedule: schedule({
          projectId: "",
          toolId: "",
          name: "Nightly",
          pipeline: { id: "p1", inputs: { note: "hello" }, lanes: null, query: null },
        }),
        toolName: null,
        projectName: null,
        pipelineName: "Pick up a ticket",
      }),
    ]);
    renderApp("/schedules");

    await user.click(await screen.findByRole("button", { name: /Actions/ }));
    await user.click(await screen.findByRole("menuitem", { name: "Duplicate" }));
    const dialog = await screen.findByRole("dialog", { name: "Duplicate schedule" });
    await user.click(within(dialog).getByRole("button", { name: "Add schedule" }));

    await waitFor(() =>
      expect(ipc.saveSchedule.mock.lastCall?.[0]).toMatchObject({
        id: null,
        name: "Nightly (copy)",
        pipeline: { id: "p1", inputs: { note: "hello" } },
      }),
    );
  });

  it("schedules an agent from the Schedules page, leaving out tools that ask questions", async () => {
    const user = userEvent.setup();
    ipc.listProjects.mockResolvedValue([
      makeProject({
        manifest: makeManifest({
          tools: [
            makeTool(),
            makeTool({ id: "sync", name: "Sync board", kind: "script", params: [], env: [] }),
            makeTool({ id: "ticket", name: "One ticket", interactive: true }),
          ],
        }),
      }),
    ]);
    ipc.lastInputs.mockResolvedValue({ params: { client: "FP_BAU" }, env: {} });
    renderApp("/schedules");

    await user.click(await screen.findByRole("button", { name: "New schedule" }));
    const picker = await screen.findByRole("dialog", { name: "New schedule" });
    expect(within(picker).getByRole("button", { name: "Continue" })).toBeDisabled();
    await user.click(within(picker).getByRole("combobox", { name: "Run" }));
    expect(await screen.findByRole("option", { name: /Sync board/ })).toBeInTheDocument();
    expect(screen.getByRole("option", { name: /One ticket/ })).toHaveAttribute(
      "aria-disabled",
      "true",
    );
    await user.click(screen.getByRole("option", { name: /Pick up tickets/ }));
    await user.click(within(picker).getByRole("button", { name: "Continue" }));

    const dialog = await screen.findByRole("dialog", { name: "New schedule" });
    expect(within(dialog).getByText(/Pick up tickets runs on its own/)).toBeInTheDocument();
    await user.click(await within(dialog).findByRole("button", { name: "Add schedule" }));
    await waitFor(() =>
      expect(ipc.saveSchedule.mock.lastCall?.[0]).toMatchObject({
        id: null,
        projectId: "jira-pickup",
        toolId: "pickup",
        inputs: { params: { client: "FP_BAU" } },
      }),
    );
  });

  it("schedules a pipeline from the Schedules page", async () => {
    const user = userEvent.setup();
    ipc.listPipelines.mockResolvedValue([
      {
        id: "p1",
        projectId: "jira-pickup",
        file: "~/p1.json",
        def: {
          name: "Pick up a ticket",
          description: null,
          inputs: [{ name: "note", label: "Note", required: false }],
          steps: [],
        },
        version: "1",
        updatedAt: "2026-11-05T10:00:00.000Z",
        problems: [],
      },
    ]);
    renderApp("/schedules");

    await user.click(await screen.findByRole("button", { name: "New schedule" }));
    const picker = await screen.findByRole("dialog", { name: "New schedule" });
    await user.click(within(picker).getByRole("combobox", { name: "Run" }));
    await user.click(await screen.findByRole("option", { name: /Pick up a ticket/ }));
    await user.click(within(picker).getByRole("button", { name: "Continue" }));

    const dialog = await screen.findByRole("dialog", { name: "New schedule" });
    await user.click(within(dialog).getByRole("button", { name: "Add schedule" }));
    await waitFor(() =>
      expect(ipc.saveSchedule.mock.lastCall?.[0]).toMatchObject({
        id: null,
        projectId: "",
        toolId: "",
        pipeline: { id: "p1" },
      }),
    );
  });
});
