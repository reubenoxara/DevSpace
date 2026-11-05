import { useId, type ReactNode } from "react";
import { Checkbox } from "@/components/ui/checkbox";
import { Input } from "@/components/ui/input";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Switch } from "@/components/ui/switch";
import { TagInput } from "@/components/ui/tag-input";
import type { InputValue, Param, Project, RunInputs, Tool } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { optionLabel, optionValue } from "@/features/tools/format";
import { useParamFiles } from "./queries";

const NONE = "__none__";

/** A tool's params and env inputs as form fields, shared by the Run form and the schedule editor. */
export function InputFields({
  project,
  tool,
  inputs,
  errors,
  onChange,
}: {
  project: Project;
  tool: Tool;
  inputs: RunInputs;
  errors: Record<string, string>;
  onChange: (section: "params" | "env", name: string, value: InputValue) => void;
}) {
  // Set by an orchestration's coordinator, never by hand.
  const env = tool.env.filter((p) => !p.name.startsWith("DEVSPACE_"));
  return (
    <>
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
              onChange={(v) => onChange("params", p.name, v)}
            />
          ))}
        </Fieldset>
      )}

      {env.length > 0 && (
        <Fieldset title="Environment">
          {env.map((p) => (
            <Field
              key={p.name}
              param={p}
              project={project}
              tool={tool}
              value={inputs.env[p.name]}
              error={errors[p.name]}
              onChange={(v) => onChange("env", p.name, v)}
              envName
            />
          ))}
        </Fieldset>
      )}
    </>
  );
}

/** The command the inputs would run, from the Rust preview. */
export function CommandBox({ command, label = "Will run" }: { command?: string; label?: string }) {
  return (
    <div className="flex flex-col gap-3">
      <span className="text-sm font-medium text-fg-muted">{label}</span>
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
