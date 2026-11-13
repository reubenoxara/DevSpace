import { beforeEach, describe, expect, it, vi } from "vitest";
import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import {
  makeAgentFiles,
  makeManifest,
  makePlugin,
  makeProject,
  makeTool,
  makeWorkspace,
} from "@/test/fixtures";
import { ipc, resetIpc } from "@/test/ipc-mock";
import { renderApp } from "@/test/render";
import type { ClaudeChatPlugin, ClaudeCodePlugin, PluginInfo } from "@/lib/ipc";

vi.mock("@/lib/ipc", () => import("@/test/ipc-mock"));
vi.mock("@/features/config/CodeEditor", () => import("@/test/code-editor-mock"));

const agents = () =>
  makeProject({
    manifest: makeManifest({
      id: "agents",
      name: "Agents",
      agents: "*/agent.json",
      tools: [makeTool({ id: "bug-triage", name: "Bug triage", params: [] })],
    }),
  });

const library = (plugins: PluginInfo[]) => ({
  displayFile: "~/Workspace/oxara/DevSpace/agents/plugins.json",
  plugins,
});

const LATEST = "fedcba9876543210fedcba9876543210fedcba98";

beforeEach(() => {
  resetIpc();
  ipc.listWorkspaces.mockResolvedValue([makeWorkspace()]);
  ipc.listProjects.mockResolvedValue([agents()]);
  ipc.agentFiles.mockResolvedValue(makeAgentFiles());
  ipc.saveAgentFiles.mockImplementation(async () => makeAgentFiles());
});

describe("Plugin library", () => {
  it("adds a plugin from a GitHub repository", async () => {
    const user = userEvent.setup();
    ipc.findPlugins.mockResolvedValue({
      repo: "acme/kit",
      plugins: [
        {
          name: "far",
          path: ".",
          description: null,
          version: null,
          commit: LATEST,
          problem: "It lives in other/far: add that repository instead.",
        },
        {
          name: "kit",
          path: "plugins/kit",
          description: "Engineering skills.",
          version: "1.2.0",
          commit: LATEST,
          problem: null,
        },
      ],
    });
    ipc.addPlugin.mockResolvedValue(library([makePlugin()]));
    renderApp("/plugins");

    const section = await screen.findByRole("region", { name: "Library" });
    expect(await within(section).findByText(/No plugins yet/)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Add plugin" }));
    const dialog = await screen.findByRole("dialog", { name: "Add a plugin" });
    await user.type(within(dialog).getByLabelText("GitHub repository"), "github.com/acme/kit");
    await user.click(within(dialog).getByRole("button", { name: "Find plugins" }));

    expect(ipc.findPlugins).toHaveBeenCalledWith("github.com/acme/kit");
    expect(await within(dialog).findByText(/add that repository instead/)).toBeInTheDocument();
    expect(within(dialog).getByRole("radio", { name: /far/ })).toBeDisabled();
    expect(within(dialog).getByRole("radio", { name: /kit/ })).toBeChecked();

    ipc.pluginLibrary.mockResolvedValue(library([makePlugin()]));
    await user.click(within(dialog).getByRole("button", { name: "Add plugin" }));
    await waitFor(() => expect(ipc.addPlugin).toHaveBeenCalledWith("agents", "acme/kit", "kit"));
    expect(await screen.findByRole("heading", { name: "kit" })).toBeInTheDocument();
    expect(screen.getByRole("navigation", { name: "Breadcrumb" })).toHaveTextContent(
      "DevSpace/Plugins/kit",
    );
  });

  it("shows what a plugin holds, what never loads, and updates it after a diff", async () => {
    const user = userEvent.setup();
    const plugin = makePlugin();
    plugin.contents!.scripts[0].tickedBy = ["bug-triage"];
    ipc.pluginLibrary.mockResolvedValue(library([plugin]));
    ipc.checkPluginUpdate.mockResolvedValue({
      current: makePlugin().commit,
      latest: LATEST,
      commits: 2,
      diff: "diff --git a/skills/tdd/SKILL.md b/skills/tdd/SKILL.md\n--- a/skills/tdd/SKILL.md\n+++ b/skills/tdd/SKILL.md\n@@ -1 +1 @@\n-Old\n+New",
      truncated: false,
      changedScripts: ["skills/tdd/check.cjs", "skills/tdd/check.test.cjs"],
    });
    ipc.updatePlugin.mockResolvedValue(library([makePlugin({ commit: LATEST })]));
    renderApp("/plugins");

    // Tests aren't counted as scripts.
    expect(await screen.findByText("2 skills · 1 sub-agent · 1 script")).toBeInTheDocument();
    await user.click(await screen.findByRole("link", { name: /kit/ }));
    const scripts = await screen.findByRole("region", { name: "Scripts" });
    expect(scripts).toHaveTextContent("check.cjsnode · tdd");
    expect(scripts).toHaveTextContent("Run `node check.cjs` on the findings.");
    expect(scripts).toHaveTextContent("Ticked by bug-triage");
    expect(within(scripts).getByText("Test")).toBeInTheDocument();
    const skills = await screen.findByRole("region", { name: "Skills" });
    expect(within(skills).getByText("tdd")).toBeInTheDocument();
    expect(
      within(skills).getByText("Uses the GitHub CLI, which has no login in a run"),
    ).toBeInTheDocument();
    const extras = screen.getByRole("region", { name: "Hooks and servers" });
    expect(extras).toHaveTextContent("runs never get them");
    expect(extras).toHaveTextContent(
      "PreToolUse (Bash): bash ${CLAUDE_PLUGIN_ROOT}/hooks/check.sh",
    );

    await user.click(screen.getByRole("button", { name: "Check for updates" }));
    const dialog = await screen.findByRole("dialog", { name: "Updates to kit" });
    expect(dialog).toHaveTextContent("2 commits changed the plugin since 0123456");
    expect(within(dialog).getByLabelText("Diff")).toHaveTextContent("+New");
    // Only the changed scripts an agent ticks are called out.
    const changed = within(dialog).getByRole("alert", { name: "Ticked scripts that change" });
    expect(changed).toHaveTextContent("skills/tdd/check.cjs ticked by bug-triage");
    expect(changed).not.toHaveTextContent("check.test.cjs");
    await user.click(within(dialog).getByRole("button", { name: "Update to fedcba9" }));
    await waitFor(() => expect(ipc.updatePlugin).toHaveBeenCalledWith("agents", "kit", LATEST));
  });

  it("downloads a teammate's pin, and removes a plugin", async () => {
    const user = userEvent.setup();
    ipc.pluginLibrary.mockResolvedValue(
      library([makePlugin({ downloaded: false, contents: null })]),
    );
    ipc.downloadPlugin.mockResolvedValue(library([makePlugin()]));
    ipc.removePlugin.mockResolvedValue(library([]));
    renderApp("/plugins/agents/kit");

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("doesn't have the pinned version yet");
    await user.click(within(alert).getByRole("button", { name: "Download" }));
    await waitFor(() => expect(ipc.downloadPlugin).toHaveBeenCalledWith("agents", "kit"));
    expect(await screen.findByRole("region", { name: "Skills" })).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Remove" }));
    const dialog = await screen.findByRole("dialog", { name: "Remove kit?" });
    await user.click(within(dialog).getByRole("button", { name: "Remove" }));
    await waitFor(() => expect(ipc.removePlugin).toHaveBeenCalledWith("agents", "kit"));
    expect(await screen.findByRole("heading", { name: "Plugins" })).toBeInTheDocument();
  });

  it("redirects links from when plugins were on the Agents page", async () => {
    ipc.pluginLibrary.mockResolvedValue(library([makePlugin()]));
    const { router } = renderApp("/agents/agents/plugins/kit/skills/tdd");
    await waitFor(() =>
      expect(router.state.location.pathname).toBe("/plugins/agents/kit/skills/tdd"),
    );
  });
});

const claudeCode = (plugins: Partial<ClaudeCodePlugin>[] = []) => ({
  problem: null,
  marketplace: "~/Library/Application Support/DevSpace/marketplace",
  plugins: plugins.map((p) => ({
    name: "kit",
    on: false,
    enabled: false,
    commit: null,
    other: null,
    letIn: null,
    error: null,
    ...p,
  })),
});

describe("Plugins in your own Claude Code", () => {
  it("switches a plugin on and off from the list", async () => {
    const user = userEvent.setup();
    ipc.pluginLibrary.mockResolvedValue(library([makePlugin()]));
    ipc.claudeCodePlugins.mockResolvedValue(claudeCode([{}]));
    ipc.setClaudeCodePlugin.mockResolvedValueOnce(
      claudeCode([{ on: true, enabled: true, commit: "0123456" }]),
    );
    renderApp("/plugins");

    const toggle = await screen.findByRole("switch", { name: "In Claude Code: kit" });
    await waitFor(() => expect(toggle).toBeEnabled());
    expect(toggle).not.toBeChecked();
    await user.click(toggle);
    await waitFor(() =>
      expect(ipc.setClaudeCodePlugin).toHaveBeenCalledWith("agents", "kit", true),
    );
    await waitFor(() => expect(toggle).toBeChecked());

    ipc.setClaudeCodePlugin.mockResolvedValueOnce(claudeCode([{}]));
    await user.click(toggle);
    await waitFor(() =>
      expect(ipc.setClaudeCodePlugin).toHaveBeenCalledWith("agents", "kit", false),
    );
    await waitFor(() => expect(toggle).not.toBeChecked());
  });

  it("can't switch on over a plugin of the same name, or without Claude Code", async () => {
    ipc.pluginLibrary.mockResolvedValue(library([makePlugin()]));
    ipc.claudeCodePlugins.mockResolvedValue(claudeCode([{ other: "kit@elsewhere" }]));
    renderApp("/plugins/agents/kit");
    const section = await screen.findByRole("region", { name: "In Claude Code" });
    expect(await within(section).findByText(/Claude Code has kit@elsewhere/)).toBeInTheDocument();
    expect(within(section).getByRole("switch")).toBeDisabled();
  });

  it("shows Claude Code's error, and offers the pinned commit when it has an older one", async () => {
    const user = userEvent.setup();
    ipc.pluginLibrary.mockResolvedValue(library([makePlugin()]));
    ipc.claudeCodePlugins.mockResolvedValue(
      claudeCode([
        { on: true, enabled: true, commit: "abcdef0", error: "Plugin validation failed" },
      ]),
    );
    ipc.setClaudeCodePlugin.mockResolvedValue(
      claudeCode([{ on: true, enabled: true, commit: "0123456" }]),
    );
    renderApp("/plugins/agents/kit");
    const section = await screen.findByRole("region", { name: "In Claude Code" });
    expect(await within(section).findByRole("alert")).toHaveTextContent("Plugin validation failed");
    expect(section).toHaveTextContent("Claude Code has abcdef0; the pin is 0123456.");
    await user.click(within(section).getByRole("button", { name: "Give it 0123456" }));
    await waitFor(() =>
      expect(ipc.setClaudeCodePlugin).toHaveBeenCalledWith("agents", "kit", true),
    );
  });

  it("lets hooks and servers in for the pinned commit after listing what they run", async () => {
    const user = userEvent.setup();
    const plugin = makePlugin();
    ipc.pluginLibrary.mockResolvedValue(library([plugin]));
    ipc.claudeCodePlugins.mockResolvedValue(claudeCode([{ letIn: LATEST }]));
    ipc.letInPluginExtras.mockResolvedValue(claudeCode([{ letIn: plugin.commit }]));
    renderApp("/plugins/agents/kit");

    const section = await screen.findByRole("region", { name: "Hooks and servers" });
    // Let in at an earlier commit: out again until let in.
    expect(await within(section).findByText(/the pin has moved since/)).toBeInTheDocument();
    await user.click(within(section).getByRole("button", { name: "Let them in…" }));
    const dialog = await screen.findByRole("dialog", { name: "Let kit's hooks and servers in?" });
    expect(dialog).toHaveTextContent("bash ${CLAUDE_PLUGIN_ROOT}/hooks/check.sh");
    await user.click(within(dialog).getByRole("button", { name: "Let them in" }));
    await waitFor(() => expect(ipc.letInPluginExtras).toHaveBeenCalledWith("agents", "kit", true));
    expect(await within(section).findByText("Let in at 0123456")).toBeInTheDocument();
    expect(within(section).getByRole("button", { name: "Keep them out" })).toBeInTheDocument();
  });

  it("says removing a plugin that's on uninstalls it from Claude Code first", async () => {
    const user = userEvent.setup();
    ipc.pluginLibrary.mockResolvedValue(library([makePlugin()]));
    ipc.claudeCodePlugins.mockResolvedValue(
      claudeCode([{ on: true, enabled: true, commit: "0123456" }]),
    );
    renderApp("/plugins/agents/kit");
    await screen.findByText(/Installed from DevSpace/);
    await user.click(screen.getByRole("button", { name: "Remove" }));
    const dialog = await screen.findByRole("dialog", { name: "Remove kit?" });
    expect(dialog).toHaveTextContent("DevSpace uninstalls it there first");
  });
});

describe("Agent tab's plugins", () => {
  it("uses some of a plugin, written to agent.json", async () => {
    const user = userEvent.setup();
    ipc.pluginLibrary.mockResolvedValue(library([makePlugin()]));
    renderApp("/agents/agents/bug-triage?tab=agent");

    const nav = await screen.findByRole("navigation", { name: "Agent files" });
    await user.click(within(nav).getByRole("button", { name: "Plugins" }));
    const kit = await screen.findByRole("group", { name: "kit" });
    await user.click(within(kit).getByRole("checkbox", { name: "Use kit" }));
    expect(within(kit).getByText(/including ones added in later versions/)).toBeInTheDocument();

    await user.click(within(kit).getByRole("switch"));
    const skills = within(kit).getByRole("group", { name: "Skills" });
    expect(within(skills).getByRole("checkbox", { name: /tdd/ })).not.toBeChecked();
    expect(within(skills).getByRole("checkbox", { name: /babysit/ })).not.toBeChecked();
    expect(within(kit).getByText(/Nothing ticked yet/)).toBeInTheDocument();
    expect(
      within(skills).getByText("Uses the GitHub CLI, which has no login in a run"),
    ).toBeVisible();
    await user.click(within(skills).getByRole("checkbox", { name: /tdd/ }));
    await user.click(
      within(within(kit).getByRole("group", { name: "Sub-agents" })).getByRole("checkbox", {
        name: /reviewer/,
      }),
    );
    expect(within(kit).queryByText(/Nothing ticked yet/)).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Review and save" }));
    const dialog = await screen.findByRole("dialog", { name: "Save these changes?" });
    expect(within(dialog).getByLabelText("Diff")).toHaveTextContent(
      '+ "plugins": [{ "name": "kit", "only": ["skills/tdd", "agents/reviewer"] }]',
    );
    await user.click(within(dialog).getByRole("button", { name: "Save" }));
    await waitFor(() => expect(ipc.saveAgentFiles).toHaveBeenCalled());
    const changes = ipc.saveAgentFiles.mock.calls[0][2];
    expect(JSON.parse(changes[0].text!).plugins).toEqual([
      { name: "kit", only: ["skills/tdd", "agents/reviewer"] },
    ]);
  });

  it("names the sub-agents a ticked skill starts, and can allow only those", async () => {
    const user = userEvent.setup();
    const files = makeAgentFiles();
    ipc.agentFiles.mockResolvedValue({
      ...files,
      def: { ...files.def!, plugins: [{ name: "security-audit-skill" }] },
    });
    ipc.pluginLibrary.mockResolvedValue(
      library([
        makePlugin({
          name: "security-audit-skill",
          contents: {
            skills: [
              {
                id: "skills/security-audit",
                name: "security-audit",
                description: "Security audits.",
                warnings: [],
                roles: [
                  {
                    name: "research",
                    description: "A delegated agent for focused source exploration",
                    kind: "unnamed",
                  },
                  { name: "general", description: null, kind: "unnamed" },
                  { name: "Explore", description: null, kind: "builtIn" },
                ],
              },
            ],
            agents: [],
            commands: [],
            scripts: ["validate-findings", "validate-coverage-ledger"].flatMap((name) =>
              [false, true].map((test) => ({
                id: `skills/security-audit/${name}${test ? ".test" : ""}.cjs`,
                skill: "security-audit",
                file: `${name}${test ? ".test" : ""}.cjs`,
                source: `skills/security-audit/${name}${test ? ".test" : ""}.cjs`,
                interpreter: "node",
                test,
                mentions: [],
                tickedBy: [],
              })),
            ),
            notLoaded: [],
            extras: { hooks: [], mcpServers: [], lspServers: [] },
          },
        }),
      ]),
    );
    renderApp("/agents/agents/bug-triage?tab=agent");

    const nav = await screen.findByRole("navigation", { name: "Agent files" });
    await user.click(within(nav).getByRole("button", { name: /Plugins/ }));
    expect(await screen.findByText("1 skill · 2 scripts · 2 roles")).toBeInTheDocument();
    const toName = await screen.findByRole("region", { name: "Sub-agents to name" });
    expect(within(toName).getByText("research")).toBeInTheDocument();
    expect(within(toName).getByText("Started by security-audit")).toBeInTheDocument();
    expect(within(toName).queryByText("Explore")).not.toBeInTheDocument();
    // Ticked one by one, each skill says what it starts.
    const plugin = screen.getByRole("group", { name: "security-audit-skill" });
    await user.click(within(plugin).getByRole("switch"));
    const skills = within(plugin).getByRole("group", { name: "Skills" });
    await user.click(within(skills).getByRole("checkbox", { name: /security-audit/ }));
    expect(plugin).toHaveTextContent("Starts research, general, Explore (Claude Code's)");

    // Its two validators, not their tests, which stay out of the way.
    const scripts = within(plugin).getByRole("group", { name: "Scripts" });
    expect(
      within(scripts).queryByRole("checkbox", {
        name: "Run skills/security-audit/validate-findings.test.cjs",
      }),
    ).not.toBeInTheDocument();
    for (const name of ["validate-findings", "validate-coverage-ledger"]) {
      await user.click(
        within(scripts).getByRole("checkbox", { name: `Run skills/security-audit/${name}.cjs` }),
      );
    }
    await user.click(within(scripts).getByRole("button", { name: /Show 2 tests/ }));
    expect(
      within(scripts).getByRole("checkbox", {
        name: "Run skills/security-audit/validate-findings.test.cjs",
      }),
    ).not.toBeChecked();

    const again = screen.getByRole("region", { name: "Sub-agents to name" });
    await user.click(within(again).getByRole("button", { name: "Add 2 sub-agents" }));
    expect(within(again).getAllByText("Named")).toHaveLength(2);
    expect(within(again).queryByRole("button")).not.toBeInTheDocument();
    expect(within(nav).getByRole("button", { name: /research/ })).toBeInTheDocument();

    await user.click(within(nav).getByRole("button", { name: /^Settings/ }));
    await user.click(screen.getByRole("switch", { name: "Only named sub-agents" }));

    await user.click(screen.getByRole("button", { name: "Review and save" }));
    const dialog = await screen.findByRole("dialog", { name: "Save these changes?" });
    await user.click(within(dialog).getByRole("button", { name: "Save" }));
    await waitFor(() => expect(ipc.saveAgentFiles).toHaveBeenCalled());
    const changes: { path: string; text: string | null }[] = ipc.saveAgentFiles.mock.calls[0][2];
    expect(JSON.parse(changes.find((c) => c.path === "agent.json")!.text!)).toMatchObject({
      onlyNamedSubagents: true,
      plugins: [
        {
          name: "security-audit-skill",
          only: ["skills/security-audit"],
          tools: [
            "skills/security-audit/validate-findings.cjs",
            "skills/security-audit/validate-coverage-ledger.cjs",
          ],
        },
      ],
    });
    const research = changes.find((c) => c.path === "subagents/research.md")!.text!;
    expect(research).toContain("name: research\n");
    expect(research).toContain("description: A delegated agent for focused source exploration\n");
    expect(changes.find((c) => c.path === "subagents/general.md")!.text).toContain(
      "description: The general agent the security-audit skill hands work to.",
    );
  });

  it("says when an agent uses a plugin that isn't in the library", async () => {
    const user = userEvent.setup();
    const files = makeAgentFiles();
    ipc.agentFiles.mockResolvedValue({
      ...files,
      def: { ...files.def!, plugins: [{ name: "gone" }] },
    });
    renderApp("/agents/agents/bug-triage?tab=agent");

    const nav = await screen.findByRole("navigation", { name: "Agent files" });
    await user.click(within(nav).getByRole("button", { name: /Plugins/ }));
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("gone isn't in the library");
    await user.click(within(alert).getByRole("button", { name: "Stop using it" }));
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(screen.getByText("1 unsaved change")).toBeInTheDocument();
  });

  it("opens a skill to read how it works, with its files and scripts", async () => {
    const user = userEvent.setup();
    const plugin = makePlugin();
    plugin.contents!.scripts[0].tickedBy = ["bug-triage"];
    ipc.pluginLibrary.mockResolvedValue(library([plugin]));
    ipc.pluginItem.mockResolvedValue({
      plugin: "kit",
      kind: "skills",
      item: plugin.contents!.skills[0]!,
      files: [
        {
          path: "SKILL.md",
          size: 120,
          text: "---\nname: tdd\ndescription: Test first.\n---\n# Test first\n\nRead [the notes](refs/notes.md) before you start.\n",
          truncated: false,
        },
        { path: "refs/notes.md", size: 20, text: "Red, green, refactor.", truncated: false },
        { path: "check.cjs", size: 30, text: "console.log('ok');\n", truncated: false },
        { path: "logo.png", size: 900, text: null, truncated: false },
      ],
      scripts: plugin.contents!.scripts.slice(0, 1),
      usedBy: ["bug-triage"],
    });
    const { router } = renderApp("/plugins/agents/kit");

    const skills = await screen.findByRole("region", { name: "Skills" });
    await user.click(within(skills).getByRole("link", { name: "tdd" }));
    await waitFor(() =>
      expect(router.state.location.pathname).toBe("/plugins/agents/kit/skills/tdd"),
    );
    expect(ipc.pluginItem).toHaveBeenCalledWith("agents", "kit", "skills/tdd");
    expect(await screen.findByRole("heading", { name: "tdd" })).toBeInTheDocument();
    expect(screen.getByRole("navigation", { name: "Breadcrumb" })).toHaveTextContent(
      "DevSpace/Plugins/kit/tdd",
    );
    expect(screen.getByText("Loaded by")).toBeInTheDocument();

    // SKILL.md, rendered, its front matter apart.
    const skill = screen.getByRole("article", { name: "SKILL.md" });
    expect(within(skill).getByRole("heading", { name: "Test first" })).toBeInTheDocument();
    expect(within(skill).getByText("description")).toBeInTheDocument();
    expect(skill).not.toHaveTextContent("---");

    // A link to a file beside it opens that file.
    await user.click(within(skill).getByRole("link", { name: "the notes" }));
    expect(await screen.findByRole("article", { name: "refs/notes.md" })).toHaveTextContent(
      "Red, green, refactor.",
    );
    expect(router.state.location.search).toBe("?file=refs%2Fnotes.md");

    // Code as text, a binary file not at all.
    const files = screen.getByRole("navigation", { name: "Files" });
    await user.click(within(files).getByRole("button", { name: "logo.png" }));
    expect(screen.getByRole("article", { name: "logo.png" })).toHaveTextContent(/isn't text/);
    const scripts = screen.getByRole("region", { name: "Scripts" });
    expect(scripts).toHaveTextContent("Ticked by bug-triage");
    await user.click(within(scripts).getByRole("button", { name: "check.cjs" }));
    expect(screen.getByRole("article", { name: "check.cjs" })).toHaveTextContent(
      "console.log('ok');",
    );
  });
});

const chatState = (p: Partial<ClaudeChatPlugin> = {}): ClaudeChatPlugin => ({
  name: "kit",
  on: false,
  folder: "~/Library/Application Support/DevSpace/chat-skills/kit",
  export: null,
  error: null,
  ...p,
});

describe("Plugins in Claude chat", () => {
  it("exports a plugin's skills from the list, then shows what to upload", async () => {
    const user = userEvent.setup();
    const plugin = makePlugin();
    ipc.pluginLibrary.mockResolvedValue(library([plugin]));
    ipc.claudeChatPlugins.mockResolvedValue([chatState()]);
    const exported = chatState({
      on: true,
      export: {
        commit: plugin.commit,
        skills: [
          { name: "tdd", file: "tdd.zip", problem: null },
          {
            name: "babysit",
            file: null,
            problem: "It has no description, which claude.ai needs.",
          },
        ],
      },
    });
    ipc.setClaudeChatPlugin.mockResolvedValue([exported]);
    renderApp("/plugins");

    const row = await screen.findByRole("group", { name: "Use in" });
    expect(within(row).getByRole("switch", { name: "In Claude Code: kit" })).toBeInTheDocument();
    const toggle = within(row).getByRole("switch", { name: "In Claude chat: kit" });
    await waitFor(() => expect(toggle).toBeEnabled());
    await user.click(toggle);
    await waitFor(() =>
      expect(ipc.setClaudeChatPlugin).toHaveBeenCalledWith("agents", "kit", true),
    );
    await waitFor(() => expect(toggle).toBeChecked());

    ipc.claudeChatPlugins.mockResolvedValue([exported]);
    await user.click(screen.getByRole("link", { name: /kit/ }));
    const section = await screen.findByRole("region", { name: "In Claude chat" });
    expect(section).toHaveTextContent("1 skill exported at 0123456");
    expect(within(section).getByRole("list", { name: "Exported skills" })).toHaveTextContent(
      "tdd.zip",
    );
    expect(within(section).getByRole("list", { name: "Not exported" })).toHaveTextContent(
      "babysit not exported: It has no description",
    );
    await user.click(within(section).getByRole("button", { name: "Show in Finder" }));
    expect(ipc.revealChatSkills).toHaveBeenCalledWith("agents", "kit");
    await user.click(within(section).getByRole("button", { name: "Open claude.ai's Skills" }));
    expect(ipc.openUrl).toHaveBeenCalledWith("https://claude.ai/settings/capabilities");
  });

  it("offers to export again when the pin has moved, and says removing deletes the zips", async () => {
    const user = userEvent.setup();
    ipc.pluginLibrary.mockResolvedValue(library([makePlugin()]));
    ipc.claudeChatPlugins.mockResolvedValue([
      chatState({
        on: true,
        export: { commit: LATEST, skills: [{ name: "tdd", file: "tdd.zip", problem: null }] },
      }),
    ]);
    ipc.setClaudeChatPlugin.mockResolvedValue([chatState({ on: true })]);
    renderApp("/plugins/agents/kit");

    const section = await screen.findByRole("region", { name: "In Claude chat" });
    expect(await within(section).findByText(/the pin/)).toHaveTextContent(
      "Exported at fedcba9; the pin is 0123456.",
    );
    await user.click(within(section).getByRole("button", { name: "Export again" }));
    await waitFor(() =>
      expect(ipc.setClaudeChatPlugin).toHaveBeenCalledWith("agents", "kit", true),
    );

    await user.click(screen.getByRole("button", { name: "Remove" }));
    const dialog = await screen.findByRole("dialog", { name: "Remove kit?" });
    expect(dialog).toHaveTextContent("remove its skills from claude.ai yourself");
  });

  it("can't export a plugin with no skills", async () => {
    const plugin = makePlugin();
    plugin.contents!.skills = [];
    ipc.pluginLibrary.mockResolvedValue(library([plugin]));
    ipc.claudeChatPlugins.mockResolvedValue([chatState()]);
    renderApp("/plugins/agents/kit");
    const section = await screen.findByRole("region", { name: "In Claude chat" });
    expect(await within(section).findByText(/chat takes skills only/)).toBeInTheDocument();
    expect(within(section).getByRole("switch")).toBeDisabled();
  });
});
