// A plugin's switch for the user's own Claude Code, and what its hooks and
// servers run (Phase 28). Claude Code's own CLI installs and uninstalls it;
// DevSpace never writes to ~/.claude itself.
import { useState } from "react";
import { CircleAlert, Lock, LockOpen } from "lucide-react";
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
import { Switch } from "@/components/ui/switch";
import { toast } from "@/components/ui/toast-store";
import type { ClaudeCodePlugin, ClaudeCodeStatus, PluginExtras, PluginInfo } from "@/lib/ipc";
import { shortCommit as short } from "@/features/agent-editor/model";
import { useLetInPluginExtras, useSetClaudeCodePlugin } from "./queries";

type OtherInstall = ClaudeCodePlugin["other"][number];

/** Where Claude Code has it: `user scope`, `project scope in /path`. */
const place = (o: OtherInstall) =>
  o.project ? `${o.scope} scope in ${o.project}` : `${o.scope} scope`;

/** Why the switch can't be flipped, if it can't. */
function blocked(plugin: PluginInfo, status: ClaudeCodeStatus | undefined) {
  if (!plugin.downloaded) return "Download it first.";
  if (status?.problem) return status.problem;
  const state = status?.plugins.find((p) => p.name === plugin.name);
  const other = state?.other.find((o) => o.blocks);
  if (other)
    return `Claude Code has ${other.id} at ${place(other)}, a plugin of the same name from another marketplace: uninstall it there to use DevSpace's.`;
  return null;
}

/** The In Claude Code switch: on installs the plugin there, off uninstalls it. */
export function ClaudeCodeSwitch({
  projectId,
  plugin,
  status,
  loading,
  label = "In Claude Code",
}: {
  projectId: string;
  plugin: PluginInfo;
  status: ClaudeCodeStatus | undefined;
  loading: boolean;
  label?: string;
}) {
  const set = useSetClaudeCodePlugin(projectId);
  const state = status?.plugins.find((p) => p.name === plugin.name);
  const on = set.isPending ? set.variables.on : !!state?.on;
  const why = blocked(plugin, status);

  return (
    <label className="flex items-center gap-2 text-xs text-fg-muted" title={why ?? undefined}>
      {set.isPending ? (set.variables.on ? "Installing…" : "Removing…") : label}
      <Switch
        aria-label={`In Claude Code: ${plugin.name}`}
        checked={on}
        disabled={loading || set.isPending || (!!why && !state?.on)}
        onCheckedChange={(next) =>
          set.mutate(
            { name: plugin.name, on: next },
            {
              onSuccess: () =>
                toast(
                  next
                    ? `${plugin.name} is in your Claude Code from its next session`
                    : `${plugin.name} is out of your Claude Code`,
                  { variant: "success" },
                ),
              onError: (err) =>
                toast(next ? "Claude Code didn't install it" : "Claude Code didn't remove it", {
                  description: err.message,
                  variant: "error",
                }),
            },
          )
        }
      />
    </label>
  );
}

/** What Claude Code has, under the switch on a plugin's page. */
export function ClaudeCodeSection({
  projectId,
  plugin,
  status,
  loading,
}: {
  projectId: string;
  plugin: PluginInfo;
  status: ClaudeCodeStatus | undefined;
  loading: boolean;
}) {
  const set = useSetClaudeCodePlugin(projectId);
  const state = status?.plugins.find((p) => p.name === plugin.name);
  const why = blocked(plugin, status);
  const behind = state?.on && state.commit && state.commit !== short(plugin.commit);

  return (
    <section aria-label="In Claude Code" className="flex flex-col gap-2">
      <div className="flex items-center justify-between gap-4">
        <h2 className="text-sm font-medium text-fg">In your Claude Code</h2>
        <ClaudeCodeSwitch projectId={projectId} plugin={plugin} status={status} loading={loading} />
      </div>
      <p className="text-sm text-fg-muted">
        {state?.on ? (
          <>
            Installed from DevSpace
            {state.commit && (
              <>
                {" "}
                at <span className="font-mono text-xs text-fg">{state.commit}</span>
              </>
            )}
            : the Code tab and <code className="font-mono text-xs text-fg">claude</code> in a
            terminal load it in new sessions.
          </>
        ) : (
          <>
            On installs it in your own Claude Code (the Code tab and{" "}
            <code className="font-mono text-xs text-fg">claude</code> in a terminal) from your next
            session, with Claude Code's own <code className="font-mono text-xs">claude plugin</code>
            . Cloud and SSH sessions and claude.ai don't see it.
          </>
        )}
      </p>
      {state?.on && !state.enabled && (
        <p className="text-sm text-warning">
          It's turned off in Claude Code itself (/plugin), so sessions don't load it.
        </p>
      )}
      {behind && (
        <div className="flex items-center justify-between gap-4 rounded-md border border-warning/40 bg-warning/5 px-3 py-2 text-sm">
          <span className="text-fg">
            Claude Code has <span className="font-mono text-xs">{state.commit}</span>; the pin is{" "}
            <span className="font-mono text-xs">{short(plugin.commit)}</span>.
          </span>
          <Button
            size="sm"
            disabled={set.isPending}
            onClick={() =>
              set.mutate(
                { name: plugin.name, on: true },
                {
                  onError: (err) =>
                    toast("Claude Code didn't update it", {
                      description: err.message,
                      variant: "error",
                    }),
                },
              )
            }
          >
            {set.isPending ? "Updating…" : `Give it ${short(plugin.commit)}`}
          </Button>
        </div>
      )}
      {why && !state?.on && plugin.downloaded && <p className="text-sm text-warning">{why}</p>}
      {state?.other
        .filter((o) => !o.blocks)
        .map((o) => (
          <p key={`${o.id} ${o.project ?? ""}`} className="text-sm text-fg-muted">
            Claude Code also has <span className="font-mono text-xs text-fg">{o.id}</span> at{" "}
            {o.scope} scope
            {o.project && (
              <>
                {" "}
                in <span className="font-mono text-xs text-fg">{o.project}</span>
              </>
            )}
            : sessions there load that copy too.
          </p>
        ))}
      {state?.error && (
        <p role="alert" className="flex items-start gap-2 text-sm text-error">
          <CircleAlert className="mt-0.5 size-4 shrink-0" strokeWidth={1.5} />
          <span>{state.error}</span>
        </p>
      )}
    </section>
  );
}

const hasExtras = (e: PluginExtras) =>
  e.hooks.length + e.mcpServers.length + e.lspServers.length > 0;

function ExtrasList({ extras }: { extras: PluginExtras }) {
  const groups: [string, string[]][] = [
    ["Hooks", extras.hooks],
    ["MCP servers", extras.mcpServers],
    ["LSP servers", extras.lspServers],
  ];
  return (
    <dl className="flex flex-col gap-3">
      {groups
        .filter(([, lines]) => lines.length > 0)
        .map(([title, lines]) => (
          <div key={title} className="flex flex-col gap-1">
            <dt className="text-xs font-medium text-fg-muted">{title}</dt>
            {lines.map((line) => (
              <dd
                key={line}
                className="rounded-sm border border-border bg-bg px-2 py-1 font-mono text-xs break-all text-fg"
              >
                {line}
              </dd>
            ))}
          </div>
        ))}
    </dl>
  );
}

/**
 * The plugin's hooks and servers: never in a run, and out of the user's own
 * Claude Code unless let in, for the pinned commit, after reading what they run.
 */
export function HooksAndServers({
  projectId,
  plugin,
  notLoaded,
  extras,
  state,
}: {
  projectId: string;
  plugin: PluginInfo;
  notLoaded: string[];
  extras: PluginExtras;
  state: ClaudeCodePlugin | undefined;
}) {
  const letIn = useLetInPluginExtras(projectId);
  const [asking, setAsking] = useState(false);
  const isIn = state?.letIn === plugin.commit;
  const lapsed = !!state?.letIn && !isIn;

  const change = (next: boolean) =>
    letIn.mutate(
      { name: plugin.name, letIn: next },
      {
        onSuccess: () => {
          setAsking(false);
          toast(next ? `${plugin.name}'s hooks and servers are let in` : "Kept out", {
            variant: "success",
          });
        },
        onError: (err) =>
          toast("Couldn't change it", { description: err.message, variant: "error" }),
      },
    );

  return (
    <section aria-label="Hooks and servers" className="flex flex-col gap-2">
      <div className="flex items-center justify-between gap-4">
        <h2 className="flex items-center gap-2 text-sm font-medium text-fg">
          {isIn ? (
            <LockOpen className="size-3.5" strokeWidth={1.5} />
          ) : (
            <Lock className="size-3.5" strokeWidth={1.5} />
          )}
          Hooks and servers
          {isIn && <Badge variant="warning">Let in at {short(plugin.commit)}</Badge>}
        </h2>
        {hasExtras(extras) &&
          (isIn ? (
            <Button size="sm" disabled={letIn.isPending} onClick={() => change(false)}>
              Keep them out
            </Button>
          ) : (
            <Button size="sm" onClick={() => setAsking(true)}>
              Let them in…
            </Button>
          ))}
      </div>
      <p className="text-sm text-fg-muted">
        {notLoaded.length === 0
          ? "Nothing: the plugin has no hooks or servers."
          : isIn
            ? `${notLoaded.join(", ")}: runs never get them; your own Claude Code does, at this commit.`
            : `${notLoaded.join(", ")}: they'd run outside an agent's guardrails, so runs never get them, and your own Claude Code doesn't unless you let them in.`}
      </p>
      {lapsed && (
        <p className="text-sm text-warning">
          Let in at {short(state.letIn!)}; the pin has moved since, so they're out until you let
          them in again.
        </p>
      )}
      {hasExtras(extras) && <ExtrasList extras={extras} />}

      <Dialog open={asking} onOpenChange={setAsking}>
        <DialogContent className="max-w-2xl">
          <DialogHeader>
            <DialogTitle>Let {plugin.name}'s hooks and servers in?</DialogTitle>
            <DialogDescription>
              Your own Claude Code would run these, as you, outside any sandbox DevSpace sets up:
              hooks on the events they name, servers whenever a session starts. Only at{" "}
              {short(plugin.commit)}: an update keeps them out again until you read them and let
              them in. Runner agents never get them.
            </DialogDescription>
          </DialogHeader>
          <DialogBody className="max-h-[50vh] overflow-y-auto">
            <ExtrasList extras={extras} />
          </DialogBody>
          <DialogFooter>
            <Button onClick={() => setAsking(false)}>Cancel</Button>
            <Button variant="primary" disabled={letIn.isPending} onClick={() => change(true)}>
              {letIn.isPending ? "Letting in…" : "Let them in"}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </section>
  );
}
