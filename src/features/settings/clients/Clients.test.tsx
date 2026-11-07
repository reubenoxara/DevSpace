import { beforeEach, describe, expect, it, vi } from "vitest";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type {
  ClientList,
  ClientView,
  ConnectorStatus,
  EnvVar,
  GroupingPlan,
  ImportKey,
  ImportPlan,
  KeyGroup,
  RepoSummary,
  SourcedVar,
} from "@/lib/ipc";
import { IpcError, ipc, resetIpc } from "@/test/ipc-mock";
import { renderApp } from "@/test/render";

vi.mock("@/lib/ipc", () => import("@/test/ipc-mock"));

const known = (key: string, secret = false) => ({ key, description: `What ${key} is`, secret });

/** The services; those in `ready` are connected and set up. */
const connectors = (ready: string[], connected: string[] = ready): ConnectorStatus[] =>
  (
    [
      [
        "jira",
        "Jira",
        ["JIRA_URL", "JIRA_EMAIL", "JIRA_API_TOKEN"],
        ["JIRA_PROJECT"],
        ["JIRA_URL"],
      ],
      ["github", "GitHub", ["REPO_DIR"], [], []],
      ["figma", "Figma", ["FIGMA_TOKEN"], [], []],
      [
        "sigrid",
        "Sigrid",
        ["SIGRID_TOKEN", "SIGRID_CUSTOMER", "SIGRID_SYSTEM"],
        ["SIGRID_SYSTEM", "SIGRID_SUBSYSTEM"],
        ["SIGRID_CUSTOMER"],
      ],
    ] as const
  ).map(([service, name, keys, repoKeys, clientKeys]) => ({
    service,
    name,
    connected: connected.includes(service),
    ready: ready.includes(service),
    missing: ready.includes(service) ? [] : [...keys],
    repoKeys: repoKeys.map((k) => known(k)),
    clientKeys: clientKeys.map((k) => known(k)),
    detail: ready.includes(service) && service === "jira" ? "chill.atlassian.net · CHB" : null,
  }));

const repoGroups: KeyGroup[] = [
  {
    id: "jira",
    label: "Jira",
    keys: [{ key: "JIRA_PROJECT", description: "The project key", secret: false }],
    service: "jira",
  },
  {
    id: "repository",
    label: "Repository",
    keys: [
      { key: "REPO_DIR", description: "Where the repo is", secret: false },
      { key: "DATABASE_URL", description: "Staging, read-only", secret: true },
    ],
    service: null,
  },
];

const clientGroups: KeyGroup[] = [
  {
    id: "jira",
    label: "Jira",
    keys: [{ key: "JIRA_URL", description: "The site", secret: false }],
    service: "jira",
  },
  {
    id: "claude",
    label: "Claude",
    keys: [{ key: "CLAUDE_ACCOUNT", description: "Its repos' account", secret: false }],
    service: null,
  },
];

const v = (key: string, value: string | null, extra: Partial<EnvVar> = {}): EnvVar => ({
  key,
  value,
  secret: false,
  hint: null,
  empty: value === "",
  comment: null,
  ...extra,
});

const from = (
  variable: EnvVar,
  source: SourcedVar["from"],
  fromName: string | null = null,
): SourcedVar => ({ ...variable, from: source, fromName });

const repo = (name: string, client: string | null, extra: Partial<RepoSummary> = {}) => ({
  name,
  client,
  jiraProject: null,
  repo: null,
  account: null,
  connectors: connectors([]),
  ...extra,
});

function makeList(overrides: Partial<ClientList> = {}): ClientList {
  return {
    clients: [
      {
        name: "Chill",
        set: 2,
        account: "work",
        repos: [
          repo("Chill_Backend", "Chill", {
            jiraProject: "CHB",
            repo: "~/src/chill-backend",
            account: "work",
            connectors: connectors(["jira", "github"]),
          }),
          repo("Chill_Frontend", "Chill"),
        ],
      },
      { name: "FP", set: 0, account: null, repos: [] },
    ],
    legacy: [],
    groupingNeeded: false,
    logins: [{ service: "jira", name: "Jira", set: true, missing: [] }],
    displayDir: "~/Library/Application Support/DevSpace/clients",
    ...overrides,
  };
}

function repoView(overrides: Partial<ClientView> = {}): ClientView {
  return {
    kind: "repo",
    name: "Chill_Backend",
    client: "Chill",
    repos: [],
    version: "v1",
    exists: true,
    displayPath: "~/Library/Application Support/DevSpace/clients/Chill/Chill_Backend.env",
    vars: [
      v("JIRA_PROJECT", "CHB"),
      v("DATABASE_URL", null, { secret: true, hint: "••••db42" }),
      v("MAX_TURNS", "40"),
    ],
    inherited: [
      from(v("JIRA_URL", "https://chill.atlassian.net"), "client", "Chill"),
      from(v("JIRA_API_TOKEN", null, { secret: true, hint: "••••a1b2" }), "logins"),
      from(v("REPO_DIR", "~/src/chill"), "client", "Chill"),
      from(v("CLAUDE_ACCOUNT", "work"), "client", "Chill"),
    ],
    groups: repoGroups,
    connectors: connectors(["jira", "github"]),
    ...overrides,
  };
}

function clientView(overrides: Partial<ClientView> = {}): ClientView {
  return {
    kind: "client",
    name: "Chill",
    client: null,
    repos: makeList().clients[0]!.repos,
    version: "c1",
    exists: true,
    displayPath: "~/Library/Application Support/DevSpace/clients/Chill/client.env",
    vars: [v("JIRA_URL", "https://chill.atlassian.net"), v("CLAUDE_ACCOUNT", "work")],
    inherited: [from(v("JIRA_EMAIL", "me@example.com"), "logins")],
    groups: clientGroups,
    connectors: connectors(["jira"]),
    ...overrides,
  };
}

describe("Settings › Clients", () => {
  beforeEach(resetIpc);

  it("lists clients with their repos and what isn't secret about them", async () => {
    ipc.listClients.mockResolvedValue(
      makeList({ legacy: [repo("OLD_ONE", null, { jiraProject: "OLD" })] }),
    );
    renderApp("/settings");

    const table = await screen.findByRole("table", { name: "Clients" });
    const rows = within(table).getAllByRole("row");
    expect(rows[1]).toHaveTextContent("Chill");
    expect(rows[1]).toHaveTextContent("2 repos");
    expect(rows[1]).toHaveTextContent("work");
    expect(within(rows[2]!).getByRole("link", { name: "Chill_Backend" })).toHaveAttribute(
      "href",
      "/settings/clients/Chill/Chill_Backend",
    );
    expect(rows[2]).toHaveTextContent("CHB");
    expect(rows[2]).toHaveTextContent("~/src/chill-backend");
    expect(within(rows[2]!).getByLabelText("Chill_Backend's connectors")).toHaveTextContent(
      "JiraGitHub",
    );
    expect(rows[4]).toHaveTextContent("FP");
    expect(rows[4]).toHaveTextContent("No repos yet");
    expect(rows[5]).toHaveTextContent("Not in a client yet");
    expect(within(rows[6]!).getByRole("link", { name: "OLD_ONE" })).toHaveAttribute(
      "href",
      "/settings/clients/OLD_ONE",
    );
    // No banner unless the flat files are still there.
    expect(screen.queryByRole("link", { name: "Group into clients" })).toBeNull();
  });

  it("asks to group the flat files while they're there", async () => {
    ipc.listClients.mockResolvedValue(
      makeList({ clients: [], legacy: [repo("FP_BAU", null)], groupingNeeded: true }),
    );
    renderApp("/settings");

    expect(await screen.findByText(/still in the old flat layout/)).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Group into clients" })).toHaveAttribute(
      "href",
      "/settings/clients/group",
    );
  });

  it("says when there are no clients yet", async () => {
    renderApp("/settings");
    expect(await screen.findByText("No clients yet")).toBeInTheDocument();
  });

  it("adds a client and opens its page", async () => {
    const user = userEvent.setup();
    ipc.newClient.mockResolvedValue(clientView({ name: "Gamma", repos: [], vars: [] }));
    const { router } = renderApp("/settings");

    await user.click(await screen.findByRole("button", { name: "New client" }));
    await user.type(screen.getByLabelText("Name"), "logins");
    expect(screen.getByText(/one of the store's own names/)).toBeInTheDocument();
    await user.clear(screen.getByLabelText("Name"));
    await user.type(screen.getByLabelText("Name"), "Gamma");
    await user.click(screen.getByRole("button", { name: "Create" }));
    expect(ipc.newClient).toHaveBeenCalledWith("Gamma");
    await waitFor(() => expect(router.state.location.pathname).toBe("/settings/clients/Gamma"));
  });

  it("sends the old shared settings' page to Connectors", async () => {
    const { router } = renderApp("/settings/clients/shared");
    await waitFor(() => expect(router.state.location.pathname).toBe("/settings/connectors"));
  });
});

describe("A client's page", () => {
  beforeEach(() => {
    resetIpc();
    ipc.listClients.mockResolvedValue(makeList());
  });

  it("shows its repos and its own values, and won't delete while it has repos", async () => {
    ipc.readClient.mockResolvedValue(clientView());
    renderApp("/settings/clients/Chill");

    const repos = await screen.findByRole("table", { name: "Chill's repos" });
    expect(within(repos).getByRole("link", { name: "Chill_Backend" })).toHaveAttribute(
      "href",
      "/settings/clients/Chill/Chill_Backend",
    );
    expect(ipc.readClient).toHaveBeenCalledWith("Chill");
    expect(screen.getByRole("button", { name: "Delete" })).toBeDisabled();
    // Its own settings, but not its connectors' or your logins.
    expect(screen.getByRole("table", { name: "Claude settings" })).toBeInTheDocument();
    expect(screen.queryByRole("textbox", { name: "JIRA_URL" })).not.toBeInTheDocument();
    expect(screen.queryByRole("table", { name: "Inherited settings" })).not.toBeInTheDocument();
    expect(screen.queryByText("JIRA_EMAIL")).not.toBeInTheDocument();
  });

  it("shows the connectors its repos use, with the settings they share", async () => {
    const user = userEvent.setup();
    ipc.readClient.mockResolvedValue(clientView());
    ipc.saveClient.mockResolvedValue(clientView({ version: "c2" }));
    renderApp("/settings/clients/Chill");

    const section = await screen.findByRole("region", { name: "Connectors" });
    const jira = within(section).getByRole("listitem", { name: "Jira" });
    expect(within(jira).getByRole("link", { name: "Chill_Backend" })).toHaveAttribute(
      "href",
      "/settings/clients/Chill/Chill_Backend",
    );
    expect(jira).toHaveTextContent("JIRA_URLhttps://chill.atlassian.net");
    expect(within(section).getByRole("listitem", { name: "GitHub" })).toBeInTheDocument();
    // Nothing of Chill's is connected to Sigrid.
    expect(within(section).queryByRole("listitem", { name: "Sigrid" })).not.toBeInTheDocument();

    await user.click(within(jira).getByRole("button", { name: "Edit Jira" }));
    const dialog = await screen.findByRole("dialog", { name: "Jira for Chill" });
    const site = within(dialog).getByLabelText("JIRA_URL");
    await user.clear(site);
    await user.type(site, "https://chill2.atlassian.net");
    await user.click(within(dialog).getByRole("button", { name: "Save" }));
    expect(ipc.saveClient).toHaveBeenCalledWith("Chill", "c1", [
      { kind: "set", key: "JIRA_URL", value: "https://chill2.atlassian.net" },
    ]);
  });

  it("adds a repo under it and opens the repo's page", async () => {
    const user = userEvent.setup();
    ipc.readClient.mockResolvedValue(clientView());
    ipc.newRepo.mockResolvedValue(repoView({ name: "Chill_Admin", vars: [] }));
    ipc.readRepo.mockResolvedValue(repoView({ name: "Chill_Admin", vars: [] }));
    const { router } = renderApp("/settings/clients/Chill");

    await user.click(await screen.findByRole("button", { name: "New repo" }));
    await user.type(screen.getByLabelText("Name"), "Chill_Admin");
    await user.click(screen.getByRole("button", { name: "Create" }));
    expect(ipc.newRepo).toHaveBeenCalledWith("Chill", "Chill_Admin");
    await waitFor(() =>
      expect(router.state.location.pathname).toBe("/settings/clients/Chill/Chill_Admin"),
    );
  });

  it("moves a client with no repos to the Trash", async () => {
    const user = userEvent.setup();
    ipc.readClient.mockResolvedValue(clientView({ name: "FP", repos: [] }));
    const { router } = renderApp("/settings/clients/FP");

    await user.click(await screen.findByRole("button", { name: "Delete" }));
    await user.click(screen.getByRole("button", { name: "Move to the Trash" }));
    expect(ipc.deleteClient).toHaveBeenCalledWith("FP");
    await waitFor(() => expect(router.state.location.pathname).toBe("/settings"));
  });
});

describe("A repo's page", () => {
  beforeEach(() => {
    resetIpc();
    ipc.listClients.mockResolvedValue(makeList());
  });

  it("marks what it gets from its client and your logins, and shows secrets only as hints", async () => {
    ipc.readRepo.mockResolvedValue(repoView());
    renderApp("/settings/clients/Chill/Chill_Backend");

    // A known key it doesn't set: the client's value, marked.
    const repository = await screen.findByRole("table", { name: "Repository settings" });
    expect(ipc.readRepo).toHaveBeenCalledWith("Chill_Backend");
    expect(screen.getByRole("navigation", { name: "Breadcrumb" })).toHaveTextContent(
      "DevSpace/Settings/Chill/Chill_Backend",
    );
    expect(within(repository).getByRole("textbox", { name: "REPO_DIR" })).toHaveAttribute(
      "placeholder",
      "From Chill",
    );
    expect(repository).toHaveTextContent("~/src/chill");

    // Its own secret: a hint, never a value.
    expect(within(repository).getByLabelText("DATABASE_URL is set")).toHaveTextContent("••••db42");

    // Keys of other levels it gets from elsewhere, but not its connectors'
    // settings or your logins: those are with the connectors.
    const inherited = screen.getByRole("table", { name: "Inherited settings" });
    const rows = within(inherited).getAllByRole("row");
    expect(rows).toHaveLength(1);
    expect(rows[0]).toHaveTextContent("CLAUDE_ACCOUNT");
    expect(rows[0]).toHaveTextContent("From Chill");
    expect(inherited).not.toHaveTextContent("JIRA_URL");
    expect(inherited).not.toHaveTextContent("JIRA_API_TOKEN");
  });

  it("replaces a secret from an empty password field", async () => {
    const user = userEvent.setup();
    ipc.readRepo.mockResolvedValue(repoView());
    ipc.saveRepo.mockResolvedValue(repoView({ version: "v2" }));
    renderApp("/settings/clients/Chill/Chill_Backend");

    const repository = await screen.findByRole("table", { name: "Repository settings" });
    await user.click(within(repository).getByRole("button", { name: "Replace" }));
    const field = within(repository).getByLabelText("New DATABASE_URL");
    expect(field).toHaveAttribute("type", "password");
    expect(field).toHaveValue("");
    await user.type(field, "postgres://new");
    await user.click(screen.getByRole("button", { name: "Save" }));
    expect(ipc.saveRepo).toHaveBeenCalledWith("Chill_Backend", "v1", [
      { kind: "set", key: "DATABASE_URL", value: "postgres://new" },
    ]);
  });

  it("overrides an inherited value with its own", async () => {
    const user = userEvent.setup();
    ipc.readRepo.mockResolvedValue(repoView());
    ipc.saveRepo.mockResolvedValue(repoView({ version: "v2" }));
    renderApp("/settings/clients/Chill/Chill_Backend");

    await user.click(await screen.findByRole("button", { name: "Override CLAUDE_ACCOUNT" }));
    await user.type(screen.getByRole("textbox", { name: "CLAUDE_ACCOUNT" }), "personal");
    await user.click(screen.getByRole("button", { name: "Save" }));
    expect(ipc.saveRepo).toHaveBeenCalledWith("Chill_Backend", "v1", [
      { kind: "set", key: "CLAUDE_ACCOUNT", value: "personal" },
    ]);
  });

  it("moves it to another client", async () => {
    const user = userEvent.setup();
    ipc.readRepo.mockResolvedValue(repoView());
    ipc.moveRepo.mockResolvedValue(repoView({ client: "FP" }));
    const { router } = renderApp("/settings/clients/Chill/Chill_Backend");

    await user.click(await screen.findByRole("button", { name: "Move" }));
    const dialog = screen.getByRole("dialog");
    await user.click(within(dialog).getByRole("combobox", { name: "Client" }));
    // Its own client isn't offered.
    expect(screen.queryByRole("option", { name: "Chill" })).toBeNull();
    await user.click(await screen.findByRole("option", { name: "FP" }));
    await user.click(within(dialog).getByRole("button", { name: "Move" }));
    expect(ipc.moveRepo).toHaveBeenCalledWith("Chill_Backend", "FP");
    await waitFor(() =>
      expect(router.state.location.pathname).toBe("/settings/clients/FP/Chill_Backend"),
    );
  });

  it("tests a connector with the repo's saved settings", async () => {
    const user = userEvent.setup();
    ipc.readRepo.mockResolvedValue(repoView());
    ipc.testClientConnector.mockResolvedValue("Signed in to Jira as Someone.");
    renderApp("/settings/clients/Chill/Chill_Backend");

    const card = await screen.findByRole("region", { name: "Connectors" });
    // Only what it's connected to is listed.
    expect(within(card).queryByRole("button", { name: "Test Figma" })).not.toBeInTheDocument();
    expect(within(card).getByText("chill.atlassian.net · CHB")).toBeInTheDocument();
    await user.click(within(card).getByRole("button", { name: "Test Jira" }));
    expect(ipc.testClientConnector).toHaveBeenCalledWith("Chill_Backend", "jira");
    expect(await within(card).findByText("Signed in to Jira as Someone.")).toBeInTheDocument();
  });

  it("connects Sigrid with its settings on the repo and the client", async () => {
    const user = userEvent.setup();
    const connected = repoView({
      connectors: connectors(["jira", "github"], ["jira", "github", "sigrid"]),
    });
    ipc.readRepo.mockResolvedValueOnce(repoView()).mockResolvedValue(connected);
    ipc.connectRepo.mockResolvedValue(connected);
    renderApp("/settings/clients/Chill/Chill_Backend");

    const card = await screen.findByRole("region", { name: "Connectors" });
    await user.click(within(card).getByRole("button", { name: "Add connector" }));
    await user.click(await screen.findByRole("menuitem", { name: "Sigrid" }));
    const dialog = await screen.findByRole("dialog", { name: "Connect Sigrid to Chill_Backend" });
    expect(dialog).toHaveTextContent("Shared with Chill's other repos");
    expect(dialog).toHaveTextContent("Your Sigrid login isn't set: add SIGRID_TOKEN");
    await user.type(within(dialog).getByLabelText("SIGRID_SYSTEM"), "cms");
    await user.type(within(dialog).getByLabelText("SIGRID_SUBSYSTEM"), "backend");
    await user.type(within(dialog).getByLabelText("SIGRID_CUSTOMER"), "chillinsurance");
    await user.click(within(dialog).getByRole("button", { name: "Connect" }));

    expect(ipc.connectRepo).toHaveBeenCalledWith(
      "Chill_Backend",
      "sigrid",
      [
        { kind: "set", key: "SIGRID_SYSTEM", value: "cms" },
        { kind: "set", key: "SIGRID_SUBSYSTEM", value: "backend" },
      ],
      [{ kind: "set", key: "SIGRID_CUSTOMER", value: "chillinsurance" }],
      [],
    );
    expect(await within(card).findByRole("button", { name: "Remove Sigrid" })).toBeInTheDocument();
    // Its settings aren't in the repo's settings form too.
    expect(screen.queryByRole("table", { name: "Jira settings" })).not.toBeInTheDocument();
  });

  it("adds a login-only service to the client's other repos too", async () => {
    const user = userEvent.setup();
    ipc.listClients.mockResolvedValue(makeList());
    ipc.readRepo.mockResolvedValue(repoView());
    ipc.connectRepo.mockResolvedValue(repoView());
    renderApp("/settings/clients/Chill/Chill_Backend?connect=figma");

    const dialog = await screen.findByRole("dialog", { name: "Connect Figma to Chill_Backend" });
    await user.click(await within(dialog).findByRole("checkbox"));
    await user.click(within(dialog).getByRole("button", { name: "Connect" }));
    expect(ipc.connectRepo).toHaveBeenCalledWith(
      "Chill_Backend",
      "figma",
      [],
      [],
      ["Chill_Frontend"],
    );
  });

  it("removes a connector, keeping its settings unless asked", async () => {
    const user = userEvent.setup();
    ipc.readRepo.mockResolvedValue(repoView());
    ipc.disconnectRepo.mockResolvedValue(repoView({ connectors: connectors(["github"]) }));
    renderApp("/settings/clients/Chill/Chill_Backend");

    const card = await screen.findByRole("region", { name: "Connectors" });
    await user.click(within(card).getByRole("button", { name: "Remove Jira" }));
    const dialog = await screen.findByRole("dialog", { name: "Remove Jira from Chill_Backend?" });
    expect(within(dialog).getByRole("checkbox")).not.toBeChecked();
    await user.click(within(dialog).getByRole("button", { name: "Remove" }));
    expect(ipc.disconnectRepo).toHaveBeenCalledWith("Chill_Backend", "jira", false);
  });

  it("moves a repo to the Trash and goes back to its client", async () => {
    const user = userEvent.setup();
    ipc.readRepo.mockResolvedValue(repoView());
    ipc.readClient.mockResolvedValue(clientView());
    const { router } = renderApp("/settings/clients/Chill/Chill_Backend");

    await user.click(await screen.findByRole("button", { name: "Delete" }));
    await user.click(screen.getByRole("button", { name: "Move to the Trash" }));
    expect(ipc.deleteRepo).toHaveBeenCalledWith("Chill_Backend");
    await waitFor(() => expect(router.state.location.pathname).toBe("/settings/clients/Chill"));
  });

  it("keeps a flat repo's page working until it's grouped", async () => {
    ipc.listClients.mockResolvedValue(
      makeList({ clients: [], legacy: [repo("FP_BAU", null)], groupingNeeded: true }),
    );
    ipc.readRepo.mockResolvedValue(
      repoView({
        kind: "legacy",
        name: "FP_BAU",
        client: null,
        inherited: [from(v("FIGMA_TOKEN", null, { secret: true, hint: "••••f00d" }), "shared")],
      }),
    );
    renderApp("/settings/clients/FP_BAU");

    expect(await screen.findByText(/Not in a client yet/)).toBeInTheDocument();
    expect(ipc.readRepo).toHaveBeenCalledWith("FP_BAU");
    expect(ipc.readClient).not.toHaveBeenCalled();
    expect(screen.queryByRole("button", { name: "Move" })).toBeNull();
    expect(screen.getByRole("table", { name: "Inherited settings" })).toHaveTextContent(
      "From the shared settings",
    );
  });
});

describe("Grouping into clients", () => {
  beforeEach(resetIpc);

  const plan = (client: (repo: string) => string, overrides: Partial<GroupingPlan> = {}) => {
    const repos = ["Chill_Backend", "Chill_Frontend", "FP_BAU"].map((name) => ({
      name,
      suggested: name.split("_")[0]!,
      client: client(name),
      toClient: name.startsWith("Chill") ? ["JIRA_URL"] : [],
      toLogins: ["JIRA_EMAIL"],
      keeps: ["JIRA_PROJECT", "REPO_DIR"],
    }));
    const clients = [...new Set(repos.map((r) => r.client))].map((name) => ({
      name,
      exists: false,
      repos: repos.filter((r) => r.client === name).map((r) => r.name),
      sharedByRepos: name === "Chill" ? ["JIRA_URL"] : [],
      fromShared: ["MAX_TURNS"],
    }));
    return {
      needed: true,
      fingerprint: "fp1",
      repos,
      clients,
      toLogins: ["JIRA_EMAIL", "JIRA_API_TOKEN"],
      problems: [],
      ...overrides,
    } satisfies GroupingPlan;
  };

  it("prefills the suggested clients, previews key names, and groups", async () => {
    const user = userEvent.setup();
    ipc.groupingPlan.mockImplementation((choices) =>
      Promise.resolve(
        plan((repo) => choices?.find((c) => c.repo === repo)?.client ?? repo.split("_")[0]!),
      ),
    );
    ipc.groupClients.mockResolvedValue({ created: ["Chill", "Pigeon"], repos: 3, trashed: [] });
    const { router } = renderApp("/settings/clients/group");

    const backend = await screen.findByRole("textbox", { name: "Client for Chill_Backend" });
    expect(backend).toHaveValue("Chill");
    expect(screen.getByRole("textbox", { name: "Client for FP_BAU" })).toHaveValue("FP");
    expect(ipc.groupingPlan).toHaveBeenCalledWith(null);

    const chill = await screen.findByRole("region", { name: "Client Chill" });
    expect(chill).toHaveTextContent("Chill_Backend, Chill_Frontend");
    expect(chill).toHaveTextContent("JIRA_URL");
    expect(screen.getByRole("region", { name: "Your logins" })).toHaveTextContent(
      "JIRA_EMAIL, JIRA_API_TOKEN",
    );

    const fp = screen.getByRole("textbox", { name: "Client for FP_BAU" });
    await user.clear(fp);
    await user.type(fp, "Pigeon");
    expect(await screen.findByRole("region", { name: "Client Pigeon" })).toHaveTextContent(
      "FP_BAU",
    );
    const choices = [
      { repo: "Chill_Backend", client: "Chill" },
      { repo: "Chill_Frontend", client: "Chill" },
      { repo: "FP_BAU", client: "Pigeon" },
    ];
    expect(ipc.groupingPlan).toHaveBeenLastCalledWith(choices);

    const button = screen.getByRole("button", { name: "Group" });
    await waitFor(() => expect(button).toBeEnabled());
    await user.click(button);
    expect(ipc.groupClients).toHaveBeenCalledWith("fp1", choices);
    await waitFor(() => expect(router.state.location.pathname).toBe("/settings"));
    // Values never reach the page, only key names.
    expect(ipc.readRepo).not.toHaveBeenCalled();
  });

  it("shows the problems and won't group until they're fixed", async () => {
    ipc.groupingPlan.mockResolvedValue(
      plan((r) => r.split("_")[0]!, { problems: ["FP is already a repo's name."] }),
    );
    renderApp("/settings/clients/group");

    expect(await screen.findByText("FP is already a repo's name.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Group" })).toBeDisabled();
  });

  it("says when the store changed since the plan", async () => {
    const user = userEvent.setup();
    ipc.groupingPlan.mockResolvedValue(plan((r) => r.split("_")[0]!));
    ipc.groupClients.mockRejectedValue(
      new IpcError({ kind: "conflict", message: "The store changed." }),
    );
    renderApp("/settings/clients/group");

    const button = await screen.findByRole("button", { name: "Group" });
    await waitFor(() => expect(button).toBeEnabled());
    await user.click(button);
    expect(await screen.findByText(/changed since this was read/)).toBeInTheDocument();
    expect(button).toBeDisabled();
  });
});

describe("Importing clients", () => {
  beforeEach(resetIpc);

  const token: ImportKey = {
    key: "JIRA_API_TOKEN",
    secret: true,
    state: "conflict",
    defaultPick: null,
    options: [
      {
        id: "s0",
        from: ["~/Agents/jira-pickup/clients/Acme.env"],
        value: null,
        hint: "••••abcd",
        empty: false,
      },
      {
        id: "s2",
        from: ["~/Agents/code-review/clients/ACME.env"],
        value: null,
        hint: "••••9876",
        empty: false,
      },
    ],
  };

  const plan: ImportPlan = {
    version: "f1",
    sources: [
      { id: "s0", label: "~/Agents/jira-pickup/clients/Acme.env", client: "Acme", keys: 3 },
      { id: "s1", label: "~/Agents/jira-pickup/env", client: null, keys: 1 },
      { id: "s2", label: "~/Agents/code-review/clients/ACME.env", client: "ACME", keys: 2 },
    ],
    targets: [
      {
        name: null,
        exists: false,
        client: null,
        newClient: false,
        spellings: [],
        sources: ["s1"],
        problem: null,
        keys: [
          {
            key: "JIRA_EMAIL",
            secret: false,
            state: "new",
            defaultPick: "s1",
            options: [
              {
                id: "s1",
                from: ["~/Agents/jira-pickup/env"],
                value: "me@example.com",
                hint: null,
                empty: false,
              },
            ],
          },
        ],
      },
      {
        name: "Acme",
        exists: false,
        client: "Acme",
        newClient: true,
        spellings: ["Acme", "ACME"],
        sources: ["s0", "s2"],
        problem: null,
        keys: [
          token,
          {
            key: "JIRA_PROJECT",
            secret: false,
            state: "new",
            defaultPick: "s0",
            options: [{ id: "s0", from: ["a", "b"], value: "AC", hint: null, empty: false }],
          },
        ],
      },
      {
        name: "Old",
        exists: true,
        client: "Old",
        newClient: false,
        spellings: ["Old"],
        sources: [],
        problem: null,
        keys: [],
      },
    ],
  };

  it("shows both sides of a conflict as hints and sends the pick, never a value", async () => {
    const user = userEvent.setup();
    ipc.clientImportPlan.mockResolvedValue(plan);
    ipc.importClients.mockResolvedValue({
      created: ["Acme"],
      updated: [],
      clients: ["Acme"],
      logins: true,
    });
    const { router } = renderApp("/settings/import-clients");

    const acme = await screen.findByRole("region", { name: "Acme" });
    expect(within(acme).getByText("Spelled Acme, ACME")).toBeInTheDocument();
    // A new repo goes into the client its name suggests, made for it.
    expect(within(acme).getByText("New client")).toBeInTheDocument();
    expect(within(acme).getByText("••••abcd")).toBeInTheDocument();
    expect(within(acme).getByText("••••9876")).toBeInTheDocument();
    // Already in DevSpace: left alone unless ticked.
    const old = screen.getByRole("region", { name: "Old" });
    expect(within(old).getByRole("checkbox", { name: "Import Old" })).not.toBeChecked();
    expect(within(acme).getByRole("checkbox", { name: "Import Acme" })).toBeChecked();

    const importButton = screen.getByRole("button", { name: "Import" });
    expect(importButton).toBeDisabled();
    expect(screen.getByText(/Pick a value for 1 setting/)).toBeInTheDocument();

    await user.click(
      within(acme).getByRole("radio", {
        name: "JIRA_API_TOKEN: ••••9876 from ~/Agents/code-review/clients/ACME.env",
      }),
    );
    expect(importButton).toBeEnabled();
    await user.click(importButton);
    expect(ipc.importClients).toHaveBeenCalledWith("f1", [
      { name: null, picks: {} },
      { name: "Acme", picks: { JIRA_API_TOKEN: "s2" } },
    ]);
    await waitFor(() => expect(router.state.location.pathname).toBe("/settings"));
  });

  it("leaves a client out when it's unticked", async () => {
    const user = userEvent.setup();
    ipc.clientImportPlan.mockResolvedValue(plan);
    ipc.importClients.mockResolvedValue({
      created: [],
      updated: [],
      clients: [],
      logins: true,
    });
    renderApp("/settings/import-clients");

    const acme = await screen.findByRole("region", { name: "Acme" });
    await user.click(within(acme).getByRole("checkbox", { name: "Import Acme" }));
    await user.click(screen.getByRole("button", { name: "Import" }));
    expect(ipc.importClients).toHaveBeenCalledWith("f1", [{ name: null, picks: {} }]);
  });
});
