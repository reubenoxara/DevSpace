import { beforeEach, describe, expect, it, vi } from "vitest";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import {
  makeAgentFiles,
  makeManifest,
  makeProject,
  makeTool,
  makeWorkspace,
} from "@/test/fixtures";
import { ipc, resetIpc } from "@/test/ipc-mock";
import { renderApp } from "@/test/render";

vi.mock("@/lib/ipc", () => import("@/test/ipc-mock"));
vi.mock("@/features/config/CodeEditor", () => import("@/test/code-editor-mock"));

const agents = (variants: Record<string, string> = {}) =>
  makeProject({
    agentVariants: variants,
    manifest: makeManifest({
      id: "agents",
      name: "Agents",
      agents: "*/agent.json",
      tools: [
        makeTool({ id: "bug-triage-opus", name: "Bug triage (Opus)", params: [] }),
        makeTool({ id: "bug-triage", name: "Bug triage", params: [] }),
        makeTool({ id: "security-auditor", name: "Security auditor", params: [] }),
      ],
    }),
  });

const PAGE = "/agents/agents/bug-triage?tab=agent";

beforeEach(() => {
  resetIpc();
  ipc.listWorkspaces.mockResolvedValue([makeWorkspace()]);
  ipc.listProjects.mockResolvedValue([agents()]);
  ipc.agentFiles.mockResolvedValue(makeAgentFiles());
  ipc.saveAgentFiles.mockImplementation(async () => makeAgentFiles());
});

async function open(user: ReturnType<typeof userEvent.setup>, item: string) {
  const nav = await screen.findByRole("navigation", { name: "Agent files" });
  await user.click(within(nav).getByRole("button", { name: item }));
}

describe("Variants", () => {
  it("lists a variant under its original on the Agents page", async () => {
    ipc.listProjects.mockResolvedValue([agents({ "bug-triage-opus": "bug-triage" })]);
    renderApp("/agents");
    const links = await screen.findAllByRole("link", { name: /Bug triage|Security auditor/ });
    const names = links.map((l) => l.textContent);
    expect(names[0]).toMatch(/^Bug triage/);
    expect(names[1]).toMatch(/Bug triage \(Opus\)Variant of Bug triage/);
    expect(names[2]).toMatch(/^Security auditor/);
  });

  it("duplicates an agent as a variant from its Settings", async () => {
    const user = userEvent.setup();
    ipc.duplicateAgent.mockResolvedValue({ ...makeAgentFiles(), id: "bug-triage-sonnet" });
    renderApp(PAGE);
    await open(user, "Settings");
    await user.click(await screen.findByRole("button", { name: "Duplicate as variant" }));
    const dialog = await screen.findByRole("dialog", { name: /Duplicate Bug triage/ });
    await user.type(within(dialog).getByLabelText("What it tries"), "Sonnet");
    expect(within(dialog).getByLabelText("Id")).toHaveValue("bug-triage-sonnet");
    await user.click(within(dialog).getByRole("button", { name: "Duplicate" }));
    await waitFor(() =>
      expect(ipc.duplicateAgent).toHaveBeenCalledWith(
        "agents",
        "bug-triage",
        "bug-triage-sonnet",
        "Bug triage (Sonnet)",
      ),
    );
  });
});

describe("Versions", () => {
  it("lists versions with their runs, compares one and restores it", async () => {
    const user = userEvent.setup();
    ipc.agentVersions.mockResolvedValue({
      current: "bbbbbbbbbbbb",
      versions: [
        {
          hash: "bbbbbbbbbbbb",
          createdAt: new Date().toISOString(),
          files: ["agent.json", "SKILL.md"],
          runs: [],
        },
        {
          hash: "aaaaaaaaaaaa",
          createdAt: new Date(Date.now() - 86_400_000).toISOString(),
          files: ["agent.json", "SKILL.md"],
          runs: ["r1", "r2"],
        },
      ],
    });
    const files = makeAgentFiles();
    ipc.agentVersionFiles.mockImplementation(async (_agent, hash) => [
      { path: "agent.json", text: files.files[0].text },
      {
        path: "SKILL.md",
        text: hash === "aaaaaaaaaaaa" ? "# Old skill\n" : files.files[1].text,
      },
      ...(hash === "aaaaaaaaaaaa" ? [{ path: "plugins.lock", text: "kit acme/kit abc\n" }] : []),
    ]);
    renderApp(PAGE);
    await open(user, "Versions");

    const list = await screen.findByRole("region", { name: "Versions" });
    expect(within(list).getByText("Current")).toBeInTheDocument();
    expect(within(list).getByRole("link", { name: "2 runs" })).toHaveAttribute("href", "/runs/r1");

    await user.click(within(list).getByRole("button", { name: "Compare with current" }));
    const dialog = await screen.findByRole("dialog", { name: /aaaaaaaaaaaa → current/ });
    const diff = within(dialog).getByLabelText("Diff");
    expect(diff).toHaveTextContent("-# Old skill");
    expect(diff).toHaveTextContent("-kit acme/kit abc");
    await user.keyboard("{Escape}");

    await user.click(within(list).getByRole("button", { name: "Restore" }));
    expect(await screen.findByLabelText("Name")).toBeInTheDocument();
    // The old SKILL.md, and the sub-agent that version didn't have.
    expect(screen.getByText("2 unsaved changes")).toBeInTheDocument();
  });
});
