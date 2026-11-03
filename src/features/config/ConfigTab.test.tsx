import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { ConfigFileInfo, DotenvView } from "@/lib/ipc";
import { makeManifest, makeProject } from "@/test/fixtures";
import { IpcError, ipc, resetIpc } from "@/test/ipc-mock";
import { renderApp } from "@/test/render";

vi.mock("@/lib/ipc", () => import("@/test/ipc-mock"));
vi.mock("@/features/config/CodeEditor", () => import("@/test/code-editor-mock"));

const URL = "/tools/jira-pickup/pickup?tab=config";

function file(overrides: Partial<ConfigFileInfo>): ConfigFileInfo {
  return {
    id: "env",
    entry: 0,
    label: "Shared defaults",
    format: "dotenv",
    name: "env",
    client: null,
    displayPath: "~/Workspace/oxara/Agents/jira-pickup/env",
    exists: true,
    mode: 0o600,
    openToOthers: false,
    ...overrides,
  };
}

const fpBau = file({
  id: "clients/FP_BAU.env",
  entry: 1,
  label: "Client settings",
  name: "FP_BAU.env",
  client: "FP_BAU",
  displayPath: "~/Workspace/oxara/Agents/jira-pickup/clients/FP_BAU.env",
});
const settings = file({
  id: "settings.json",
  entry: 2,
  label: "Settings",
  format: "json",
  name: "settings.json",
  mode: 0o644,
  openToOthers: true,
});

function dotenv(overrides: Partial<DotenvView> = {}): DotenvView {
  return {
    file: fpBau,
    version: "1.0-120",
    vars: [
      {
        key: "JIRA_EMAIL",
        value: "me@example.com",
        secret: false,
        hint: null,
        empty: false,
        comment: "Your Atlassian login",
      },
      {
        key: "JIRA_API_TOKEN",
        value: null,
        secret: true,
        hint: "••••9f2c",
        empty: false,
        comment: null,
      },
      {
        key: "REPO_DIR",
        value: "~/repos/fp",
        secret: false,
        hint: null,
        empty: false,
        comment: null,
      },
    ],
    ...overrides,
  };
}

describe("Config tab", () => {
  beforeEach(() => {
    resetIpc();
    ipc.listProjects.mockResolvedValue([
      makeProject({
        manifest: makeManifest({
          configFiles: [
            { path: "env", label: "Shared defaults", format: "dotenv" },
            { path: "clients/*.env", label: "Client settings", format: "dotenv" },
            { path: "settings.json", label: "Settings", format: "json" },
          ],
        }),
      }),
    ]);
    ipc.listConfigFiles.mockResolvedValue({
      entries: [
        { label: "Shared defaults", path: "env", format: "dotenv", canAddClient: false },
        { label: "Client settings", path: "clients/*.env", format: "dotenv", canAddClient: true },
        { label: "Settings", path: "settings.json", format: "json", canAddClient: false },
      ],
      files: [file({}), fpBau, settings],
    });
    ipc.readDotenv.mockResolvedValue(dotenv());
  });

  it("shows a secret only as its hint and replaces it", async () => {
    const user = userEvent.setup();
    ipc.saveDotenv.mockResolvedValue(dotenv({ version: "2.0-130" }));
    renderApp(`${URL}&file=clients/FP_BAU.env`);

    expect(await screen.findByText("••••9f2c")).toBeInTheDocument();
    expect(ipc.readDotenv).toHaveBeenCalledWith("jira-pickup", "clients/FP_BAU.env");
    expect(screen.getByRole("textbox", { name: "JIRA_EMAIL" })).toHaveValue("me@example.com");
    expect(screen.queryByRole("textbox", { name: "JIRA_API_TOKEN" })).not.toBeInTheDocument();
    expect(screen.getByText("Your Atlassian login")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Replace" }));
    const field = screen.getByLabelText("New JIRA_API_TOKEN");
    expect(field).toHaveAttribute("type", "password");
    expect(field).toHaveValue("");
    await user.type(field, "ATATT-new-token");
    await user.click(screen.getByRole("button", { name: "Save" }));

    expect(ipc.saveDotenv).toHaveBeenCalledWith("jira-pickup", "clients/FP_BAU.env", "1.0-120", [
      { kind: "set", key: "JIRA_API_TOKEN", value: "ATATT-new-token" },
    ]);
    expect(await screen.findByText("Saved FP_BAU.env")).toBeInTheDocument();
    // The saved file comes back as a fresh form with the hint again.
    expect(await screen.findByRole("button", { name: "Replace" })).toBeInTheDocument();
  });

  it("edits, removes and adds variables in one save", async () => {
    const user = userEvent.setup();
    ipc.saveDotenv.mockResolvedValue(dotenv({ version: "2" }));
    renderApp(`${URL}&file=clients/FP_BAU.env`);

    const email = await screen.findByRole("textbox", { name: "JIRA_EMAIL" });
    await user.clear(email);
    await user.type(email, "you@example.com");
    await user.click(screen.getByRole("button", { name: "Remove REPO_DIR" }));
    expect(screen.getByText("Removed when you save")).toBeInTheDocument();

    const add = screen.getByRole("form", { name: "Add a variable" });
    await user.type(within(add).getByLabelText("New variable name"), "JIRA_EMAIL");
    expect(within(add).getByText("JIRA_EMAIL is already in this file.")).toBeInTheDocument();
    await user.clear(within(add).getByLabelText("New variable name"));
    await user.type(within(add).getByLabelText("New variable name"), "MAX");
    await user.type(within(add).getByLabelText("New variable value"), "2");
    await user.click(within(add).getByRole("button", { name: "Add" }));

    expect(screen.getByText("3 unsaved changes")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Save" }));
    expect(ipc.saveDotenv).toHaveBeenCalledWith("jira-pickup", "clients/FP_BAU.env", "1.0-120", [
      { kind: "set", key: "JIRA_EMAIL", value: "you@example.com" },
      { kind: "remove", key: "REPO_DIR" },
      { kind: "set", key: "MAX", value: "2" },
    ]);
  });

  it("warns when others can read the file and makes it private", async () => {
    const user = userEvent.setup();
    const open = { ...fpBau, mode: 0o644, openToOthers: true };
    ipc.readDotenv.mockResolvedValue(dotenv({ file: open }));
    ipc.makeConfigPrivate.mockResolvedValue({ ...fpBau });
    renderApp(`${URL}&file=clients/FP_BAU.env`);

    expect(await screen.findByRole("alert")).toHaveTextContent("mode 644");
    await user.click(screen.getByRole("button", { name: "Make private" }));

    expect(ipc.makeConfigPrivate).toHaveBeenCalledWith("jira-pickup", "clients/FP_BAU.env");
    expect(await screen.findByText("FP_BAU.env is now private (600)")).toBeInTheDocument();
  });

  it("asks to reload when the file changed on disk", async () => {
    const user = userEvent.setup();
    ipc.saveDotenv.mockRejectedValue(
      new IpcError({ kind: "conflict", message: "FP_BAU.env changed on disk" }),
    );
    renderApp(`${URL}&file=clients/FP_BAU.env`);

    await user.click(await screen.findByRole("button", { name: "Remove REPO_DIR" }));
    await user.click(screen.getByRole("button", { name: "Save" }));

    expect(await screen.findByRole("alert")).toHaveTextContent("changed on disk");
    expect(screen.getByRole("button", { name: "Save" })).toBeDisabled();
    ipc.readDotenv.mockResolvedValue(dotenv({ version: "3" }));
    await user.click(screen.getByRole("button", { name: "Reload" }));

    await waitFor(() => expect(screen.queryByRole("alert")).not.toBeInTheDocument());
    expect(screen.queryByText("Removed when you save")).not.toBeInTheDocument();
  });

  it("adds a client from the client files' pattern", async () => {
    const user = userEvent.setup();
    const fp1p = { ...fpBau, id: "clients/FP_1P.env", name: "FP_1P.env", client: "FP_1P" };
    ipc.newClientFile.mockResolvedValue(fp1p);
    const { router } = renderApp(URL);

    const clients = await screen.findByRole("region", { name: "Client settings" });
    await user.click(within(clients).getByRole("button", { name: "New client" }));
    const dialog = await screen.findByRole("dialog", { name: "New client" });
    await user.type(within(dialog).getByLabelText("Name"), "FP_1P");
    expect(dialog).toHaveTextContent("clients/FP_1P.env");
    await user.click(within(dialog).getByRole("button", { name: "Create" }));

    expect(ipc.newClientFile).toHaveBeenCalledWith("jira-pickup", 1, "FP_1P");
    await waitFor(() => expect(router.state.location.search).toContain("file=clients%2FFP_1P.env"));
  });

  it("edits JSON, and only saves it when it's valid", async () => {
    const user = userEvent.setup();
    ipc.readJsonConfig.mockResolvedValue({
      file: settings,
      version: "1",
      text: '{ "model": "opus" }\n',
      secretKeys: [],
    });
    ipc.saveJsonConfig.mockResolvedValue({
      file: settings,
      version: "2",
      text: "{}",
      secretKeys: [],
    });
    renderApp(`${URL}&file=settings.json`);

    const editor = await screen.findByRole("textbox", { name: "settings.json" });
    // Others reading a JSON settings file isn't flagged.
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    fireEvent.change(editor, { target: { value: '{ "model": ' } });
    expect(screen.getByRole("button", { name: "Save" })).toBeDisabled();

    fireEvent.change(editor, { target: { value: '{ "model": "sonnet" }\n' } });
    await user.click(screen.getByRole("button", { name: "Save" }));
    expect(ipc.saveJsonConfig).toHaveBeenCalledWith(
      "jira-pickup",
      "settings.json",
      "1",
      '{ "model": "sonnet" }\n',
    );
  });

  it("won't show a JSON file that holds secrets", async () => {
    ipc.readJsonConfig.mockResolvedValue({
      file: settings,
      version: "1",
      text: null,
      secretKeys: ["oauthToken"],
    });
    renderApp(`${URL}&file=settings.json`);

    expect(await screen.findByText("This file holds secrets")).toBeInTheDocument();
    expect(screen.getByText(/"oauthToken"/)).toBeInTheDocument();
    expect(screen.queryByRole("textbox", { name: "settings.json" })).not.toBeInTheDocument();
  });

  it("isn't shown for projects without config files", async () => {
    ipc.listProjects.mockResolvedValue([makeProject()]);
    renderApp(URL);

    expect(await screen.findByRole("tab", { name: "Overview" })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    expect(screen.queryByRole("tab", { name: "Config" })).not.toBeInTheDocument();
  });
});
