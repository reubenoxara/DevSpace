import { Link } from "react-router";
import { useQuery } from "@tanstack/react-query";
import { StatusDot } from "@/components/ui/status-dot";
import { connectorPath } from "@/features/settings/connectors/paths";
import { ipc, type ConnectorLine, type InputValue, type RunInputs, type Tool } from "@/lib/ipc";

/** Whether a tool is a runner agent (run by `DevSpace __agent`). */
function isRunnerAgent(tool: Tool): boolean {
  return tool.kind === "agent" && tool.command.some((part) => part === "__agent");
}

function text(v: InputValue | undefined): string {
  return typeof v === "string" ? v.trim() : "";
}

/**
 * Under a runner agent's client picker: what each service it uses reads from
 * for the repo picked (hosts and names only, never a secret), and which it
 * skips because the repo isn't set up for them.
 */
export function ConnectorLines({
  projectId,
  tool,
  inputs,
}: {
  projectId: string;
  tool: Tool;
  inputs: RunInputs;
}) {
  const client = text(inputs.params.client);
  const enabled = isRunnerAgent(tool) && client !== "";
  const lines = useQuery({
    queryKey: ["agents", "connectorLines", projectId, tool.id, client],
    queryFn: () => ipc.agentConnectorLines(projectId, tool.id, client),
    enabled,
  });
  if (!enabled || !lines.data?.length) return null;
  return (
    <section aria-label="What it reads" className="-mt-4 flex flex-col gap-2">
      <h3 className="text-xs text-fg-muted">
        What it reads for <span className="font-mono">{client}</span>
      </h3>
      <ul className="flex flex-col gap-1.5">
        {lines.data.map((l) => (
          <Line key={l.service} line={l} client={client} />
        ))}
      </ul>
    </section>
  );
}

function Line({ line, client }: { line: ConnectorLine; client: string }) {
  return (
    <li className="flex items-baseline gap-3 text-[13px]">
      <StatusDot
        status={line.ready ? "succeeded" : line.skipped ? "idle" : "queued"}
        showLabel={false}
      />
      <span className="w-24 shrink-0 font-medium">{line.name}</span>
      {line.skipped ? (
        <span className="text-fg-muted">
          {line.detail?.startsWith("not connected") ? "Not connected on" : "Not set up for"}{" "}
          <span className="font-mono">{client}</span>, skipped
        </span>
      ) : line.ready ? (
        <span className="font-mono text-fg-muted">{line.detail ?? "Ready"}</span>
      ) : (
        <span className="text-warning">
          Needs <span className="font-mono">{line.missing.join(", ")}</span>{" "}
          <Link to={connectorPath(line.service)}>Settings</Link>
        </span>
      )}
      <span className="ml-auto truncate text-xs text-fg-subtle">{line.reads.join(", ")}</span>
    </li>
  );
}
