import { useId, useState } from "react";
import { Link } from "react-router";
import { CircleAlert, Lock } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Skeleton } from "@/components/ui/skeleton";
import { Switch } from "@/components/ui/switch";
import type { PluginInfo, PluginItem, PluginScript, PluginUse, SpottedRole } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import {
  pluginCounts,
  pluginPath,
  plural,
  rolesToName,
  setPluginEverything,
  togglePluginItem,
  togglePluginScript,
  withPlugin,
} from "./model";
import { ItemRoles, ItemWarnings } from "@/features/plugins/PluginLibrary";
import { usePluginLibrary } from "./queries";

/** The Agent tab's Plugins: which of the library's plugins the agent uses. */
export function PluginPicker({
  projectId,
  value,
  onChange,
  subagents,
  onNameRoles,
}: {
  projectId: string;
  value: PluginUse[];
  onChange: (plugins: PluginUse[]) => void;
  /** The agent's own sub-agents, by file name. */
  subagents: string[];
  /** Adds a named sub-agent for each role, as unsaved files. */
  onNameRoles: (roles: { role: SpottedRole; item: string }[]) => void;
}) {
  const library = usePluginLibrary(projectId);
  const plugins = library.data?.plugins ?? [];
  const unknown = value.filter((u) => !plugins.some((p) => p.name === u.name));
  const roles = rolesToName(plugins, value, subagents);

  return (
    <section aria-label="Plugins" className="flex max-w-[720px] flex-col gap-4">
      <p className="text-sm text-fg-muted">
        Plugins from the library on the <Link to="/agents">Agents</Link> page. A run gets only the
        skills, sub-agents and commands ticked here, from the pinned version, and may run only the
        scripts ticked here; hooks and MCP servers never load.
      </p>
      {roles.length > 0 && <RolesToName roles={roles} onName={onNameRoles} />}
      {library.isPending ? (
        <Skeleton className="h-24 w-full" />
      ) : library.error ? (
        <p className="text-sm text-error">Couldn't read the library: {library.error.message}</p>
      ) : plugins.length === 0 ? (
        <p className="rounded-md border border-border px-4 py-3 text-sm text-fg-muted">
          The library is empty. Add plugins on the <Link to="/agents">Agents</Link> page.
        </p>
      ) : (
        plugins.map((plugin) => (
          <PluginChoice
            key={plugin.name}
            projectId={projectId}
            plugin={plugin}
            usage={value.find((u) => u.name === plugin.name)}
            onUse={(on) => onChange(withPlugin(value, plugin.name, on))}
            onEverything={(all) => onChange(setPluginEverything(value, plugin.name, all))}
            onItem={(id, on) => onChange(togglePluginItem(value, plugin, id, on))}
            onScript={(id, on) => onChange(togglePluginScript(value, plugin, id, on))}
          />
        ))
      )}
      {unknown.map((u) => (
        <div
          key={u.name}
          role="alert"
          className="flex items-center justify-between gap-4 rounded-md border border-warning/40 bg-warning/5 px-4 py-3 text-sm"
        >
          <span className="flex items-center gap-2">
            <CircleAlert className="size-4 text-warning" strokeWidth={1.5} />
            <span className="font-mono">{u.name}</span> isn't in the library, so runs won't start.
          </span>
          <Button size="sm" onClick={() => onChange(withPlugin(value, u.name, false))}>
            Stop using it
          </Button>
        </div>
      ))}
    </section>
  );
}

function PluginChoice({
  projectId,
  plugin,
  usage,
  onUse,
  onEverything,
  onItem,
  onScript,
}: {
  projectId: string;
  plugin: PluginInfo;
  usage: PluginUse | undefined;
  onUse: (on: boolean) => void;
  onEverything: (all: boolean) => void;
  onItem: (id: string, on: boolean) => void;
  onScript: (id: string, on: boolean) => void;
}) {
  const useId_ = useId();
  const allId = useId();
  const everything = !!usage && !usage.only;
  const c = plugin.contents;

  return (
    <div
      role="group"
      aria-label={plugin.name}
      className={cn(
        "flex flex-col rounded-md border border-border",
        usage && "border-border-strong",
      )}
    >
      <div className="flex items-start gap-3 px-4 py-3">
        <Checkbox
          id={useId_}
          checked={!!usage}
          onCheckedChange={(on) => onUse(on === true)}
          className="mt-0.5"
          aria-label={`Use ${plugin.name}`}
        />
        <div className="flex min-w-0 flex-1 flex-col gap-0.5">
          <label htmlFor={useId_} className="flex items-baseline gap-2">
            <span className="text-sm font-medium text-fg">{plugin.name}</span>
            <span className="font-mono text-xs text-fg-subtle">{pluginCounts(plugin)}</span>
          </label>
          {plugin.description && (
            <span className="line-clamp-2 text-xs text-fg-muted">{plugin.description}</span>
          )}
          {!plugin.downloaded && (
            <span className="text-xs text-warning">
              Not downloaded on this Mac:{" "}
              <Link to={pluginPath(projectId, plugin.name)}>download it</Link> before a run.
            </span>
          )}
        </div>
        {usage && c && (
          <div className="flex shrink-0 items-center gap-2">
            <Switch id={allId} checked={everything} onCheckedChange={onEverything} />
            <label htmlFor={allId} className="text-xs text-fg-muted">
              Everything
            </label>
          </div>
        )}
      </div>
      {usage && c && (
        <div className="flex flex-col gap-3 border-t border-border px-4 py-3">
          {everything ? (
            <p className="text-xs text-fg-muted">
              Every skill, sub-agent and command, including ones added in later versions.
            </p>
          ) : (
            <>
              {usage.only?.length === 0 && (
                <p className="text-xs text-warning">
                  Nothing ticked yet: tick the skills, sub-agents and commands it should get.
                </p>
              )}
              <ItemGroup title="Skills" items={c.skills} usage={usage} onItem={onItem} />
              <ItemGroup title="Sub-agents" items={c.agents} usage={usage} onItem={onItem} />
              <ItemGroup title="Commands" items={c.commands} usage={usage} onItem={onItem} />
            </>
          )}
          <ScriptGroup scripts={c.scripts} usage={usage} onScript={onScript} />
          {c.notLoaded.length > 0 && (
            <p className="flex items-center gap-1.5 text-xs text-fg-subtle">
              <Lock className="size-3" strokeWidth={1.5} />
              Never loaded: {c.notLoaded.join(", ")}
            </p>
          )}
        </div>
      )}
    </div>
  );
}

/**
 * A plugin's scripts the agent may run, each allowed by its exact path in the
 * run's copy. Tests are listed only when asked for, and never ticked for you.
 */
function ScriptGroup({
  scripts,
  usage,
  onScript,
}: {
  scripts: PluginScript[];
  usage: PluginUse;
  onScript: (id: string, on: boolean) => void;
}) {
  const ticked = usage.tools ?? [];
  const [showTests, setShowTests] = useState(() =>
    scripts.some((s) => s.test && ticked.includes(s.id)),
  );
  const missing = ticked.filter((id) => !scripts.some((s) => s.id === id));
  const tests = scripts.filter((s) => s.test);
  const shown = scripts.filter((s) => !s.test || showTests);
  if (scripts.length === 0 && missing.length === 0) return null;
  return (
    <div role="group" aria-label="Scripts" className="flex flex-col gap-1.5">
      <span className="text-xs font-medium text-fg-subtle">Scripts</span>
      <span className="text-xs text-fg-muted">
        Ticked scripts run inside the agent's sandbox, allowed by their exact path with their
        interpreter. DevSpace never runs them itself.
      </span>
      {shown.map((script) => (
        <ScriptChoice
          key={script.id}
          script={script}
          checked={ticked.includes(script.id)}
          onChange={(on) => onScript(script.id, on)}
        />
      ))}
      {tests.length > 0 && !showTests && (
        <button
          type="button"
          onClick={() => setShowTests(true)}
          className="focus-ring self-start rounded-sm text-xs text-fg-muted hover:text-fg"
        >
          Show {plural(tests.length, "test", "tests")}, not offered by default
        </button>
      )}
      {missing.map((id) => (
        <div
          key={id}
          role="alert"
          className="flex items-center justify-between gap-3 rounded-sm border border-warning/40 bg-warning/5 px-3 py-2 text-xs"
        >
          <span className="flex items-center gap-2">
            <CircleAlert className="size-3.5 text-warning" strokeWidth={1.5} />
            <span className="font-mono">{id}</span> isn't in this plugin any more, so runs won't
            start.
          </span>
          <Button size="sm" onClick={() => onScript(id, false)}>
            Untick it
          </Button>
        </div>
      ))}
    </div>
  );
}

function ScriptChoice({
  script,
  checked,
  onChange,
}: {
  script: PluginScript;
  checked: boolean;
  onChange: (on: boolean) => void;
}) {
  const id = useId();
  return (
    <div className="flex items-start gap-2">
      <Checkbox
        id={id}
        checked={checked}
        onCheckedChange={(on) => onChange(on === true)}
        className="mt-0.5"
        aria-label={`Run ${script.id}`}
      />
      <div className="flex min-w-0 flex-col gap-0.5">
        <label htmlFor={id} className="flex items-baseline gap-2">
          <span className="font-mono text-[13px] text-fg">{script.file}</span>
          <span className="font-mono text-xs text-fg-subtle">
            {script.interpreter} · {script.skill}
          </span>
          {script.test && <Badge>Test</Badge>}
        </label>
        {script.mentions[0] && (
          <span className="truncate text-xs text-fg-muted" title={script.mentions.join("\n")}>
            {script.mentions[0]}
          </span>
        )}
      </div>
    </div>
  );
}

function ItemGroup({
  title,
  items,
  usage,
  onItem,
}: {
  title: string;
  items: PluginItem[];
  usage: PluginUse;
  onItem: (id: string, on: boolean) => void;
}) {
  if (items.length === 0) return null;
  return (
    <div role="group" aria-label={title} className="flex flex-col gap-1.5">
      <span className="text-xs font-medium text-fg-subtle">{title}</span>
      {items.map((item) => (
        <ItemChoice
          key={item.id}
          item={item}
          checked={usage.only?.includes(item.id) ?? true}
          onChange={(on) => onItem(item.id, on)}
        />
      ))}
    </div>
  );
}

function ItemChoice({
  item,
  checked,
  onChange,
}: {
  item: PluginItem;
  checked: boolean;
  onChange: (on: boolean) => void;
}) {
  const id = useId();
  return (
    <div className="flex items-start gap-2">
      <Checkbox
        id={id}
        checked={checked}
        onCheckedChange={(on) => onChange(on === true)}
        className="mt-0.5"
      />
      <div className="flex min-w-0 flex-col gap-1">
        <label htmlFor={id} className="flex items-baseline gap-2">
          <span className="font-mono text-[13px] text-fg">{item.name}</span>
          {item.description && (
            <span className="truncate text-xs text-fg-muted">{item.description}</span>
          )}
        </label>
        {item.warnings.length > 0 && <ItemWarnings warnings={item.warnings} />}
        {item.roles.length > 0 && <ItemRoles roles={item.roles} />}
      </div>
    </div>
  );
}

/**
 * The roles the ticked skills start that nothing defines yet, with a button
 * that names them as the agent's own sub-agents.
 */
function RolesToName({
  roles,
  onName,
}: {
  roles: { role: SpottedRole; item: string; defined: boolean }[];
  onName: (roles: { role: SpottedRole; item: string }[]) => void;
}) {
  const missing = roles.filter((r) => !r.defined);
  return (
    <section
      aria-label="Sub-agents to name"
      className="flex flex-col gap-3 rounded-md border border-border px-4 py-3"
    >
      <div className="flex items-start justify-between gap-4">
        <div className="flex flex-col gap-0.5">
          <span className="text-sm font-medium text-fg">Sub-agents these skills start</span>
          <span className="text-xs text-fg-muted">
            Spotted in their text, so it can miss some. Named here, they're the agent's own
            sub-agents: on the canvas before a run, and under their names in the Agent view.
          </span>
        </div>
        {missing.length > 0 && (
          <Button size="sm" className="shrink-0" onClick={() => onName(missing)}>
            {missing.length === 1 ? "Add as a sub-agent" : `Add ${missing.length} sub-agents`}
          </Button>
        )}
      </div>
      <ul className="flex flex-col gap-1.5">
        {roles.map(({ role, item, defined }) => (
          <li key={role.name} className="flex items-baseline gap-2 text-xs">
            <span className="font-mono text-[13px] text-fg">{role.name}</span>
            <span className="truncate text-fg-muted">
              {role.description ?? `Started by ${item}`}
            </span>
            {defined && <span className="ml-auto shrink-0 text-success">Named</span>}
          </li>
        ))}
      </ul>
    </section>
  );
}
