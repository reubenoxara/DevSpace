import { useId, type ReactNode } from "react";
import { Link } from "react-router";
import { Checkbox } from "@/components/ui/checkbox";
import { Input } from "@/components/ui/input";
import {
  Select,
  SelectContent,
  SelectGroup,
  SelectItem,
  SelectLabel,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Switch } from "@/components/ui/switch";
import { TagInput } from "@/components/ui/tag-input";
import type { InputValue, Param, Project, RunInputs, Tool } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { optionLabel, optionValue } from "@/features/tools/format";
import { useClaudeAccounts } from "@/features/settings/accounts/queries";
import { modelLabel } from "@/features/settings/accounts/models";
import { CLAUDE_INPUTS, clientGroups, isRunnerAgentTool } from "./format";
import { describeScope, scopedProject } from "@/features/client-scope/scope";
import { useParamFiles } from "./queries";

const NONE = "__none__";

const CLAUDE_NAMES: string[] = Object.values(CLAUDE_INPUTS);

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
  // Set by a pipeline's coordinator, never by hand.
  const visible = tool.env.filter((p) => !p.name.startsWith("DEVSPACE_"));
  // A runner agent's account, model and effort go under their own heading.
  const runner = isRunnerAgentTool(tool);
  const claude = runner ? visible.filter((p) => CLAUDE_NAMES.includes(p.name)) : [];
  const env = runner ? visible.filter((p) => !CLAUDE_NAMES.includes(p.name)) : visible;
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

      {claude.length > 0 && (
        <ClaudeFields
          params={claude}
          values={inputs.env}
          errors={errors}
          onChange={(name, v) => onChange("env", name, v)}
        />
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

/**
 * A runner agent's Claude account, model and effort for this run, each
 * "Default" when empty: the agent's, else the account's, else Claude Code's.
 */
export function ClaudeFields({
  params,
  values,
  errors,
  onChange,
}: {
  params: Param[];
  values: RunInputs["env"];
  errors: Record<string, string>;
  onChange: (name: string, value: InputValue) => void;
}) {
  const id = useId();
  const accounts = useClaudeAccounts();
  const find = (name: string) => params.find((p) => p.name === name);
  const text = (name: string) => {
    const v = values[name];
    return typeof v === "string" ? v : "";
  };
  const account = find(CLAUDE_INPUTS.account);
  const model = find(CLAUDE_INPUTS.model);
  const effort = find(CLAUDE_INPUTS.effort);
  const chosen = accounts.data?.accounts.find((a) => a.name === text(CLAUDE_INPUTS.account));

  const select = (param: Param, label: string, fallback = "Default") => {
    const value = text(param.name);
    const options = param.options.map((o) => ({ value: optionValue(o), label: optionLabel(o) }));
    if (value && !options.some((o) => o.value === value)) options.push({ value, label: value });
    return (
      <div className="flex flex-col gap-1.5">
        <label htmlFor={`${id}-${param.name}`} className="text-sm font-medium text-fg">
          {label}
        </label>
        <Select
          value={value || NONE}
          onValueChange={(v) => onChange(param.name, v === NONE ? "" : v)}
        >
          <SelectTrigger
            id={`${id}-${param.name}`}
            aria-invalid={!!errors[param.name] || undefined}
            className="w-56"
          >
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value={NONE}>{fallback}</SelectItem>
            {options.map((o) => (
              <SelectItem key={o.value} value={o.value}>
                {o.label === o.value ? <span className="font-mono">{o.label}</span> : o.label}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
        {errors[param.name] && <span className="text-xs text-error">{errors[param.name]}</span>}
      </div>
    );
  };

  return (
    <fieldset className="flex flex-col gap-3">
      <legend className="mb-3 text-sm font-medium text-fg-muted">Claude</legend>
      <div className="flex flex-wrap items-start gap-4">
        {account && select(account, "Account")}
        {model &&
          select(
            model,
            "Model",
            chosen?.model
              ? `Default (${modelLabel(accounts.data?.models, chosen.model)})`
              : "Default",
          )}
        {effort && select(effort, "Effort")}
      </div>
      <p className="text-xs text-fg-muted">
        Default is the agent's own choice, else the account's, else Claude Code's.{" "}
        {!account && (
          <>
            Add accounts in <Link to="/settings/claude-accounts">Settings › Claude accounts</Link>.
          </>
        )}
      </p>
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
      // Only the repos the tool is for, when it's marked for some clients.
      const picker = scopedProject(project, tool);
      const options =
        param.type === "enum"
          ? param.options.map((o) => ({ value: optionValue(o), label: optionLabel(o) }))
          : picker.clients.map((c) => ({ value: c, label: c }));
      // Repos in DevSpace's clients, under their client ("Chill › Chill_Backend").
      const groups = param.type === "client" ? clientGroups(picker) : null;
      if (param.type === "client" && options.length === 0 && picker !== project) {
        return (
          <p className="text-sm text-fg-muted">
            None of your repos are in {describeScope(tool.for)}, which this is for. Change who
            it&apos;s for, or add the repo in Settings › Clients.
          </p>
        );
      }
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
            {groups
              ? groups.map((g) =>
                  g.client ? (
                    <SelectGroup key={g.client}>
                      <SelectLabel>{g.client}</SelectLabel>
                      {g.names.map((n) => (
                        <SelectItem key={n} value={n}>
                          <span className="text-fg-subtle">{g.client} ›</span>{" "}
                          <span className="font-mono">{n}</span>
                        </SelectItem>
                      ))}
                    </SelectGroup>
                  ) : (
                    <SelectGroup key="">
                      {groups.length > 1 && <SelectLabel>Not in a client</SelectLabel>}
                      {g.names.map((n) => (
                        <SelectItem key={n} value={n}>
                          <span className="font-mono">{n}</span>
                        </SelectItem>
                      ))}
                    </SelectGroup>
                  ),
                )
              : options.map((o) => (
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
