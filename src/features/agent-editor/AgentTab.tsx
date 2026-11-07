import { useId, useMemo, useState, type ReactNode } from "react";
import { useNavigate } from "react-router";
import {
  CircleAlert,
  ExternalLink,
  FileText,
  FolderOpen,
  Lock,
  MessageSquareText,
  Play,
  Plug,
  Plus,
  Puzzle,
  RotateCcw,
  History,
  FlaskConical,
  Scale,
  SquareTerminal,
  Trash2,
  Workflow,
} from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogBody,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Segmented } from "@/components/ui/segmented";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Skeleton } from "@/components/ui/skeleton";
import { Switch } from "@/components/ui/switch";
import { TagInput } from "@/components/ui/tag-input";
import { toast } from "@/components/ui/toast-store";
import { CodeEditor } from "@/features/config/CodeEditor";
import { ConflictBanner } from "@/features/config/ConflictBanner";
import { DiffView } from "@/features/outputs/DiffView";
import {
  IpcError,
  ipc,
  type AgentDef,
  type AgentFiles,
  type AgentInput,
  type VersionFile,
  type SpottedRole,
} from "@/lib/ipc";
import { cn } from "@/lib/utils";
import {
  checkDef,
  defFromJson,
  formatAgentJson,
  isSlug,
  sameDef,
  samePlugins,
  sameTools,
  sameInputs,
  sameConnectors,
  roleFileName,
  roleSubagentTemplate,
  skillTemplate,
  subagentTemplate,
  unifiedDiff,
} from "./model";
import { AgentCanvas } from "./AgentCanvas";
import { subagentTools, withSubagentTool } from "./canvas";
import { ConnectorPicker } from "./ConnectorPicker";
import { DeleteAgent } from "./DeleteAgent";
import { InputsEditor } from "./InputsEditor";
import { PluginPicker } from "./PluginPicker";
import { DuplicateAgent, VersionsPanel } from "./Versions";
import { EvaluatePanel } from "./Evaluate";
import { TestsPanel } from "./Tests";
import { ToolPicker } from "./ToolPicker";
import { useAgentFiles, useSaveAgentFiles } from "./queries";
import { useStartRun } from "@/features/runs/queries";
import { useProjects } from "@/lib/queries";
import { ModelSelect } from "@/features/settings/accounts/ModelSelect";

/** A runner agent's own files: its settings, skill, sub-agents and extra skills. */
export function AgentTab({ projectId, agentId }: { projectId: string; agentId: string }) {
  const query = useAgentFiles(projectId, agentId);
  if (query.isPending) return <Skeleton className="h-96 w-full" />;
  if (query.error) {
    return <p className="text-sm text-error">Couldn't read this agent: {query.error.message}</p>;
  }
  // A new read (after a save or a reload) starts the editor afresh.
  const key = query.data.files.map((f) => `${f.path}@${f.version}`).join("|");
  return (
    <AgentEditor
      key={key}
      projectId={projectId}
      files={query.data}
      onReload={() => void query.refetch()}
    />
  );
}

type Change = { path: string; before: string | null; after: string | null };

const SETTINGS = "settings";
const GUARDRAILS = "guardrails";
const PLUGINS = "plugins";
const TOOLS = "tools";
const INPUTS = "inputs";
const CONNECTORS = "connectors";
const VERSIONS = "versions";
const TESTS = "tests";
const EVALUATE = "evaluate";
const CANVAS = "canvas";

function panelTitle(target: string): string {
  if (target === SETTINGS) return "Settings";
  if (target === PLUGINS) return "Plugins";
  if (target === TOOLS) return "Tools";
  if (target === INPUTS) return "Inputs";
  if (target === CONNECTORS) return "Connectors";
  if (target === VERSIONS) return "Versions";
  if (target === TESTS) return "Tests";
  if (target === EVALUATE) return "Evaluate";
  if (target === GUARDRAILS) return "Guardrails";
  return target;
}

function AgentEditor({
  projectId,
  files,
  onReload,
}: {
  projectId: string;
  files: AgentFiles;
  onReload: () => void;
}) {
  const save = useSaveAgentFiles(projectId, files.id);
  const original = useMemo(() => new Map(files.files.map((f) => [f.path, f])), [files]);
  const [def, setDef] = useState<AgentDef | null>(files.def);
  // Edited text by path; `null` is a file to remove.
  const [drafts, setDrafts] = useState<Record<string, string | null>>({});
  const [selected, setSelected] = useState(files.def ? CANVAS : "SKILL.md");
  const [canvasOpen, setCanvasOpen] = useState<{ key: string; target: string } | null>(null);
  const [editorKey, setEditorKey] = useState(0);
  const [reviewing, setReviewing] = useState(false);
  // Save and run: the review dialog saves, then starts the run.
  const [andRun, setAndRun] = useState(false);
  const [conflict, setConflict] = useState(false);
  const tryIt = useTryIt(projectId, files.id);
  const projectsList = useProjects();
  const agentIds =
    projectsList.data?.find((p) => p.id === projectId)?.manifest?.tools.map((t) => t.id) ?? [];
  const clients = projectsList.data?.find((p) => p.id === projectId)?.clients ?? [];

  const exists = (path: string) => original.get(path)?.version !== "missing";
  const textOf = (path: string) =>
    path in drafts ? (drafts[path] ?? "") : (original.get(path)?.text ?? "");

  const changes: Change[] = [];
  if (def && files.def && !sameDef(def, files.def)) {
    changes.push({
      path: "agent.json",
      before: original.get("agent.json")?.text ?? null,
      after: formatAgentJson(def),
    });
  }
  for (const [path, after] of Object.entries(drafts)) {
    const before = exists(path) ? (original.get(path)?.text ?? null) : null;
    if (after !== before) changes.push({ path, before, after });
  }
  const changedPaths = new Set(changes.map((c) => c.path));
  const errors = def ? checkDef(def) : {};
  const invalid = Object.keys(errors).length > 0;

  const docs = [
    ...files.files.map((f) => f.path).filter((p) => p !== "agent.json"),
    ...Object.keys(drafts).filter((p) => !original.has(p)),
  ];
  const subagents = docs.filter((p) => p.startsWith("subagents/")).sort();
  const skills = docs.filter((p) => p.startsWith("skills/")).sort();

  const discard = () => {
    setDef(files.def);
    setDrafts({});
    setEditorKey((k) => k + 1);
    if (
      ![
        CANVAS,
        SETTINGS,
        GUARDRAILS,
        PLUGINS,
        TOOLS,
        INPUTS,
        CONNECTORS,
        VERSIONS,
        TESTS,
        EVALUATE,
      ].includes(selected) &&
      !original.has(selected)
    ) {
      setSelected(files.def ? CANVAS : "SKILL.md");
    }
    if (canvasOpen && !original.has(canvasOpen.target) && !canvasOpen.target.match(/^[a-z]+$/)) {
      setCanvasOpen(null);
    }
  };

  const add = (folder: "subagents" | "skills", name: string) => {
    const path = `${folder}/${name}.md`;
    setDrafts((d) => ({
      ...d,
      [path]: folder === "subagents" ? subagentTemplate(name) : skillTemplate(name),
    }));
    setSelected(path);
  };

  // A named sub-agent for each role a ticked plugin skill starts.
  const nameRoles = (roles: { role: SpottedRole; item: string }[]) => {
    const added = roles.map(({ role }) => roleFileName(role.name));
    setDrafts((d) => {
      const next = { ...d };
      for (const { role, item } of roles) {
        next[`subagents/${roleFileName(role.name)}.md`] = roleSubagentTemplate(role, item);
      }
      return next;
    });
    toast(`Added ${added.join(", ")} as sub-agents`, {
      description: "Unsaved: review and save to keep them.",
    });
  };

  const remove = (path: string) => {
    setDrafts((d) => {
      const next = { ...d };
      if (original.has(path) && exists(path)) next[path] = null;
      else delete next[path];
      return next;
    });
    if (!original.has(path)) setSelected("SKILL.md");
  };

  const restore = (path: string) =>
    setDrafts((d) => {
      const next = { ...d };
      delete next[path];
      return next;
    });

  const panel = (sel: string) =>
    sel === SETTINGS ? (
      <div className="flex flex-col gap-8">
        {def ? (
          <SettingsForm def={def} errors={errors} onChange={setDef} />
        ) : (
          <EditedOutside projectId={projectId} files={files} />
        )}
        {files.def && (
          <DuplicateAgent
            projectId={projectId}
            agentId={files.id}
            name={files.def.name}
            taken={agentIds}
          />
        )}
        <DeleteAgent projectId={projectId} agentId={files.id} name={files.def?.name ?? files.id} />
      </div>
    ) : sel === TESTS ? (
      def ? (
        <TestsPanel projectId={projectId} agentId={files.id} def={def} clients={clients} />
      ) : (
        <EditedOutside projectId={projectId} files={files} />
      )
    ) : sel === EVALUATE ? (
      <EvaluatePanel projectId={projectId} agentId={files.id} />
    ) : sel === VERSIONS ? (
      <VersionsPanel projectId={projectId} agentId={files.id} onRestore={restoreVersion} />
    ) : sel === INPUTS ? (
      def ? (
        <section aria-label="Inputs" className="flex max-w-[720px] flex-col gap-4">
          <InputsEditor
            value={def.inputs}
            error={errors.inputs}
            onChange={(inputs) => setDef({ ...def, inputs })}
          />
        </section>
      ) : (
        <EditedOutside projectId={projectId} files={files} />
      )
    ) : sel === CONNECTORS ? (
      def ? (
        <ConnectorPicker
          projectId={projectId}
          value={def.connectors}
          ticket={def.context.ticket}
          onChange={(connectors) => setDef({ ...def, connectors })}
        />
      ) : (
        <EditedOutside projectId={projectId} files={files} />
      )
    ) : sel === TOOLS ? (
      def ? (
        <ToolPicker
          projectId={projectId}
          value={def.tools}
          onChange={(tools) => setDef({ ...def, tools })}
        />
      ) : (
        <EditedOutside projectId={projectId} files={files} />
      )
    ) : sel === PLUGINS ? (
      def ? (
        <PluginPicker
          projectId={projectId}
          value={def.plugins}
          onChange={(plugins) => setDef({ ...def, plugins })}
          subagents={subagents
            .filter((p) => drafts[p] !== null)
            .map((p) => p.slice("subagents/".length, -".md".length))}
          onNameRoles={nameRoles}
        />
      ) : (
        <EditedOutside projectId={projectId} files={files} />
      )
    ) : sel === GUARDRAILS ? (
      <Guardrails files={files} />
    ) : (
      <FilePanel
        key={`${sel}#${editorKey}`}
        path={sel}
        text={textOf(sel)}
        removed={drafts[sel] === null}
        changed={changedPaths.has(sel)}
        isNew={!exists(sel)}
        onChange={(text) => setDrafts((d) => ({ ...d, [sel]: text }))}
        onRemove={sel === "SKILL.md" ? undefined : () => remove(sel)}
        onRestore={() => restore(sel)}
      />
    );

  const addSubagentTool = (path: string, tool: string) => {
    const next = withSubagentTool(textOf(path), tool);
    if (next === null) {
      toast(
        subagentTools(textOf(path)) === null
          ? `${path.slice("subagents/".length, -3)} already has every tool the agent has`
          : `${path.slice("subagents/".length, -3)} already has ${tool}`,
      );
      return;
    }
    setDrafts((d) => ({ ...d, [path]: next }));
    toast(`Gave ${path.slice("subagents/".length, -3)} ${tool}`, {
      description: "Unsaved: review and save to keep it.",
    });
  };

  /** Puts a version's own files into the editor as unsaved changes. */
  const restoreVersion = (versionFiles: VersionFile[]) => {
    const next: Record<string, string | null> = {};
    for (const f of versionFiles) {
      if (f.path === "agent.json") {
        try {
          setDef(defFromJson(f.text));
        } catch {
          toast("That version's agent.json can't be read", { variant: "error" });
        }
      } else {
        next[f.path] = f.text;
      }
    }
    for (const f of files.files) {
      const own = f.path.startsWith("subagents/") || f.path.startsWith("skills/");
      if (own && !versionFiles.some((v) => v.path === f.path)) next[f.path] = null;
    }
    setDrafts(next);
    setEditorKey((k) => k + 1);
    setSelected(SETTINGS);
  };

  const submit = async () => {
    const running = andRun;
    try {
      await save.mutateAsync(
        changes.map((c) => ({
          path: c.path,
          version: original.get(c.path)?.version ?? "missing",
          text: c.after,
        })),
      );
    } catch (err) {
      setReviewing(false);
      if (err instanceof IpcError && err.error.kind === "conflict") setConflict(true);
      else toast("Couldn't save", { description: (err as Error).message, variant: "error" });
      return;
    }
    setReviewing(false);
    toast(`Saved ${def?.name ?? files.id}`, { variant: "success" });
    // The editor starts afresh after a save; the run goes on regardless.
    if (running) await tryIt.run(def?.inputs ?? []);
  };

  const saveAndRun = () => {
    if (changes.length) {
      setAndRun(true);
      setReviewing(true);
    } else {
      void tryIt.run(def?.inputs ?? []);
    }
  };

  return (
    <div className="flex flex-col gap-4">
      {conflict && <ConflictBanner name="One of the agent's files" onReload={onReload} />}
      {def && (
        <TryItBar
          tryIt={tryIt}
          ticket={def.context.ticket}
          agentInputs={def.inputs}
          changed={changes.length > 0}
          disabled={invalid || conflict || save.isPending}
          onRun={saveAndRun}
        />
      )}
      <div className="grid grid-cols-[200px_minmax(0,1fr)] gap-8">
        <nav aria-label="Agent files" className="flex flex-col gap-4 text-sm">
          <NavGroup>
            {files.def && (
              <NavItem current={selected === CANVAS} onClick={() => setSelected(CANVAS)}>
                <Workflow className="size-3.5" strokeWidth={1.5} />
                Canvas
              </NavItem>
            )}
            <NavItem
              current={selected === SETTINGS}
              onClick={() => setSelected(SETTINGS)}
              changed={changedPaths.has("agent.json")}
              warning={!files.def}
            >
              Settings
            </NavItem>
            <NavItem
              current={selected === "SKILL.md"}
              onClick={() => setSelected("SKILL.md")}
              changed={changedPaths.has("SKILL.md")}
            >
              Skill
            </NavItem>
          </NavGroup>
          <FileGroup
            title="Sub-agents"
            folder="subagents"
            paths={subagents}
            selected={selected}
            drafts={drafts}
            changed={changedPaths}
            onSelect={setSelected}
            onAdd={(name) => add("subagents", name)}
          />
          <FileGroup
            title="Extra skills"
            folder="skills"
            paths={skills}
            selected={selected}
            drafts={drafts}
            changed={changedPaths}
            onSelect={setSelected}
            onAdd={(name) => add("skills", name)}
          />
          <NavGroup>
            <NavItem
              current={selected === INPUTS}
              onClick={() => setSelected(INPUTS)}
              changed={!!def && !!files.def && !sameInputs(def, files.def)}
              warning={!!errors.inputs}
            >
              <MessageSquareText className="size-3.5" strokeWidth={1.5} />
              Inputs
              {!!def?.inputs.length && (
                <span className="font-mono text-xs text-fg-subtle">{def.inputs.length}</span>
              )}
            </NavItem>
            <NavItem
              current={selected === CONNECTORS}
              onClick={() => setSelected(CONNECTORS)}
              changed={!!def && !!files.def && !sameConnectors(def, files.def)}
            >
              <Plug className="size-3.5" strokeWidth={1.5} />
              Connectors
              {!!def && Object.keys(def.connectors).length > 0 && (
                <span className="font-mono text-xs text-fg-subtle">
                  {Object.keys(def.connectors).length}
                </span>
              )}
            </NavItem>
            <NavItem
              current={selected === TOOLS}
              onClick={() => setSelected(TOOLS)}
              changed={!!def && !!files.def && !sameTools(def, files.def)}
            >
              <SquareTerminal className="size-3.5" strokeWidth={1.5} />
              Tools
              {!!def?.tools.length && (
                <span className="font-mono text-xs text-fg-subtle">{def.tools.length}</span>
              )}
            </NavItem>
            <NavItem
              current={selected === PLUGINS}
              onClick={() => setSelected(PLUGINS)}
              changed={!!def && !!files.def && !samePlugins(def, files.def)}
            >
              <Puzzle className="size-3.5" strokeWidth={1.5} />
              Plugins
              {!!def?.plugins.length && (
                <span className="font-mono text-xs text-fg-subtle">{def.plugins.length}</span>
              )}
            </NavItem>
          </NavGroup>
          <NavGroup>
            <NavItem current={selected === TESTS} onClick={() => setSelected(TESTS)}>
              <FlaskConical className="size-3.5" strokeWidth={1.5} />
              Tests
            </NavItem>
            <NavItem current={selected === EVALUATE} onClick={() => setSelected(EVALUATE)}>
              <Scale className="size-3.5" strokeWidth={1.5} />
              Evaluate
            </NavItem>
            <NavItem current={selected === VERSIONS} onClick={() => setSelected(VERSIONS)}>
              <History className="size-3.5" strokeWidth={1.5} />
              Versions
            </NavItem>
            <NavItem current={selected === GUARDRAILS} onClick={() => setSelected(GUARDRAILS)}>
              <Lock className="size-3.5" strokeWidth={1.5} />
              Guardrails
            </NavItem>
          </NavGroup>
        </nav>

        <div className="flex min-w-0 flex-col gap-4">
          {selected === CANVAS && def ? (
            <div className="flex flex-col gap-4">
              <AgentCanvas
                projectId={projectId}
                agentId={files.id}
                def={def}
                paths={docs}
                textOf={textOf}
                changed={changedPaths}
                current={canvasOpen?.key ?? null}
                onOpen={(key, target) =>
                  setCanvasOpen((open) => (open?.key === key ? null : { key, target }))
                }
                onAddTool={addSubagentTool}
                onAddRole={(role) => nameRoles([role])}
              />
              {canvasOpen ? (
                <section
                  aria-label="Canvas panel"
                  className="flex flex-col gap-3 rounded-md border border-border p-4"
                >
                  <div className="flex items-center justify-between">
                    <span className="text-xs font-medium text-fg-subtle">
                      {panelTitle(canvasOpen.target)}
                    </span>
                    <Button size="sm" variant="ghost" onClick={() => setCanvasOpen(null)}>
                      Close
                    </Button>
                  </div>
                  {panel(canvasOpen.target)}
                </section>
              ) : (
                <p className="text-xs text-fg-subtle">
                  Click a box to edit it here. Drag a tool from Tools onto a sub-agent to give it
                  that tool. A plugin's roles join the sub-agents that fill them.
                </p>
              )}
            </div>
          ) : (
            panel(selected)
          )}

          <div className="flex h-12 items-center justify-between gap-4 border-t border-border pt-3">
            <span className={cn("text-xs", invalid ? "text-error" : "text-fg-subtle")}>
              {invalid
                ? errors.inputs
                  ? "Fix the inputs before saving."
                  : "Fix the settings marked in red before saving."
                : changes.length
                  ? `${changes.length} unsaved ${changes.length === 1 ? "change" : "changes"}`
                  : `Saved in ${files.displayDir}`}
            </span>
            <div className="flex items-center gap-2">
              {changes.length > 0 && (
                <Button variant="ghost" onClick={discard}>
                  Discard
                </Button>
              )}
              <Button
                variant="primary"
                disabled={!changes.length || invalid || conflict || save.isPending}
                onClick={() => setReviewing(true)}
              >
                Review and save
              </Button>
            </div>
          </div>
        </div>
      </div>

      <Dialog
        open={reviewing}
        onOpenChange={(open) => {
          setReviewing(open);
          if (!open) setAndRun(false);
        }}
      >
        <DialogContent className="max-w-3xl">
          <DialogHeader>
            <DialogTitle>Save these changes?</DialogTitle>
            <DialogDescription>
              {changes.length} {changes.length === 1 ? "file" : "files"} in {files.displayDir}. The
              next run uses them.
            </DialogDescription>
          </DialogHeader>
          <DialogBody className="max-h-[60vh] overflow-y-auto">
            <DiffView
              diff={changes.map((c) => unifiedDiff(c.path, c.before, c.after)).join("\n")}
            />
          </DialogBody>
          <DialogFooter>
            <Button
              onClick={() => {
                setReviewing(false);
                setAndRun(false);
              }}
            >
              Cancel
            </Button>
            <Button
              variant="primary"
              onClick={() => void submit()}
              disabled={save.isPending || tryIt.starting}
            >
              {andRun ? "Save and run" : "Save"}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </div>
  );
}

type TryIt = ReturnType<typeof useTryIt>;

/** The client and ticket to try the agent on, remembered per agent. */
function useTryIt(projectId: string, agentId: string) {
  const navigate = useNavigate();
  const start = useStartRun();
  const projects = useProjects();
  const clients = projects.data?.find((p) => p.id === projectId)?.clients ?? [];
  const storageKey = `devspace.tryIt.${projectId}.${agentId}`;
  type Remembered = { client: string; ticket: string; values: Record<string, string> };
  const [inputs, setInputs] = useState<Remembered>(() => {
    try {
      const saved = JSON.parse(localStorage.getItem(storageKey) ?? "{}") as Partial<Remembered>;
      return {
        client: saved.client ?? "",
        ticket: saved.ticket ?? "",
        values: saved.values ?? {},
      };
    } catch {
      return { client: "", ticket: "", values: {} };
    }
  });
  const set = (patch: Partial<typeof inputs>) =>
    setInputs((now) => {
      const next = { ...now, ...patch };
      try {
        localStorage.setItem(storageKey, JSON.stringify(next));
      } catch {
        // Remembering is a convenience only.
      }
      return next;
    });

  const setValue = (name: string, value: string) =>
    set({ values: { ...inputs.values, [name]: value } });

  /** Starts a run with the agent's `agentInputs` as they are now. */
  const run = async (agentInputs: AgentInput[]) => {
    const params: Record<string, string> = { client: inputs.client };
    if (inputs.ticket.trim()) params.target = inputs.ticket.trim();
    for (const i of agentInputs) {
      const v = inputs.values[i.name]?.trim();
      if (v) params[`in_${i.name}`] = v;
    }
    try {
      const r = await start.mutateAsync({
        projectId,
        toolId: agentId,
        inputs: { params, env: {} },
        confirmed: false,
      });
      void navigate(`/runs/${r.id}`);
    } catch (err) {
      const description =
        err instanceof IpcError && err.error.kind === "invalidInputs"
          ? Object.values(err.error.message).join(" ")
          : (err as Error).message;
      toast("Couldn't start the run", { description, variant: "error" });
    }
  };

  return { clients, inputs, set, setValue, run, starting: start.isPending };
}

function TryItBar({
  tryIt,
  ticket,
  agentInputs,
  changed,
  disabled,
  onRun,
}: {
  tryIt: TryIt;
  ticket: boolean;
  agentInputs: AgentInput[];
  changed: boolean;
  disabled: boolean;
  onRun: () => void;
}) {
  const { clients, inputs, set, setValue, starting } = tryIt;
  const missing = agentInputs.some(
    (i) => i.required && !i.default && !inputs.values[i.name]?.trim(),
  );
  const ready = !!inputs.client && (!ticket || !!inputs.ticket.trim()) && !missing;
  return (
    <section
      aria-label="Try it"
      className="flex flex-wrap items-center gap-3 rounded-md border border-border bg-bg-subtle px-4 py-3"
    >
      <span className="text-sm font-medium text-fg">Try it</span>
      <Select value={inputs.client || undefined} onValueChange={(client) => set({ client })}>
        <SelectTrigger aria-label="Client" className="w-48">
          <SelectValue placeholder={clients.length ? "Client" : "No clients found"} />
        </SelectTrigger>
        <SelectContent>
          {clients.map((c) => (
            <SelectItem key={c} value={c}>
              {c}
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
      {ticket && (
        <Input
          aria-label="Ticket"
          placeholder="DE-3215"
          value={inputs.ticket}
          onChange={(e) => set({ ticket: e.target.value })}
          className="w-36 font-mono"
        />
      )}
      {agentInputs.map((i) => (
        <TryItInput
          key={i.name}
          input={i}
          value={inputs.values[i.name] ?? ""}
          onChange={(v) => setValue(i.name, v)}
        />
      ))}
      <Button size="sm" disabled={!ready || disabled || starting} onClick={onRun}>
        <Play strokeWidth={1.5} />
        {changed ? "Save and run" : "Run"}
      </Button>
      <span className="text-xs text-fg-subtle">
        {changed
          ? "Shows the diff, saves, then opens the run as it happens."
          : "Opens the run as it happens; refused calls get Allow there."}
      </span>
    </section>
  );
}

/** One of the agent's inputs in the Try it bar. */
function TryItInput({
  input,
  value,
  onChange,
}: {
  input: AgentInput;
  value: string;
  onChange: (value: string) => void;
}) {
  const label = `${input.label}${input.required ? "" : " (optional)"}`;
  switch (input.kind) {
    case "choice":
      return (
        <Select value={value || input.default || undefined} onValueChange={onChange}>
          <SelectTrigger aria-label={input.label} className="w-40">
            <SelectValue placeholder={label} />
          </SelectTrigger>
          <SelectContent>
            {(input.options ?? []).map((o) => (
              <SelectItem key={o} value={o}>
                {o}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
      );
    case "longText":
      return (
        <textarea
          aria-label={input.label}
          placeholder={input.default || label}
          value={value}
          onChange={(e) => onChange(e.target.value)}
          rows={2}
          className="focus-ring min-h-8 w-full basis-full rounded-sm border border-border bg-bg px-3 py-1.5 text-sm text-fg placeholder:text-fg-subtle hover:border-border-strong"
        />
      );
    case "file":
      return (
        <span className="flex items-center gap-1.5">
          <Input
            aria-label={input.label}
            placeholder={label}
            value={value}
            onChange={(e) => onChange(e.target.value)}
            className="w-56 font-mono text-xs"
          />
          <Button
            size="sm"
            variant="ghost"
            onClick={() =>
              void ipc
                .pickFile(`Choose ${input.label}`)
                .then((path) => path && onChange(path))
                .catch(() => {})
            }
          >
            Choose…
          </Button>
        </span>
      );
    default:
      return (
        <Input
          aria-label={input.label}
          placeholder={input.default || label}
          value={value}
          onChange={(e) => onChange(e.target.value)}
          className="w-48"
        />
      );
  }
}

function NavGroup({ title, children }: { title?: string; children: ReactNode }) {
  return (
    <div className="flex flex-col gap-0.5">
      {title && <span className="px-2 pb-1 text-xs font-medium text-fg-subtle">{title}</span>}
      {children}
    </div>
  );
}

function NavItem({
  current,
  onClick,
  changed,
  warning,
  removed,
  children,
}: {
  current: boolean;
  onClick: () => void;
  changed?: boolean;
  warning?: boolean;
  removed?: boolean;
  children: ReactNode;
}) {
  return (
    <button
      type="button"
      aria-current={current ? "page" : undefined}
      onClick={onClick}
      className={cn(
        "focus-ring flex h-8 items-center gap-2 rounded-sm px-2 text-left text-fg-muted transition-colors hover:bg-bg-hover hover:text-fg",
        current && "bg-bg-hover text-fg",
        removed && "line-through",
      )}
    >
      <span className="flex min-w-0 flex-1 items-center gap-2 truncate">{children}</span>
      {warning && <CircleAlert className="size-3.5 text-warning" strokeWidth={1.5} />}
      {changed && (
        <span aria-label="Unsaved" className="size-1.5 shrink-0 rounded-full bg-warning" />
      )}
    </button>
  );
}

function FileGroup({
  title,
  folder,
  paths,
  selected,
  drafts,
  changed,
  onSelect,
  onAdd,
}: {
  title: string;
  folder: "subagents" | "skills";
  paths: string[];
  selected: string;
  drafts: Record<string, string | null>;
  changed: Set<string>;
  onSelect: (path: string) => void;
  onAdd: (name: string) => void;
}) {
  const [adding, setAdding] = useState(false);
  const [name, setName] = useState("");
  const taken = paths.includes(`${folder}/${name}.md`);
  const error = !name
    ? null
    : !isSlug(name)
      ? "Lowercase letters, digits and dashes."
      : taken
        ? "That name is taken."
        : null;
  const noun = folder === "subagents" ? "sub-agent" : "skill";

  return (
    <NavGroup title={title}>
      {paths.map((path) => (
        <NavItem
          key={path}
          current={selected === path}
          onClick={() => onSelect(path)}
          changed={changed.has(path)}
          removed={drafts[path] === null}
        >
          <span className="truncate font-mono text-xs">
            {path.slice(folder.length + 1, -".md".length)}
          </span>
        </NavItem>
      ))}
      {adding ? (
        <form
          className="flex flex-col gap-1 px-1 pt-1"
          onSubmit={(e) => {
            e.preventDefault();
            if (!name || error) return;
            onAdd(name);
            setName("");
            setAdding(false);
          }}
        >
          <Input
            autoFocus
            aria-label={`New ${noun}'s name`}
            placeholder={folder === "subagents" ? "spec-reviewer" : "house-style"}
            value={name}
            onChange={(e) => setName(e.target.value)}
            onKeyDown={(e) => e.key === "Escape" && setAdding(false)}
            className={cn("h-7 font-mono text-xs", error && "border-error/60")}
          />
          {error && <span className="text-xs text-error">{error}</span>}
        </form>
      ) : (
        <button
          type="button"
          onClick={() => setAdding(true)}
          className="focus-ring flex h-8 items-center gap-2 rounded-sm px-2 text-left text-fg-subtle transition-colors hover:bg-bg-hover hover:text-fg"
        >
          <Plus className="size-3.5" strokeWidth={1.5} />
          Add {noun}
        </button>
      )}
    </NavGroup>
  );
}

const FILE_HINTS: Record<string, string> = {
  "SKILL.md":
    "What the agent does. It's run as a skill with the arguments the runner gives it: ticket, images, inputs (what you told it for this run, as JSON), report and fields.",
  subagents:
    "A named sub-agent the agent can hand work to. Its front matter names it and the tools it may use; it runs inside the same guardrails.",
  skills: "Another skill the agent may use when it needs it, inside the same guardrails.",
};

function FilePanel({
  path,
  text,
  removed,
  changed,
  isNew,
  onChange,
  onRemove,
  onRestore,
}: {
  path: string;
  text: string;
  removed: boolean;
  changed: boolean;
  isNew: boolean;
  onChange: (text: string) => void;
  onRemove?: () => void;
  onRestore: () => void;
}) {
  const hint = FILE_HINTS[path] ?? FILE_HINTS[path.split("/")[0]];
  return (
    <section aria-label={path} className="flex flex-col gap-3">
      <header className="flex items-start justify-between gap-4">
        <div className="flex min-w-0 flex-col gap-1">
          <div className="flex items-center gap-2">
            <FileText className="size-4 text-fg-muted" strokeWidth={1.5} />
            <h3 className="truncate font-mono text-sm text-fg">{path}</h3>
            {isNew && <Badge variant="success">New</Badge>}
            {changed && !isNew && !removed && <Badge variant="warning">Unsaved</Badge>}
          </div>
          {hint && <p className="text-sm text-fg-muted">{hint}</p>}
        </div>
        {removed ? (
          <Button size="sm" onClick={onRestore}>
            <RotateCcw strokeWidth={1.5} />
            Restore
          </Button>
        ) : (
          onRemove && (
            <Button size="sm" variant="destructive-ghost" onClick={onRemove}>
              <Trash2 strokeWidth={1.5} />
              Remove
            </Button>
          )
        )}
      </header>
      {removed ? (
        <p className="rounded-md border border-border bg-bg-subtle px-4 py-6 text-sm text-fg-muted">
          This file is removed when you save.
        </p>
      ) : (
        <CodeEditor
          value={text}
          onChange={onChange}
          label={path}
          language="markdown"
          className="min-h-96"
        />
      )}
    </section>
  );
}

const WORKSPACES = [
  { value: "none", label: "None" },
  { value: "readOnly", label: "Read-only worktree" },
  { value: "ticket", label: "Ticket worktree" },
  { value: "pullRequest", label: "Pull request" },
] as const;

const WORKSPACE_HINTS: Record<AgentDef["workspace"], string> = {
  none: "No repository: it works in a folder of its own.",
  readOnly: "A fresh worktree of the client's default branch. It can't change it.",
  ticket: "A worktree on its own branch for the ticket, where it may commit. Nothing is pushed.",
  pullRequest:
    "A detached worktree at the pull request's head, with the PR, its threads and its diff. Reset after every run.",
};

const EFFORTS = ["low", "medium", "high", "xhigh", "max"];

function SettingsForm({
  def,
  errors,
  onChange,
}: {
  def: AgentDef;
  errors: Record<string, string>;
  onChange: (def: AgentDef) => void;
}) {
  const set = (patch: Partial<AgentDef>) => onChange({ ...def, ...patch });
  const optional = (value: string) => (value.trim() ? value.trim() : null);

  return (
    <section aria-label="Settings" className="flex max-w-[640px] flex-col gap-6">
      <Field label="Name" error={errors.name}>
        {(id) => (
          <Input
            id={id}
            value={def.name}
            onChange={(e) => set({ name: e.target.value })}
            className={cn(errors.name && "border-error/60")}
          />
        )}
      </Field>
      <Field label="Description" hint="Shown on the Agents page and given to the skill.">
        {(id) => (
          <Input
            id={id}
            value={def.description ?? ""}
            onChange={(e) => set({ description: e.target.value || null })}
          />
        )}
      </Field>
      <Field label="Workspace" hint={WORKSPACE_HINTS[def.workspace]}>
        {() => (
          <Segmented
            aria-label="Workspace"
            value={def.workspace}
            onValueChange={(workspace) => set({ workspace })}
            options={[...WORKSPACES]}
          />
        )}
      </Field>
      <div className="flex flex-col gap-3">
        <Toggle
          label="Fetch the ticket"
          hint="The run names a Jira ticket, and DevSpace saves it as JSON for the agent."
          checked={def.context.ticket}
          onChange={(ticket) => set({ context: { ...def.context, ticket } })}
        />
        <Toggle
          label="Fetch its images"
          hint="Screenshots attached to the ticket, 10 MB at most each."
          checked={def.context.images}
          disabled={!def.context.ticket}
          onChange={(images) => set({ context: { ...def.context, images } })}
        />
      </div>
      <Toggle
        label="Only named sub-agents"
        hint="It hands work only to sub-agents you can see on the canvas (its own and its plugins'). Claude Code's own, such as general-purpose and Explore, are refused and listed under Refused, where Allow can let one through."
        checked={!!def.onlyNamedSubagents}
        onChange={(on) => set({ onlyNamedSubagents: on || undefined })}
      />
      <Field
        label="Permissions"
        hint={
          def.permissions === "edit"
            ? "Read, plus Edit, the project's npm scripts and local git commits in its worktree."
            : "Read and search only, plus writing its report."
        }
      >
        {() => (
          <Segmented
            aria-label="Permissions"
            value={def.permissions}
            onValueChange={(permissions) => set({ permissions })}
            options={[
              { value: "readOnly", label: "Read-only" },
              { value: "edit", label: "Edit" },
            ]}
          />
        )}
      </Field>
      <Field
        label="Extra tools"
        hint="Claude Code permission rules, e.g. Bash(composer:*). The web and timers stay off whatever is listed."
      >
        {(id) => (
          <TagInput
            id={id}
            value={def.extraTools}
            onChange={(extraTools) => set({ extraTools })}
            placeholder="Bash(composer:*)"
          />
        )}
      </Field>
      <Field
        label="Report fields"
        hint="Lines the report must start with, e.g. size and cause, checked after each run."
      >
        {(id) => (
          <TagInput
            id={id}
            value={def.reportFields}
            onChange={(reportFields) => set({ reportFields })}
            placeholder="size"
          />
        )}
      </Field>
      <Field
        label="Orchestrates"
        hint="Tools it may have DevSpace run when started as an orchestration (Pipelines page), as project/tool. It asks through files; each request is checked, runs that publish wait for you, and it's resumed with the results."
      >
        {(id) => (
          <TagInput
            id={id}
            value={def.orchestrates?.tools ?? []}
            onChange={(tools) =>
              set({
                orchestrates: tools.length
                  ? {
                      tools,
                      maxSpawns: def.orchestrates?.maxSpawns ?? 5,
                      maxCostUsd: def.orchestrates?.maxCostUsd ?? 5,
                    }
                  : undefined,
              })
            }
            placeholder="agents/bug-triage"
          />
        )}
      </Field>
      {def.orchestrates && (
        <div className="grid grid-cols-3 gap-4">
          <Field label="Most runs it starts">
            {(id) => (
              <Input
                id={id}
                type="number"
                min={1}
                max={50}
                className="font-mono"
                value={def.orchestrates!.maxSpawns || ""}
                onChange={(e) =>
                  set({
                    orchestrates: {
                      ...def.orchestrates!,
                      maxSpawns: Math.max(0, Math.floor(Number(e.target.value) || 0)),
                    },
                  })
                }
              />
            )}
          </Field>
          <Field label="Most it spends ($)">
            {(id) => (
              <Input
                id={id}
                type="number"
                min={0}
                step={0.5}
                className="font-mono"
                value={def.orchestrates!.maxCostUsd ?? 5}
                onChange={(e) =>
                  set({
                    orchestrates: {
                      ...def.orchestrates!,
                      maxCostUsd: Math.max(0, Number(e.target.value) || 0),
                    },
                  })
                }
              />
            )}
          </Field>
        </div>
      )}
      <Field
        label="Harness"
        hint={
          def.harness === "pi"
            ? "pi, through your Claude Code login, inside DevSpace's own sandbox. Its commands get no network, connectors are read before the run only, and sub-agents aren't loaded."
            : "Claude Code runs the agent, with its own sandbox."
        }
      >
        {(id) => (
          <Select
            value={def.harness ?? "claudeCode"}
            onValueChange={(v) => set({ harness: v === "pi" ? "pi" : undefined })}
          >
            <SelectTrigger id={id} aria-label="Harness" className="w-48">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="claudeCode">Claude Code</SelectItem>
              <SelectItem value="pi">pi</SelectItem>
            </SelectContent>
          </Select>
        )}
      </Field>
      <div className="grid grid-cols-3 gap-4">
        <Field label="Model">
          {(id) => (
            <ModelSelect
              id={id}
              value={def.model ?? ""}
              onChange={(v) => set({ model: v || null })}
            />
          )}
        </Field>
        <Field label="Effort">
          {(id) => (
            <Select
              value={def.effort ?? "default"}
              onValueChange={(v) => set({ effort: v === "default" ? null : v })}
            >
              <SelectTrigger id={id} aria-label="Effort">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value="default">Default</SelectItem>
                {EFFORTS.map((e) => (
                  <SelectItem key={e} value={e}>
                    {e}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>
        <Field label="Max turns" error={errors.maxTurns}>
          {(id) => (
            <Input
              id={id}
              type="number"
              min={1}
              max={500}
              value={Number.isNaN(def.maxTurns) ? "" : def.maxTurns}
              onChange={(e) =>
                set({ maxTurns: e.target.value === "" ? NaN : Number(e.target.value) })
              }
              className={cn("font-mono", errors.maxTurns && "border-error/60")}
            />
          )}
        </Field>
      </div>
      <Field
        label="Claude account"
        hint="One of your accounts in Settings › Claude accounts, else a login made with jira-pickup's login.sh. Empty uses the client's CLAUDE_ACCOUNT, else your normal login. A run can choose another."
      >
        {(id) => (
          <Input
            id={id}
            value={def.account ?? ""}
            placeholder="The client's"
            onChange={(e) => set({ account: optional(e.target.value) })}
            className="font-mono"
          />
        )}
      </Field>
      <Field
        label="Never overlaps with"
        hint="Runs with the same key wait for each other, across agents and tools, e.g. {client}/{target} so two runs on one ticket never overlap. Empty for no key."
      >
        {(id) => (
          <Input
            id={id}
            value={def.concurrency?.key ?? ""}
            placeholder="{client}/{target}"
            onChange={(e) => {
              const key = e.target.value;
              set({
                concurrency: key.trim()
                  ? { key, whenEmpty: def.concurrency?.whenEmpty ?? null }
                  : undefined,
              });
            }}
            className="font-mono"
          />
        )}
      </Field>
    </section>
  );
}

function Field({
  label,
  hint,
  error,
  children,
}: {
  label: string;
  hint?: string;
  error?: string;
  children: (id: string) => ReactNode;
}) {
  const id = useId();
  return (
    <div className="flex flex-col gap-1.5">
      <label htmlFor={id} className="text-sm font-medium text-fg">
        {label}
      </label>
      {children(id)}
      {(error || hint) && (
        <p className={cn("text-xs", error ? "text-error" : "text-fg-muted")}>{error ?? hint}</p>
      )}
    </div>
  );
}

function Toggle({
  label,
  hint,
  checked,
  disabled,
  onChange,
}: {
  label: string;
  hint: string;
  checked: boolean;
  disabled?: boolean;
  onChange: (on: boolean) => void;
}) {
  const id = useId();
  return (
    <div className="flex items-start gap-3">
      <Switch
        id={id}
        checked={checked}
        disabled={disabled}
        onCheckedChange={onChange}
        className="mt-0.5"
      />
      <div className="flex flex-col gap-0.5">
        <label
          htmlFor={id}
          className={cn("text-sm font-medium text-fg", disabled && "text-fg-subtle")}
        >
          {label}
        </label>
        <p className="text-xs text-fg-muted">{hint}</p>
      </div>
    </div>
  );
}

function EditedOutside({ projectId, files }: { projectId: string; files: AgentFiles }) {
  const open = (reveal: boolean) =>
    void ipc
      .openAgentFile(projectId, files.id, "agent.json", reveal)
      .catch((err: Error) =>
        toast("Couldn't open agent.json", { description: err.message, variant: "error" }),
      );
  return (
    <section
      aria-label="Settings"
      className="flex flex-col gap-4 rounded-md border border-warning/40 bg-warning/5 px-5 py-4"
    >
      <div className="flex items-start gap-3">
        <CircleAlert className="mt-0.5 size-4 shrink-0 text-warning" strokeWidth={1.5} />
        <div className="flex flex-col gap-1">
          <h3 className="text-sm font-medium text-fg">Edited outside DevSpace</h3>
          <p className="text-sm text-fg-muted">
            This agent.json isn't something the form can show, so DevSpace won't overwrite it. Fix
            it in your editor; the form comes back once it's valid.
          </p>
          <code className="mt-1 font-mono text-xs break-words text-fg-subtle">{files.outside}</code>
        </div>
      </div>
      <div className="flex gap-2 pl-7">
        <Button size="sm" onClick={() => open(false)}>
          <ExternalLink strokeWidth={1.5} />
          Open
        </Button>
        <Button size="sm" variant="ghost" onClick={() => open(true)}>
          <FolderOpen strokeWidth={1.5} />
          Show in Finder
        </Button>
      </div>
    </section>
  );
}

function Guardrails({ files }: { files: AgentFiles }) {
  return (
    <section aria-label="Guardrails" className="flex flex-col gap-4">
      <div className="flex flex-col gap-1">
        <h3 className="text-base font-semibold tracking-tight">Guardrails</h3>
        <p className="text-sm text-fg-muted">
          Every run gets these, whatever the agent's files say. They're part of DevSpace's runner,
          not the agent, so they can't be changed here.
        </p>
      </div>
      <ul className="divide-y divide-border rounded-md border border-border bg-bg-subtle">
        {files.guardrails.map((g) => (
          <li key={g.label} className="flex items-start gap-3 px-4 py-3">
            <Lock className="mt-0.5 size-3.5 shrink-0 text-fg-subtle" strokeWidth={1.5} />
            <div className="flex min-w-0 flex-col gap-0.5">
              <span className="text-sm font-medium text-fg">{g.label}</span>
              <span
                className={cn(
                  "text-sm break-words text-fg-muted",
                  (g.label === "Tools" || g.label === "Never allowed") && "font-mono text-xs",
                )}
              >
                {g.detail}
              </span>
            </div>
          </li>
        ))}
      </ul>
    </section>
  );
}
