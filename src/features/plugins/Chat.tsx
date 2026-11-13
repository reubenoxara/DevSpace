// A plugin's skills for Claude chat (the Claude app's Chat and claude.ai).
// Chat doesn't read Claude Code's plugins and DevSpace never talks to
// claude.ai, so switching a plugin on exports its skills as zips for the user
// to upload there.
import { CircleAlert, ExternalLink, FolderOpen } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import { toast } from "@/components/ui/toast-store";
import { ipc, type ClaudeChatPlugin, type PluginInfo } from "@/lib/ipc";
import { plural, shortCommit as short } from "@/features/agent-editor/model";
import { useSetClaudeChatPlugin } from "./queries";

/** Where claude.ai takes skills. */
export const UPLOAD_URL = "https://claude.ai/settings/capabilities";

function blocked(plugin: PluginInfo) {
  if (!plugin.downloaded) return "Download it first.";
  if (plugin.contents && plugin.contents.skills.length === 0)
    return "It has no skills: chat takes skills only.";
  return null;
}

/** The In Claude chat switch: on exports the plugin's skills, off deletes the export. */
export function ClaudeChatSwitch({
  projectId,
  plugin,
  state,
  loading,
  label = "In Claude chat",
}: {
  projectId: string;
  plugin: PluginInfo;
  state: ClaudeChatPlugin | undefined;
  loading: boolean;
  label?: string;
}) {
  const set = useSetClaudeChatPlugin(projectId);
  const on = set.isPending ? set.variables.on : !!state?.on;
  const why = blocked(plugin);

  return (
    <label className="flex items-center gap-2 text-xs text-fg-muted" title={why ?? undefined}>
      {set.isPending ? (set.variables.on ? "Exporting…" : "Deleting…") : label}
      <Switch
        aria-label={`In Claude chat: ${plugin.name}`}
        checked={on}
        disabled={loading || set.isPending || (!!why && !state?.on)}
        onCheckedChange={(next) =>
          set.mutate(
            { name: plugin.name, on: next },
            {
              onSuccess: () =>
                toast(
                  next
                    ? `${plugin.name}'s skills are ready to upload to claude.ai`
                    : `Deleted ${plugin.name}'s zips: remove its skills from claude.ai yourself`,
                  { variant: "success" },
                ),
              onError: (err) =>
                toast(next ? "Couldn't export its skills" : "Couldn't delete the export", {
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

/** What chat gets, under the switch on a plugin's page. */
export function ClaudeChatSection({
  projectId,
  plugin,
  state,
  loading,
}: {
  projectId: string;
  plugin: PluginInfo;
  state: ClaudeChatPlugin | undefined;
  loading: boolean;
}) {
  const set = useSetClaudeChatPlugin(projectId);
  const exp = state?.on ? state.export : null;
  const zips = exp?.skills.filter((s) => s.file) ?? [];
  const refused = exp?.skills.filter((s) => s.problem) ?? [];
  const behind = exp && exp.commit !== plugin.commit;
  const why = blocked(plugin);

  return (
    <section aria-label="In Claude chat" className="flex flex-col gap-2">
      <div className="flex items-center justify-between gap-4">
        <h2 className="text-sm font-medium text-fg">In Claude chat</h2>
        <ClaudeChatSwitch projectId={projectId} plugin={plugin} state={state} loading={loading} />
      </div>
      {!exp ? (
        <p className="text-sm text-fg-muted">
          Chat (the Claude app's Chat and claude.ai) doesn't read Claude Code's plugins. On exports
          this plugin's skills as zips for you to upload in claude.ai's Settings › Capabilities ›
          Skills; DevSpace never uploads them. Sub-agents and commands stay in Claude Code.
          {why && plugin.downloaded && <span className="text-warning"> {why}</span>}
        </p>
      ) : (
        <>
          <p className="text-sm text-fg-muted">
            {plural(zips.length, "skill", "skills")} exported at{" "}
            <span className="font-mono text-xs text-fg">{short(exp.commit)}</span> as zips in{" "}
            <span className="font-mono text-xs text-fg">{state!.folder}</span>. Upload each one in
            claude.ai; it keeps the version you upload, so after an update upload them again.
          </p>
          <div className="flex flex-wrap gap-2">
            <Button
              size="sm"
              onClick={() =>
                ipc.revealChatSkills(projectId, plugin.name).catch((err: Error) =>
                  toast("Couldn't open the folder", {
                    description: err.message,
                    variant: "error",
                  }),
                )
              }
            >
              <FolderOpen strokeWidth={1.5} />
              Show in Finder
            </Button>
            <Button size="sm" onClick={() => void ipc.openUrl(UPLOAD_URL)}>
              <ExternalLink strokeWidth={1.5} />
              Open claude.ai's Skills
            </Button>
          </div>
          {behind && (
            <div className="flex items-center justify-between gap-4 rounded-md border border-warning/40 bg-warning/5 px-3 py-2 text-sm">
              <span className="text-fg">
                Exported at <span className="font-mono text-xs">{short(exp.commit)}</span>; the pin
                is <span className="font-mono text-xs">{short(plugin.commit)}</span>.
              </span>
              <Button
                size="sm"
                disabled={set.isPending}
                onClick={() =>
                  set.mutate(
                    { name: plugin.name, on: true },
                    {
                      onError: (err) =>
                        toast("Couldn't export its skills", {
                          description: err.message,
                          variant: "error",
                        }),
                    },
                  )
                }
              >
                {set.isPending ? "Exporting…" : "Export again"}
              </Button>
            </div>
          )}
          {zips.length > 0 && (
            <ul
              aria-label="Exported skills"
              className="divide-y divide-border rounded-md border border-border bg-bg-subtle"
            >
              {zips.map((s) => (
                <li key={s.name} className="flex items-baseline gap-3 px-4 py-2">
                  <span className="font-mono text-[13px] text-fg">{s.name}</span>
                  <span className="font-mono text-xs text-fg-subtle">{s.file}</span>
                </li>
              ))}
            </ul>
          )}
          {refused.length > 0 && (
            <ul aria-label="Not exported" className="flex flex-col gap-1 text-sm">
              {refused.map((s) => (
                <li key={s.name} className="text-fg-muted">
                  <span className="font-mono text-xs text-fg">{s.name}</span>{" "}
                  <span className="text-warning">not exported: {s.problem}</span>
                </li>
              ))}
            </ul>
          )}
        </>
      )}
      {state?.error && (
        <p role="alert" className="flex items-start gap-2 text-sm text-error">
          <CircleAlert className="mt-0.5 size-4 shrink-0" strokeWidth={1.5} />
          <span>{state.error}</span>
        </p>
      )}
    </section>
  );
}
