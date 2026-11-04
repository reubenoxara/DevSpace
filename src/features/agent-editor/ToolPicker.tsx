import { useId } from "react";
import { Link } from "react-router";
import { CircleAlert } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Skeleton } from "@/components/ui/skeleton";
import type { ToolInfo } from "@/lib/ipc";
import { toggleTool, toolPath } from "./model";
import { useToolLibrary } from "./queries";

/** The Agent tab's Tools: which of the library's tools the agent may run. */
export function ToolPicker({
  projectId,
  value,
  onChange,
}: {
  projectId: string;
  value: string[];
  onChange: (tools: string[]) => void;
}) {
  const library = useToolLibrary(projectId);
  const tools = library.data?.tools ?? [];
  const unknown = value.filter((f) => !tools.some((t) => t.file === f));

  return (
    <section aria-label="Tools" className="flex max-w-[720px] flex-col gap-4">
      <p className="text-sm text-fg-muted">
        Scripts from the library on the <Link to="/agents">Agents</Link> page. A run allows each
        ticked tool by its exact path and lists it in the skill; it runs in the agent's sandbox.
      </p>
      {library.isPending ? (
        <Skeleton className="h-24 w-full" />
      ) : library.error ? (
        <p className="text-sm text-error">Couldn't read the tools: {library.error.message}</p>
      ) : tools.length === 0 ? (
        <p className="rounded-md border border-border px-4 py-3 text-sm text-fg-muted">
          No tools yet. Make one with New tool on the <Link to="/agents">Agents</Link> page.
        </p>
      ) : (
        <ul className="divide-y divide-border rounded-md border border-border">
          {tools.map((t) => (
            <ToolChoice
              key={t.file}
              projectId={projectId}
              tool={t}
              checked={value.includes(t.file)}
              onChange={(on) => onChange(toggleTool(value, t.file, on))}
            />
          ))}
        </ul>
      )}
      {unknown.map((file) => (
        <div
          key={file}
          role="alert"
          className="flex items-center justify-between gap-4 rounded-md border border-warning/40 bg-warning/5 px-4 py-3 text-sm"
        >
          <span className="flex items-center gap-2">
            <CircleAlert className="size-4 text-warning" strokeWidth={1.5} />
            <span className="font-mono">{file}</span> isn't in the library, so runs won't start.
          </span>
          <Button size="sm" onClick={() => onChange(toggleTool(value, file, false))}>
            Stop using it
          </Button>
        </div>
      ))}
    </section>
  );
}

function ToolChoice({
  projectId,
  tool,
  checked,
  onChange,
}: {
  projectId: string;
  tool: ToolInfo;
  checked: boolean;
  onChange: (on: boolean) => void;
}) {
  const id = useId();
  return (
    <li className="flex items-start gap-3 px-4 py-3">
      <Checkbox
        id={id}
        checked={checked}
        onCheckedChange={(on) => onChange(on === true)}
        className="mt-0.5"
      />
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
        <label htmlFor={id} className="font-mono text-[13px] text-fg">
          {tool.file}
        </label>
        <span className="text-xs text-fg-muted">
          {tool.description ?? "No description."}
          {tool.usage && <span className="font-mono text-fg-subtle"> · {tool.usage}</span>}
        </span>
        {tool.problem && <span className="text-xs text-warning">{tool.problem}</span>}
      </div>
      <Link to={toolPath(projectId, tool.file)} className="shrink-0 text-xs">
        Edit
      </Link>
    </li>
  );
}
