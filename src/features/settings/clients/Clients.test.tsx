import { beforeEach, describe, expect, it, vi } from "vitest";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type {
  ClientView,
  ConnectorStatus,
  EnvVar,
  ImportKey,
  ImportPlan,
  KeyGroup,
} from "@/lib/ipc";
import { ipc, resetIpc } from "@/test/ipc-mock";
import { renderApp } from "@/test/render";

vi.mock("@/lib/ipc", () => import("@/test/ipc-mock"));

const connectors = (ready: string[]): ConnectorStatus[] =>
  (
    [
      ["jira", "Jira", ["JIRA_URL", "JIRA_EMAIL", "JIRA_API_TOKEN"]],
      ["github", "GitHub", ["REPO_DIR"]],
      ["figma", "Figma", ["FIGMA_TOKEN"]],
    ] as const
  ).map(([service, name, keys]) => ({
    service,
    name,
    ready: ready.includes(service),
    missing: ready.includes(service) ? [] : [...keys],
  }));

const groups: KeyGroup[] = [
  {
    id: "jira",
    label: "Jira",
    keys: [
      { key: "JIRA_URL", description: "The site", secret: false },
      { key: "JIRA_API_TOKEN", description: "An API token", secret: true },
      { key: "JIRA_PROJECT", description: "The project key", secret: false },
    ],
  },
  {
    id: "connectors",
    label: "Connectors",
    keys: [{ key: "FIGMA_TOKEN", description: "A Figma token", secret: true }],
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

function makeView(overrides: Partial<ClientView> = {}): ClientView {
  return {
    name: "Acme",
    version: "v1",
    exists: true,
    displayPath: "~/Library/Application Support/DevSpace/clients/Acme.env",
    vars: [
      v("JIRA_URL", "https://acme.example.net"),
      v("JIRA_API_TOKEN", null, { secret: true, hint: "••••9f2c" }),
      v("JIRA_PROJECT", "AC"),
      v("MAX_TURNS", "40"),
    ],
    inherited: [v("FIGMA_TOKEN", null, { secret: true, hint: "••••a1b2" })],
    groups,
    connectors: connectors(["jira", "figma"]),
    ...overrides,
  };
}

describe("Settings › Clients", () => {
  beforeEach(resetIpc);

  it("lists clients with what isn't secret and which connectors are set", async () => {
    ipc.listClients.mockResolvedValue({
      clients: [
        {
          name: "Acme",
          jiraProject: "AC",
          repo: "~/src/acme",
          account: "work",
          connectors: connectors(["jira", "github"]),
        },
        { name: "Beta", jiraProject: null, repo: null, account: null, connectors: connectors([]) },
      ],
      shared: { exists: true, set: 3 },
      displayDir: "~/Library/Application Support/DevSpace/clients",
    });
    renderApp("/settings");

    const table = await screen.findByRole("table", { name: "Clients" });
    const rows = within(table).getAllByRole("row");
    expect(rows[1]).toHaveTextContent("Shared settings");
    expect(rows[1]).toHaveTextContent("3 settings every client gets");
    expect(rows[2]).toHaveTextContent("AC");
    expect(rows[2]).toHaveTextContent("~/src/acme");
    expect(rows[2]).toHaveTextContent("work");
    const set = within(rows[2]).getByLabelText("Acme's connectors");
    expect(set).toHaveTextContent("Jira");
    expect(set).toHaveTextContent("GitHub");
    expect(set).not.toHaveTextContent("Figma");
    expect(within(rows[3]).queryByLabelText("Beta's connectors")).toBeNull();
    expect(within(rows[2]).getByRole("link", { name: "Acme" })).toHaveAttribute(
      "href",
      "/settings/clients/Acme",
    );
    expect(screen.getByRole("link", { name: "Import from tools" })).toHaveAttribute(
      "href",
      "/settings/import-clients",
    );
  });

  it("says how to start when there are no clients", async () => {
    renderApp("/settings");
    expect(await screen.findByText("No clients yet")).toBeInTheDocument();
    expect(screen.getByText(/runner agents read jira-pickup's files/)).toBeInTheDocument();
  });

  it("adds a client and opens its page", async () => {
    const user = userEvent.setup();
    ipc.newClient.mockResolvedValue(makeView({ name: "Gamma", vars: [] }));
    ipc.readClient.mockResolvedValue(makeView({ name: "Gamma", vars: [] }));
    const { router } = renderApp("/settings");

    await user.click(await screen.findByRole("button", { name: "New client" }));
    await user.type(screen.getByLabelText("Name"), "shared");
    expect(screen.getByText(/shared settings' name/)).toBeInTheDocument();
    await user.clear(screen.getByLabelText("Name"));
    await user.type(screen.getByLabelText("Name"), "Gamma");
    await user.click(screen.getByRole("button", { name: "Create" }));
    expect(ipc.newClient).toHaveBeenCalledWith("Gamma");
    await waitFor(() => expect(router.state.location.pathname).toBe("/settings/clients/Gamma"));
  });
});

describe("A client's page", () => {
  beforeEach(resetIpc);

  it("never shows a secret, only its hint, and replaces it from an empty field", async () => {
    const user = userEvent.setup();
    ipc.readClient.mockResolvedValue(makeView());
    ipc.saveClient.mockResolvedValue(makeView({ version: "v2" }));
    renderApp("/settings/clients/Acme");

    const jira = await screen.findByRole("table", { name: "Jira settings" });
    expect(within(jira).getByText("••••9f2c")).toBeInTheDocument();
    expect(within(jira).getByLabelText("JIRA_URL")).toHaveValue("https://acme.example.net");
    // Grouped: known keys in their group, the rest under Other.
    expect(
      within(screen.getByRole("table", { name: "Other settings" })).getByLabelText("MAX_TURNS"),
    ).toHaveValue("40");
    // Inherited from the shared settings, as a hint.
    const connectorsGroup = screen.getByRole("table", { name: "Connectors settings" });
    expect(within(connectorsGroup).getByText("••••a1b2")).toBeInTheDocument();
    expect(within(connectorsGroup).getByText(/From the shared settings/)).toBeInTheDocument();

    // No field anywhere holds a secret's value.
    for (const input of screen.getAllByRole("textbox")) {
      expect((input as HTMLInputElement).value).not.toContain("9f2c");
    }

    await user.click(within(jira).getByRole("button", { name: "Replace" }));
    const field = screen.getByLabelText("New JIRA_API_TOKEN");
    expect(field).toHaveAttribute("type", "password");
    expect(field).toHaveValue("");
    await user.type(field, "new-token-value");
    await user.click(screen.getByRole("button", { name: "Save" }));
    expect(ipc.saveClient).toHaveBeenCalledWith("Acme", "v1", [
      { kind: "set", key: "JIRA_API_TOKEN", value: "new-token-value" },
    ]);
  });

  it("tests a connector with the client's saved settings", async () => {
    const user = userEvent.setup();
    ipc.readClient.mockResolvedValue(makeView());
    ipc.testClientConnector.mockResolvedValue("Signed in to Jira as Someone.");
    renderApp("/settings/clients/Acme");

    const card = await screen.findByRole("region", { name: "Connectors" });
    expect(within(card).getByRole("button", { name: "Test GitHub" })).toBeDisabled();
    expect(within(card).getByText("Needs REPO_DIR")).toBeInTheDocument();
    await user.click(within(card).getByRole("button", { name: "Test Jira" }));
    expect(ipc.testClientConnector).toHaveBeenCalledWith("Acme", "jira");
    expect(await within(card).findByText("Signed in to Jira as Someone.")).toBeInTheDocument();
  });

  it("opens the shared settings without rename, delete or tests", async () => {
    ipc.readClient.mockResolvedValue(
      makeView({ name: null, inherited: [], connectors: connectors([]) }),
    );
    renderApp("/settings/clients/shared");

    expect(await screen.findByRole("heading", { name: "Shared settings" })).toBeInTheDocument();
    expect(ipc.readClient).toHaveBeenCalledWith(null);
    expect(screen.queryByRole("button", { name: "Rename" })).toBeNull();
    expect(screen.queryByRole("region", { name: "Connectors" })).toBeNull();
  });

  it("moves a client to the Trash", async () => {
    const user = userEvent.setup();
    ipc.readClient.mockResolvedValue(makeView());
    const { router } = renderApp("/settings/clients/Acme");

    await user.click(await screen.findByRole("button", { name: "Delete" }));
    await user.click(screen.getByRole("button", { name: "Move to the Trash" }));
    expect(ipc.deleteClient).toHaveBeenCalledWith("Acme");
    await waitFor(() => expect(router.state.location.pathname).toBe("/settings"));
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
    ipc.importClients.mockResolvedValue({ created: ["Acme"], updated: [], shared: true });
    const { router } = renderApp("/settings/import-clients");

    const acme = await screen.findByRole("region", { name: "Acme" });
    expect(within(acme).getByText("Spelled Acme, ACME")).toBeInTheDocument();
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
    ipc.importClients.mockResolvedValue({ created: [], updated: [], shared: true });
    renderApp("/settings/import-clients");

    const acme = await screen.findByRole("region", { name: "Acme" });
    await user.click(within(acme).getByRole("checkbox", { name: "Import Acme" }));
    await user.click(screen.getByRole("button", { name: "Import" }));
    expect(ipc.importClients).toHaveBeenCalledWith("f1", [{ name: null, picks: {} }]);
  });
});
