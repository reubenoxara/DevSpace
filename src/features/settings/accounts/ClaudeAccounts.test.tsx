import { beforeEach, describe, expect, it, vi } from "vitest";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { ClaudeAccount } from "@/lib/ipc";
import { ipc, resetIpc } from "@/test/ipc-mock";
import { renderApp } from "@/test/render";

vi.mock("@/lib/ipc", () => import("@/test/ipc-mock"));

const TOKEN = "sk-ant-oat01-very-secret-token-wxyz";

function account(overrides: Partial<ClaudeAccount> = {}): ClaudeAccount {
  return {
    name: "work",
    model: "opus",
    effort: "high",
    added: "2026-11-01",
    expiresOn: "2027-11-01",
    expiresSoon: false,
    expired: false,
    failover: true,
    isDefault: false,
    tokenSet: true,
    tokenHint: "••••wxyz",
    pausedUntil: null,
    usedBy: [],
    version: "w1",
    displayPath: "~/Library/Application Support/DevSpace/clients/claude-accounts/work.env",
    ...overrides,
  };
}

function list(accounts: ClaudeAccount[], failover = false) {
  ipc.listClaudeAccounts.mockResolvedValue({
    accounts,
    failover,
    models: [
      { value: "fable", label: "Fable (latest)" },
      { value: "opus", label: "Opus (latest)" },
      { value: "sonnet", label: "Sonnet (latest)" },
      { value: "haiku", label: "Haiku (latest)" },
      { value: "claude-opus-5-5", label: "Opus 5.5" },
    ],
    efforts: ["low", "medium", "high", "xhigh", "max"],
    displayDir: "~/Library/Application Support/DevSpace/clients/claude-accounts",
  });
}

describe("Settings › Claude accounts", () => {
  beforeEach(resetIpc);

  it("lists accounts with their defaults, expiry and pauses, and warns before a token runs out", async () => {
    list([
      account(),
      account({
        name: "home",
        model: null,
        effort: null,
        expiresOn: "2026-11-20",
        expiresSoon: true,
        failover: false,
        pausedUntil: "2026-11-06T15:00:00Z",
        version: "h1",
      }),
      account({ name: "old", expiresOn: "2026-10-01", expiresSoon: true, expired: true }),
    ]);
    renderApp("/settings");

    const table = await screen.findByRole("table", { name: "Claude accounts" });
    const work = within(table).getByRole("row", { name: "work" });
    expect(work).toHaveTextContent("Opus (latest)");
    expect(work).toHaveTextContent("high");
    expect(work).toHaveTextContent("2027-11-01");
    expect(within(work).queryByText("Expires soon")).toBeNull();
    expect(within(work).getByRole("switch", { name: "Use work for fail-over" })).toBeChecked();

    const home = within(table).getByRole("row", { name: "home" });
    expect(within(home).getByText("Expires soon")).toBeInTheDocument();
    expect(within(home).getByText(/Paused until/)).toBeInTheDocument();
    expect(within(home).getByRole("switch", { name: "Use home for fail-over" })).not.toBeChecked();
    expect(within(table).getByRole("row", { name: "old" })).toHaveTextContent("Expired");
  });

  it("adds an account from a pasted token, and never shows the token", async () => {
    const user = userEvent.setup();
    list([]);
    ipc.addClaudeAccount.mockResolvedValue(account({ name: "home" }));
    renderApp("/settings/claude-accounts");

    await user.click((await screen.findAllByRole("button", { name: "Add account" }))[0]!);
    const dialog = screen.getByRole("dialog");
    expect(dialog).toHaveTextContent("Run claude setup-token in your own terminal");
    expect(dialog).toHaveTextContent("DevSpace doesn't run it for you");
    await user.type(within(dialog).getByLabelText("Name"), "home");
    const token = within(dialog).getByLabelText("Token");
    expect(token).toHaveAttribute("type", "password");
    await user.type(token, TOKEN);
    await user.click(within(dialog).getByRole("button", { name: "Add account" }));
    expect(ipc.addClaudeAccount).toHaveBeenCalledWith("home", TOKEN);
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(document.body).not.toHaveTextContent(TOKEN);
  });

  it("saves a model and effort, and replaces a token from an empty password field", async () => {
    const user = userEvent.setup();
    list([account()]);
    ipc.saveClaudeAccount.mockResolvedValue(account({ model: "sonnet", version: "w2" }));
    renderApp("/settings/claude-accounts");

    await user.click(await screen.findByRole("button", { name: "Edit work" }));
    const dialog = screen.getByRole("dialog");
    expect(within(dialog).getByLabelText("work's token is set")).toHaveTextContent("••••wxyz");
    const model = within(dialog).getByRole("combobox", { name: "Model" });
    expect(model).toHaveTextContent("Opus (latest)");
    await user.click(model);
    await user.click(await screen.findByRole("option", { name: "Sonnet (latest)" }));
    await user.click(within(dialog).getByRole("combobox", { name: "Effort" }));
    await user.click(await screen.findByRole("option", { name: "Default" }));
    await user.click(within(dialog).getByRole("button", { name: "Replace" }));
    const token = within(dialog).getByLabelText("New token");
    expect(token).toHaveAttribute("type", "password");
    expect(token).toHaveValue("");
    await user.type(token, TOKEN);
    await user.click(within(dialog).getByRole("button", { name: "Save" }));
    expect(ipc.saveClaudeAccount).toHaveBeenCalledWith("work", "w1", {
      model: "sonnet",
      effort: "",
      token: TOKEN,
    });
  });

  it("sets the default account, and marks it in the table", async () => {
    const user = userEvent.setup();
    list([account(), account({ name: "home", isDefault: true, version: "h1" })]);
    ipc.setClaudeDefaultAccount.mockResolvedValue({
      accounts: [account({ isDefault: true }), account({ name: "home", version: "h1" })],
      failover: false,
      models: [],
      efforts: [],
      displayDir: "~",
    });
    renderApp("/settings/claude-accounts");

    const picker = await screen.findByRole("combobox", { name: "Default account" });
    expect(picker).toHaveTextContent("home");
    const table = screen.getByRole("table", { name: "Claude accounts" });
    expect(within(table).getByRole("row", { name: "home" })).toHaveTextContent("Default");
    expect(within(table).getByRole("row", { name: "work" })).not.toHaveTextContent("Default");

    await user.click(picker);
    await user.click(await screen.findByRole("option", { name: "Claude Code's own login" }));
    expect(ipc.setClaudeDefaultAccount).toHaveBeenCalledWith(null);
    await user.click(picker);
    await user.click(await screen.findByRole("option", { name: "work" }));
    expect(ipc.setClaudeDefaultAccount).toHaveBeenLastCalledWith("work");
  });

  it("turns fail-over on, and an account's own switch off", async () => {
    const user = userEvent.setup();
    list([account()]);
    ipc.saveClaudeAccount.mockResolvedValue(account({ failover: false, version: "w2" }));
    renderApp("/settings/claude-accounts");

    const toggle = await screen.findByRole("switch", { name: "Fail-over" });
    expect(toggle).not.toBeChecked();
    expect(screen.getByText(/queued runs move to another account that has room/)).toBeVisible();
    await user.click(toggle);
    expect(ipc.setClaudeFailover).toHaveBeenCalledWith(true);

    await user.click(screen.getByRole("switch", { name: "Use work for fail-over" }));
    expect(ipc.saveClaudeAccount).toHaveBeenCalledWith("work", "w1", { failover: false });
  });

  it("asks before removing an account, and says who still names it", async () => {
    const user = userEvent.setup();
    list([account({ usedBy: ["Chill"] })]);
    renderApp("/settings/claude-accounts");

    await user.click(await screen.findByRole("button", { name: "Remove work" }));
    const dialog = screen.getByRole("dialog");
    expect(dialog).toHaveTextContent("Remove work?");
    expect(dialog).toHaveTextContent("Chill names it as its account");
    expect(ipc.removeClaudeAccount).not.toHaveBeenCalled();
    await user.click(within(dialog).getByRole("button", { name: "Remove" }));
    expect(ipc.removeClaudeAccount).toHaveBeenCalledWith("work");
  });

  it("warns when renaming that clients naming it aren't changed", async () => {
    const user = userEvent.setup();
    list([account({ usedBy: ["Chill", "FP_BAU"] })]);
    ipc.renameClaudeAccount.mockResolvedValue(account({ name: "office" }));
    renderApp("/settings/claude-accounts");

    await user.click(await screen.findByRole("button", { name: "Rename work" }));
    const dialog = screen.getByRole("dialog");
    expect(dialog).toHaveTextContent("Chill, FP_BAU name it as their account, and aren't changed");
    const name = within(dialog).getByLabelText("New name");
    await user.clear(name);
    await user.type(name, "office");
    await user.click(within(dialog).getByRole("button", { name: "Rename" }));
    expect(ipc.renameClaudeAccount).toHaveBeenCalledWith("work", "office");
  });
});
