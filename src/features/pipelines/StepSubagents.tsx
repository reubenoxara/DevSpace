import { Link } from "react-router";
import { useAgentFiles } from "@/features/agent-editor/queries";

/** `description:` from a sub-agent file's front matter. */
function descriptionOf(text: string): string {
  const front = text.startsWith("---") ? text.split("---")[1] ?? "" : "";
  const line = front.split("\n").find((l) => l.startsWith("description:"));
  return line ? line.slice("description:".length).trim() : "";
}

/**
 * A runner agent step's own sub-agents (its `subagents/` files), each with
 * what it's for, and a link to the agent's page.
 */
export function StepSubagents({ projectId, agentId }: { projectId: string; agentId: string }) {
  const files = useAgentFiles(projectId, agentId);
  const subagents = (files.data?.files ?? [])
    .filter((f) => f.path.startsWith("subagents/") && f.version !== "missing")
    .map((f) => ({
      name: f.path.replace(/^subagents\//, "").replace(/\.md$/, ""),
      description: descriptionOf(f.text),
    }));
  if (!files.data) return null;
  return (
    <section aria-label="Sub-agents" className="flex flex-col gap-2">
      <h3 className="text-sm text-fg-muted">Sub-agents</h3>
      {subagents.length === 0 ? (
        <p className="text-xs text-fg-muted">None of its own: it works alone or with its plugins&apos;.</p>
      ) : (
        <ul className="flex flex-col gap-1.5">
          {subagents.map((s) => (
            <li key={s.name} className="flex flex-col gap-0.5 rounded-md border border-border px-2.5 py-1.5">
              <span className="font-mono text-[13px]">{s.name}</span>
              {s.description && (
                <span className="line-clamp-2 text-xs text-fg-muted">{s.description}</span>
              )}
            </li>
          ))}
        </ul>
      )}
      <Link
        to={`/agents/${encodeURIComponent(projectId)}/${encodeURIComponent(agentId)}`}
        className="text-xs"
      >
        Open the agent
      </Link>
    </section>
  );
}
