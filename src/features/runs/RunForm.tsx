import { useState, type FormEvent } from "react";
import { useNavigate } from "react-router";
import { MessageSquareText, Play } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Skeleton } from "@/components/ui/skeleton";
import { toast } from "@/components/ui/toast-store";
import { IpcError, type InputValue, type Project, type RunInputs, type Tool } from "@/lib/ipc";
import { ConfirmRunDialog } from "./ConfirmRunDialog";
import { ConnectorLines } from "./ConnectorLines";
import { defaultInputs, formatArgv } from "./format";
import { CommandBox, InputFields } from "./InputFields";
import { useCommandPreview, useLastInputs, useStartRun } from "./queries";

/** The Run tab: a form built from the tool's params and env inputs. */
export function RunForm({ project, tool }: { project: Project; tool: Tool }) {
  const last = useLastInputs(project.id, tool.id);
  if (last.isPending) {
    return (
      <div className="flex flex-col gap-4" aria-busy="true">
        <Skeleton className="h-8 w-full max-w-md" />
        <Skeleton className="h-8 w-full max-w-md" />
      </div>
    );
  }
  // Last run's inputs if there was one, otherwise the manifest's defaults.
  const initial = last.data ?? defaultInputs(tool.params, tool.env);
  return <Form key={`${project.id}/${tool.id}`} project={project} tool={tool} initial={initial} />;
}

function Form({ project, tool, initial }: { project: Project; tool: Tool; initial: RunInputs }) {
  const navigate = useNavigate();
  const [inputs, setInputs] = useState<RunInputs>(initial);
  const [showErrors, setShowErrors] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const [serverErrors, setServerErrors] = useState<Record<string, string>>({});
  const preview = useCommandPreview(project.id, tool.id, inputs);
  const start = useStartRun();

  const errors = showErrors ? { ...(preview.data?.errors ?? {}), ...serverErrors } : {};
  const set = (section: "params" | "env", name: string, value: InputValue) => {
    setServerErrors({});
    setInputs((prev) => ({ ...prev, [section]: { ...prev[section], [name]: value } }));
  };

  const run = (confirmed: boolean) =>
    start.mutate(
      { projectId: project.id, toolId: tool.id, inputs, confirmed },
      {
        onSuccess: (r) => navigate(`/runs/${r.id}`),
        onError: (err) => {
          setConfirming(false);
          if (err instanceof IpcError && err.error.kind === "invalidInputs") {
            setShowErrors(true);
            setServerErrors(err.error.message as Record<string, string>);
          } else {
            toast("Couldn't start the run", { description: err.message, variant: "error" });
          }
        },
      },
    );

  const onSubmit = (e: FormEvent) => {
    e.preventDefault();
    setShowErrors(true);
    if (preview.data && !preview.data.argv) return;
    if (tool.confirm) setConfirming(true);
    else run(false);
  };

  const command = preview.data?.argv ? formatArgv(preview.data.argv, preview.data.env) : undefined;

  return (
    <form onSubmit={onSubmit} className="flex max-w-3xl flex-col gap-8" noValidate>
      {tool.interactive && (
        <div className="flex gap-3 rounded-md border border-accent/40 bg-accent/5 px-4 py-3 text-sm">
          <MessageSquareText className="mt-0.5 size-4 shrink-0 text-accent" strokeWidth={1.5} />
          <span className="text-fg-muted">
            This tool asks questions while it runs. Answer them in the terminal on the run page.
          </span>
        </div>
      )}

      <InputFields project={project} tool={tool} inputs={inputs} errors={errors} onChange={set} />
      <ConnectorLines projectId={project.id} tool={tool} inputs={inputs} />

      <CommandBox command={command} />
      {preview.data && preview.data.fromClients.length > 0 && (
        <p className="-mt-5 text-xs text-fg-muted">
          <span className="font-mono">{preview.data.fromClients.join(", ")}</span> from DevSpace's
          clients, set when the run starts.
        </p>
      )}

      <div className="flex items-center gap-3">
        <Button type="submit" variant="primary" disabled={start.isPending}>
          <Play strokeWidth={1.5} />
          {start.isPending ? "Starting…" : "Run"}
        </Button>
        {Object.keys(errors).length > 0 && (
          <span className="text-sm text-error">Fix the highlighted inputs to run.</span>
        )}
      </div>

      {tool.confirm && (
        <ConfirmRunDialog
          open={confirming}
          onOpenChange={setConfirming}
          toolName={tool.name}
          warning={tool.confirm}
          command={command}
          pending={start.isPending}
          onConfirm={() => run(true)}
        />
      )}
    </form>
  );
}
