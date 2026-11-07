import {
  Select,
  SelectContent,
  SelectGroup,
  SelectItem,
  SelectLabel,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import type { Project } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { clientGroups } from "@/features/runs/format";

const NONE = "__none__";

/**
 * The Run form's client picker: repos in DevSpace's clients under their
 * client ("Chill › Chill_Backend"), then any others.
 */
export function ClientPicker({
  project,
  value,
  onChange,
  id,
  invalid,
  className,
}: {
  project: Project;
  value: string;
  onChange: (client: string) => void;
  id?: string;
  invalid?: boolean;
  className?: string;
}) {
  const groups = clientGroups(project) ?? [{ client: null, names: project.clients }];
  if (project.clients.length === 0) {
    return <p className="text-sm text-fg-muted">No clients yet. Add one in Settings › Clients.</p>;
  }
  return (
    <Select value={value || NONE} onValueChange={(v) => onChange(v === NONE ? "" : v)}>
      <SelectTrigger
        id={id}
        aria-invalid={invalid || undefined}
        className={cn("max-w-md", invalid && "border-error/60 hover:border-error", className)}
      >
        <SelectValue />
      </SelectTrigger>
      <SelectContent>
        {!value && (
          <SelectItem value={NONE} disabled>
            Choose…
          </SelectItem>
        )}
        {groups.map((g) => (
          <SelectGroup key={g.client ?? ""}>
            {g.client ? (
              <SelectLabel>{g.client}</SelectLabel>
            ) : (
              groups.length > 1 && <SelectLabel>Not in a client</SelectLabel>
            )}
            {g.names.map((n) => (
              <SelectItem key={n} value={n}>
                {g.client && <span className="text-fg-subtle">{g.client} ›</span>}{" "}
                <span className="font-mono">{n}</span>
              </SelectItem>
            ))}
          </SelectGroup>
        ))}
      </SelectContent>
    </Select>
  );
}
