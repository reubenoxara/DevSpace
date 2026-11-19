/**
 * The Plugins page: the plugin library, each plugin's page under `/plugins/<project>/<name>`
 * with its In Claude Code switch (on the list too) and its hooks and servers (let in or kept
 * out), and each skill, sub-agent and command under `/plugins/<project>/<name>/<kind>/<item>`:
 * its `SKILL.md` rendered and the other files in its folder. Old
 * `/agents/<project>/plugins/…` links redirect here.
 */
import { Navigate, useParams } from "react-router";
import { Puzzle } from "lucide-react";
import { EmptyState } from "@/components/ui/empty-state";
import { Page } from "@/components/ui/page";
import { Skeleton } from "@/components/ui/skeleton";
import { useProjects } from "@/lib/queries";
import { pluginPath } from "@/features/agent-editor/model";
import { PluginsSection } from "./PluginLibrary";
import { useClaudeCodePlugins } from "./queries";

/**
 * `/plugins`: the plugin library beside each project's runner agents, for its
 * agents and, switched on, for the user's own Claude Code.
 */
export function PluginsPage() {
  const projects = useProjects();
  const withAgents = (projects.data ?? []).filter((p) => p.manifest?.agents && !p.errors.length);
  const first = withAgents[0];
  const claude = useClaudeCodePlugins(first?.id);

  return (
    <Page
      title="Plugins"
      description="Skills, sub-agents and commands from GitHub, for your runner agents and your own Claude Code."
    >
      {projects.isPending ? (
        <Skeleton className="h-14 w-full" />
      ) : projects.error ? (
        <p className="text-sm text-error">Couldn't scan for plugins: {projects.error.message}</p>
      ) : withAgents.length === 0 ? (
        <EmptyState
          icon={Puzzle}
          title="No plugin library yet"
          description="Plugins live beside runner agents: add the folder of a manifest with an agents glob as a workspace in Settings."
        />
      ) : (
        <div className="flex flex-col gap-10">
          <p className="max-w-3xl text-sm text-fg-muted">
            Agents load the skills they tick, never a plugin's hooks or servers.{" "}
            <b>In Claude Code</b> installs a plugin in your own Claude Code (the Code tab and{" "}
            <code className="font-mono text-xs text-fg">claude</code> in a terminal) from new
            sessions, with Claude Code's own{" "}
            <code className="font-mono text-xs text-fg">claude plugin</code>, from DevSpace's
            marketplace
            {claude.data && (
              <>
                {" "}
                in <span className="font-mono text-xs text-fg">{claude.data.marketplace}</span>
              </>
            )}
            . Cloud and SSH sessions, the Claude app's Chat and claude.ai don't see them.
          </p>
          {withAgents.map((project) => (
            <PluginsSection
              key={project.manifestPath}
              project={project}
              titled={withAgents.length > 1}
            />
          ))}
        </div>
      )}
    </Page>
  );
}

/** `/agents/<project>/plugins/<name>/…`, from before Plugins had a page of its own. */
export function OldPluginLink() {
  const { projectId = "", name = "", "*": rest = "" } = useParams();
  const to = pluginPath(projectId, name) + (rest ? `/${rest}` : "");
  return <Navigate to={to} replace />;
}
