import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { useClaudeAccounts } from "./queries";

const DEFAULT = "__default__";

/**
 * The models DevSpace offers (from Rust's `MODELS`), with Default first. A
 * model saved before the list, or one it no longer has, stays as it is.
 */
export function ModelSelect({
  id,
  value,
  onChange,
  defaultLabel = "Default",
  className,
}: {
  id?: string;
  value: string;
  onChange: (value: string) => void;
  defaultLabel?: string;
  className?: string;
}) {
  const models = useClaudeAccounts().data?.models ?? [];
  const options =
    models.some((m) => m.value === value) || !value ? models : [...models, { value, label: value }];
  return (
    <Select value={value || DEFAULT} onValueChange={(v) => onChange(v === DEFAULT ? "" : v)}>
      <SelectTrigger id={id} aria-label="Model" className={className}>
        <SelectValue />
      </SelectTrigger>
      <SelectContent>
        <SelectItem value={DEFAULT}>{defaultLabel}</SelectItem>
        {options.map((m) => (
          <SelectItem key={m.value} value={m.value}>
            {m.label === m.value ? <span className="font-mono">{m.label}</span> : m.label}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}
