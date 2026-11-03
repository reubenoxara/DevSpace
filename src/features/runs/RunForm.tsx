import { useId, useState, type FormEvent, type ReactNode } from "react";
import { useNavigate } from "react-router";
import { MessageSquareText, Play } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Input } from "@/components/ui/input";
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
import {
  IpcError,
  type InputValue,
  type Param,
  type Project,
  type RunInputs,
  type Tool,
} from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { optionLabel, optionValue } from "@/features/tools/format";
import { ConfirmRunDialog } from "./ConfirmRunDialog";
import { defaultInputs, formatArgv } from "./format";
import { useCommandPreview, useLastInputs, useParamFiles, useStartRun } from "./queries";

const NONE = "__none__";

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

      {tool.params.length > 0 && (
        <Fieldset title="Arguments">
          {tool.params.map((p) => (
            <Field
              key={p.name}
              param={p}
              project={project}
              tool={tool}
              value={inputs.params[p.name]}
              error={errors[p.name]}
              onChange={(v) => set("params", p.name, v)}
            />
          ))}
        </Fieldset>
      )}

      {tool.env.length > 0 && (
        <Fieldset title="Environment">
          {tool.env.map((p) => (
            <Field
              key={p.name}
              param={p}
              project={project}
              tool={tool}
              value={inputs.env[p.name]}
              error={errors[p.name]}
              onChange={(v) => set("env", p.name, v)}
              envName
            />
          ))}
        </Fieldset>
      )}

      <div className="flex flex-col gap-3">
        <span className="text-sm font-medium text-fg-muted">Will run</span>
        <code
          aria-label="Command to run"
          className="block rounded-sm border border-border bg-bg-subtle px-4 py-3 font-mono text-sm leading-6 break-all whitespace-pre-wrap select-text"
        >
          {command ? (
            <>
              <span className="text-fg-subtle select-none">$ </span>
              {command}
            </>
          ) : (
            <span className="text-fg-subtle">Fill in the required inputs to see the command.</span>
          )}
        </code>
      </div>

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

function Fieldset({ title, children }: { title: string; children: ReactNode }) {
  return (
    <fieldset className="flex flex-col gap-5">
      <legend className="mb-4 text-base font-semibold tracking-tight">{title}</legend>
      {children}
    </fieldset>
  );
}

function Field({
  param,
  project,
  tool,
  value,
  error,
  onChange,
  envName = false,
}: {
  param: Param;
  project: Project;
  tool: Tool;
  value: InputValue | undefined;
  error?: string;
  onChange: (value: InputValue) => void;
  envName?: boolean;
}) {
  const id = useId();
  const label = param.label ?? param.name;
  const hintId = `${id}-hint`;

  if (param.type === "boolean") {
    return (
      <div className="flex items-start gap-3">
        <Switch
          id={id}
          checked={value === true}
          onCheckedChange={(on) => onChange(on)}
          aria-describedby={hintId}
          className="mt-0.5"
        />
        <div className="flex flex-col gap-0.5">
          <label htmlFor={id} className="text-sm font-medium text-fg">
            {label}
          </label>
          <Hint id={hintId} param={param} envName={envName} error={error} />
        </div>
      </div>
    );
  }

  return (
    <div className="flex flex-col gap-1.5">
      <label htmlFor={id} className="flex items-center gap-2 text-sm font-medium text-fg">
        {label}
        {param.required && <span className="text-xs font-normal text-fg-subtle">Required</span>}
      </label>
      <Control
        id={id}
        hintId={hintId}
        param={param}
        project={project}
        tool={tool}
        value={value}
        invalid={Boolean(error)}
        onChange={onChange}
      />
      <Hint id={hintId} param={param} envName={envName} error={error} />
    </div>
  );
}

function Hint({
  id,
  param,
  envName,
  error,
}: {
  id: string;
  param: Param;
  envName: boolean;
  error?: string;
}) {
  return (
    <div id={id} className="flex flex-col gap-0.5 text-xs">
      {error && <span className="text-error">{error}</span>}
      {param.description && <span className="text-fg-muted">{param.description}</span>}
      {envName && <span className="font-mono text-fg-subtle">{param.name}</span>}
    </div>
  );
}

function Control({
  id,
  hintId,
  param,
  project,
  tool,
  value,
  invalid,
  onChange,
}: {
  id: string;
  hintId: string;
  param: Param;
  project: Project;
  tool: Tool;
  value: InputValue | undefined;
  invalid: boolean;
  onChange: (value: InputValue) => void;
}) {
  const text = typeof value === "string" ? value : typeof value === "number" ? String(value) : "";
  const list = Array.isArray(value) ? value : text ? [text] : [];
  const files = useParamFiles(
    project.id,
    tool.id,
    param.name,
    param.type === "file" && !!param.glob,
  );
  const invalidClass = invalid && "border-error/60 hover:border-error";

  switch (param.type) {
    case "enum":
    case "client": {
      const options =
        param.type === "enum"
          ? param.options.map((o) => ({ value: optionValue(o), label: optionLabel(o) }))
          : project.clients.map((c) => ({ value: c, label: c }));
      if (param.type === "client" && options.length === 0) {
        return (
          <p className="text-sm text-fg-muted">
            No clients found. Add a file matching{" "}
            <code className="font-mono text-fg">{project.manifest?.clients.join(", ")}</code>.
          </p>
        );
      }
      return (
        <Select value={text || NONE} onValueChange={(v) => onChange(v === NONE ? "" : v)}>
          <SelectTrigger
            id={id}
            aria-describedby={hintId}
            aria-invalid={invalid || undefined}
            className={cn("max-w-md", invalidClass)}
          >
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {!param.required && <SelectItem value={NONE}>None</SelectItem>}
            {param.required && !text && (
              <SelectItem value={NONE} disabled>
                Choose…
              </SelectItem>
            )}
            {options.map((o) => (
              <SelectItem key={o.value} value={o.value}>
                {o.label === o.value ? (
                  <span className="font-mono">{o.value}</span>
                ) : (
                  <>
                    {o.label}{" "}
                    <span className="ml-1 font-mono text-xs text-fg-subtle">{o.value}</span>
                  </>
                )}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
      );
    }

    case "file": {
      const suggestions = files.data ?? [];
      if (param.multiple && suggestions.length > 0) {
        return (
          <div
            id={id}
            role="group"
            aria-describedby={hintId}
            className="flex max-w-md flex-col gap-2 rounded-sm border border-border bg-bg p-3"
          >
            {suggestions.map((file) => (
              <label key={file} className="flex items-center gap-2 font-mono text-sm text-fg">
                <Checkbox
                  checked={list.includes(file)}
                  onCheckedChange={(on) =>
                    onChange(on ? [...list, file] : list.filter((f) => f !== file))
                  }
                />
                {file}
              </label>
            ))}
          </div>
        );
      }
      if (!param.multiple && suggestions.length > 0) {
        return (
          <Select value={text || NONE} onValueChange={(v) => onChange(v === NONE ? "" : v)}>
            <SelectTrigger
              id={id}
              aria-describedby={hintId}
              className={cn("max-w-md", invalidClass)}
            >
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value={NONE}>None</SelectItem>
              {suggestions.map((f) => (
                <SelectItem key={f} value={f}>
                  <span className="font-mono">{f}</span>
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        );
      }
      break;
    }
  }

  if (param.multiple) {
    return (
      <div className="max-w-md">
        <TagInput
          id={id}
          value={list}
          onChange={onChange}
          placeholder={param.placeholder ?? undefined}
          invalid={invalid}
          aria-describedby={hintId}
        />
      </div>
    );
  }

  return (
    <Input
      id={id}
      type={param.type === "number" ? "number" : "text"}
      inputMode={param.type === "number" ? "numeric" : undefined}
      value={text}
      placeholder={param.placeholder ?? undefined}
      onChange={(e) => onChange(e.target.value)}
      aria-describedby={hintId}
      aria-invalid={invalid || undefined}
      spellCheck={false}
      autoComplete="off"
      className={cn("max-w-md font-mono", invalidClass)}
    />
  );
}
