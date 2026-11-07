import { beforeEach, describe, expect, it, vi } from "vitest";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { ConnectorSettings, EnvVar, SourcedVar } from "@/lib/ipc";
import { ipc, resetIpc } from "@/test/ipc-mock";
import { renderApp } from "@/test/render";

vi.mock("@/lib/ipc", () => import("@/test/ipc-mock"));

const login = (
  key: string,
  value: string | null,
  from: SourcedVar["from"],
  extra: Partial<EnvVar> = {},
): SourcedVar => ({
  key,
  value,
  secret: false,
  hint: null,
  empty: value === "",
  comment: null,
  from,
  fromName: null,
  ...extra,
});

const jira: ConnectorSettings = {
  id: "jira",
  name: "Jira",
  description: "Tickets, searches and attachments.",
  login: "Your Jira email and API token, used on every client's site.",
  reads: [
    {
      id: "jiraIssue",
      label: "Issues",
      description: "One issue with its comments.",
      before: "The ticket the run names.",
    },
  ],
  loginKeys: [
    login("JIRA_EMAIL", "me@example.com", "logins"),
    login("JIRA_API_TOKEN", null, "logins", { secret: true, hint: "••••a1b2" }),
  ],
  loginSet: true,
  loginsVersion: "l1",
  repos: [
    {
      repo: "Chill_Backend",
      client: "Chill",
      ready: true,
      missing: [],
      keys: [
        { key: "JIRA_URL", from: "client" },
        { key: "JIRA_EMAIL", from: "logins" },
        { key: "JIRA_PROJECT", from: "repo" },
      ],
    },
    {
      repo: "FP_BAU",
      client: "FP",
      ready: false,
      missing: ["JIRA_PROJECT"],
      keys: [
        { key: "JIRA_URL", from: "client" },
        { key: "JIRA_EMAIL", from: "logins" },
        { key: "JIRA_PROJECT", from: null },
      ],
    },
  ],
  otherRepos: [{ repo: "FP_1P", client: "FP" }],
};

const figma: ConnectorSettings = {
  id: "figma",
  name: "Figma",
  description: "Figma files and frames.",
  login: "Your Figma token, for every client.",
  reads: [],
  loginKeys: [login("FIGMA_TOKEN", null, null, { secret: true, empty: true })],
  loginSet: false,
  loginsVersion: "l1",
  repos: [],
  otherRepos: [],
};

describe("Settings › Connectors", () => {
  beforeEach(() => {
    resetIpc();
    ipc.connectorSettings.mockResolvedValue([jira, figma]);
  });

  it("lists each service with whether your login is set and how many repos it's connected to", async () => {
    renderApp("/settings");

    const card = await screen.findByRole("region", { name: "Connectors" });
    const jiraRow = await within(card).findByRole("link", { name: "Jira" });
    expect(jiraRow).toHaveAttribute("href", "/settings/connectors/jira");
    expect(jiraRow).toHaveTextContent("Login set");
    expect(jiraRow).toHaveTextContent("2 repos");
    expect(within(card).getByRole("link", { name: "Figma" })).toHaveTextContent("Login missing");
  });

  it("shows a login's secret only as its hint, the reads, and where each repo's settings come from", async () => {
    renderApp("/settings/connectors/jira");

    const form = await screen.findByRole("table", { name: "Jira login" });
    expect(within(form).getByRole("textbox", { name: "JIRA_EMAIL" })).toHaveValue("me@example.com");
    expect(within(form).getByLabelText("JIRA_API_TOKEN is set")).toHaveTextContent("••••a1b2");
    expect(screen.getByRole("region", { name: "Reads" })).toHaveTextContent(
      "Before the run: The ticket the run names.",
    );

    const chill = screen.getByRole("listitem", { name: "Chill_Backend" });
    expect(chill).toHaveTextContent("Chill › Chill_Backend");
    const sources = within(chill).getByRole("list", {
      name: "Where Chill_Backend's settings come from",
    });
    expect(sources).toHaveTextContent("JIRA_URLFrom Chill");
    expect(sources).toHaveTextContent("JIRA_EMAILFrom Logins");
    expect(sources).toHaveTextContent("JIRA_PROJECTIts own");

    const fp = screen.getByRole("listitem", { name: "FP_BAU" });
    expect(fp).toHaveTextContent("Needs JIRA_PROJECT");
    expect(fp).toHaveTextContent("JIRA_PROJECTNot set");
  });

  it("tests a read with a repo's settings", async () => {
    const user = userEvent.setup();
    ipc.testClientConnector.mockResolvedValue("Signed in to Jira as Someone.");
    renderApp("/settings/connectors/jira");

    const fp = await screen.findByRole("listitem", { name: "FP_BAU" });
    expect(within(fp).getByRole("button", { name: "Test FP_BAU" })).toBeDisabled();
    const chill = screen.getByRole("listitem", { name: "Chill_Backend" });
    await user.click(within(chill).getByRole("button", { name: "Test Chill_Backend" }));
    expect(ipc.testClientConnector).toHaveBeenCalledWith("Chill_Backend", "jira");
    expect(await within(chill).findByText("Signed in to Jira as Someone.")).toBeInTheDocument();
  });

  it("lists only connected repos, and adds it to another from the repo's page", async () => {
    const user = userEvent.setup();
    const { router } = renderApp("/settings/connectors/jira");

    const repos = await screen.findByRole("region", { name: "Repos" });
    expect(within(repos).queryByRole("listitem", { name: "FP_1P" })).not.toBeInTheDocument();
    await user.click(within(repos).getByRole("button", { name: "Add to a repo" }));
    await user.click(await screen.findByRole("menuitem", { name: /FP_1P/ }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/settings/clients/FP/FP_1P"));
    expect(router.state.location.search).toBe("?connect=jira");
  });

  it("saves a missing login from an empty password field", async () => {
    const user = userEvent.setup();
    ipc.saveLogins.mockResolvedValue({
      kind: "logins",
      name: null,
      client: null,
      version: "l2",
      exists: true,
      displayPath: "~/Library/Application Support/DevSpace/clients/logins.env",
      vars: [],
      inherited: [],
      groups: [],
      connectors: [],
      repos: [],
    });
    renderApp("/settings/connectors/figma");

    const form = await screen.findByRole("table", { name: "Figma login" });
    expect(within(form).getByLabelText("FIGMA_TOKEN is empty")).toHaveTextContent("Not set");
    const save = screen.getByRole("button", { name: "Save" });
    expect(save).toBeDisabled();
    await user.click(within(form).getByRole("button", { name: "Set" }));
    const field = within(form).getByLabelText("New FIGMA_TOKEN");
    expect(field).toHaveAttribute("type", "password");
    await user.type(field, "figd_new");
    await user.click(save);
    await waitFor(() =>
      expect(ipc.saveLogins).toHaveBeenCalledWith("l1", [
        { kind: "set", key: "FIGMA_TOKEN", value: "figd_new" },
      ]),
    );
  });
});
