import { useId, useState } from "react";
import { Plus, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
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
import type { AgentInput, AgentInputKind } from "@/lib/ipc";
import { inputName } from "./model";

const KINDS: { value: AgentInputKind; label: string }[] = [
  { value: "text", label: "Text" },
  { value: "longText", label: "Long text" },
  { value: "choice", label: "Choice" },
  { value: "file", label: "File" },
];

/** A name for a new input that isn't taken: `notes`, `notes_2`… */
function freshName(inputs: AgentInput[]): string {
  const taken = new Set(inputs.map((i) => i.name));
  if (!taken.has("notes")) return "notes";
  let n = 2;
  while (taken.has(`notes_${n}`)) n += 1;
  return `notes_${n}`;
}

/** Settings' Inputs: what the user tells the agent before each run. */
export function InputsEditor({
  value,
  error,
  onChange,
}: {
  value: AgentInput[];
  error?: string;
  onChange: (inputs: AgentInput[]) => void;
}) {
  const set = (index: number, patch: Partial<AgentInput>) =>
    onChange(value.map((i, n) => (n === index ? { ...i, ...patch } : i)));

  return (
    <fieldset className="flex flex-col gap-1.5">
      <legend className="mb-1.5 text-sm font-medium text-fg">Inputs</legend>
      {value.length > 0 && (
        <div className="flex flex-col divide-y divide-border rounded-md border border-border">
          {value.map((input, index) => (
            <InputRow
              key={index}
              input={input}
              onChange={(patch) => set(index, patch)}
              onRemove={() => onChange(value.filter((_, n) => n !== index))}
            />
          ))}
        </div>
      )}
      <div>
        <Button
          size="sm"
          variant="ghost"
          onClick={() =>
            onChange([...value, { name: freshName(value), label: "Notes", kind: "longText" }])
          }
        >
          <Plus strokeWidth={1.5} />
          Add input
        </Button>
      </div>
      <p className={error ? "text-xs text-error" : "text-xs text-fg-muted"}>
        {error ??
          "What you tell the agent before each run: notes, a choice, a file. Asked next to client and ticket; the agent gets them as inputs.json. Schedules keep their own answers."}
      </p>
    </fieldset>
  );
}

function InputRow({
  input,
  onChange,
  onRemove,
}: {
  input: AgentInput;
  onChange: (patch: Partial<AgentInput>) => void;
  onRemove: () => void;
}) {
  const ids = { label: useId(), name: useId(), kind: useId(), def: useId(), opts: useId() };
  const required = useId();
  // The name follows the label until it's edited by hand.
  const [follows, setFollows] = useState(input.name === inputName(input.label));

  return (
    <div
      role="group"
      aria-label={`Input ${input.label || input.name}`}
      className="flex flex-col gap-3 px-3 py-3"
    >
      <div className="grid grid-cols-[1fr_140px_auto_auto] items-end gap-3">
        <div className="flex flex-col gap-1">
          <label htmlFor={ids.label} className="text-xs text-fg-muted">
            Label
          </label>
          <Input
            id={ids.label}
            value={input.label}
            onChange={(e) =>
              onChange({
                label: e.target.value,
                ...(follows ? { name: inputName(e.target.value) } : {}),
              })
            }
          />
        </div>
        <div className="flex flex-col gap-1">
          <label htmlFor={ids.kind} className="text-xs text-fg-muted">
            Kind
          </label>
          <Select
            value={input.kind}
            onValueChange={(kind) =>
              onChange({
                kind: kind as AgentInputKind,
                ...(kind === "file" ? { default: undefined } : {}),
              })
            }
          >
            <SelectTrigger id={ids.kind} aria-label="Kind">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {KINDS.map((k) => (
                <SelectItem key={k.value} value={k.value}>
                  {k.label}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </div>
        <div className="flex h-8 items-center gap-2">
          <Switch
            id={required}
            checked={!!input.required}
            onCheckedChange={(on) => onChange({ required: on || undefined })}
          />
          <label htmlFor={required} className="text-xs text-fg-muted">
            Required
          </label>
        </div>
        <Button
          variant="ghost"
          size="icon"
          aria-label={`Remove ${input.label || input.name}`}
          onClick={onRemove}
        >
          <Trash2 strokeWidth={1.5} />
        </Button>
      </div>
      <div className="grid grid-cols-2 gap-3">
        <div className="flex flex-col gap-1">
          <label htmlFor={ids.name} className="text-xs text-fg-muted">
            Name in inputs.json
          </label>
          <Input
            id={ids.name}
            value={input.name}
            onChange={(e) => {
              setFollows(false);
              onChange({ name: e.target.value });
            }}
            className="font-mono"
          />
        </div>
        {input.kind !== "file" && (
          <div className="flex flex-col gap-1">
            <label htmlFor={ids.def} className="text-xs text-fg-muted">
              Default
            </label>
            {input.kind === "choice" ? (
              <Select
                value={input.default ?? "__none"}
                onValueChange={(v) => onChange({ default: v === "__none" ? undefined : v })}
              >
                <SelectTrigger id={ids.def} aria-label="Default">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value="__none">None</SelectItem>
                  {(input.options ?? []).map((o) => (
                    <SelectItem key={o} value={o}>
                      {o}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            ) : (
              <Input
                id={ids.def}
                value={input.default ?? ""}
                placeholder="None"
                onChange={(e) => onChange({ default: e.target.value || undefined })}
              />
            )}
          </div>
        )}
      </div>
      {input.kind === "choice" && (
        <div className="flex flex-col gap-1">
          <label htmlFor={ids.opts} className="text-xs text-fg-muted">
            Options
          </label>
          <TagInput
            id={ids.opts}
            value={input.options ?? []}
            onChange={(options) => onChange({ options })}
            placeholder="web"
          />
        </div>
      )}
    </div>
  );
}
