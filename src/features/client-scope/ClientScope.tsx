/**
 * `for`: who an agent, pipeline or tool is for. The For field (`ClientScopeField`), the
 * lists' grouping by client (`scope.ts`) and their client filter (`ClientFilter`); tools' pickers
 * are narrowed to the repos it allows.
 */
import { useId } from "react";
import { Link } from "react-router";
import { TriangleAlert, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import type { ClientScope, ClientSummary } from "@/lib/ipc";
import { useClients } from "@/features/settings/clients/queries";
import { describeScope, isScoped, missingNames, toggleScope } from "./scope";

const EVERY = "__every__";

/**
 * Who an agent or pipeline is for: clients (every repo in each) and repos
 * ticked from DevSpace's clients. Nothing ticked is every client. Names no
 * longer in DevSpace's clients are kept and flagged, with a button to drop them.
 */
export function ClientScopeField({
  value,
  onChange,
  what,
}: {
  value: ClientScope | null | undefined;
  onChange: (scope: ClientScope | null) => void;
  /** "agent" or "pipeline", for the hint. */
  what: string;
}) {
  const clients = useClients();
  const list = clients.data?.clients ?? [];
  const missing = missingNames(value, list);
  const id = useId();

  return (
    <div role="group" aria-labelledby={id} className="flex flex-col gap-2">
      <span id={id} className="text-sm font-medium text-fg">
        For
      </span>
      {clients.isPending ? null : list.length === 0 ? (
        <p className="text-sm text-fg-muted">
          No clients yet. Add one in{" "}
          <Link to="/settings/clients" className="text-accent hover:underline">
            Settings › Clients
          </Link>
          .
        </p>
      ) : (
        <ul className="flex flex-col divide-y divide-border rounded-md border border-border bg-bg-subtle">
          {list.map((c) => (
            <ClientRow key={c.name} client={c} value={value} onChange={onChange} />
          ))}
        </ul>
      )}
      {missing.length > 0 && (
        <ul className="flex flex-col gap-1">
          {missing.map((name) => (
            <li key={name} className="flex items-center gap-2 text-xs text-warning">
              <TriangleAlert className="size-3.5 shrink-0" strokeWidth={1.5} />
              <span>
                <span className="font-mono">{name}</span> isn&apos;t in your clients (renamed or
                deleted?), so it can&apos;t run there.
              </span>
              <Button
                size="icon-sm"
                variant="ghost"
                aria-label={`Remove ${name}`}
                onClick={() =>
                  onChange(
                    toggleScope(toggleScope(value, "clients", name, false), "repos", name, false),
                  )
                }
              >
                <X className="size-3.5" strokeWidth={1.5} />
              </Button>
            </li>
          ))}
        </ul>
      )}
      <p className="text-xs text-fg-muted">
        {isScoped(value)
          ? `Its pickers list only the repos of ${describeScope(value)}, and a run on any other is refused.`
          : `Nothing ticked: this ${what} is for every client. Tick a client for all its repos, or a repo on its own.`}
      </p>
    </div>
  );
}

function ClientRow({
  client,
  value,
  onChange,
}: {
  client: ClientSummary;
  value: ClientScope | null | undefined;
  onChange: (scope: ClientScope | null) => void;
}) {
  const whole = (value?.clients ?? []).some((c) => c.toLowerCase() === client.name.toLowerCase());
  const clientId = useId();
  return (
    <li className="flex flex-col gap-2 px-3 py-2.5">
      <label htmlFor={clientId} className="flex items-center gap-2 text-sm">
        <Checkbox
          id={clientId}
          aria-label={`${client.name}, all its repos`}
          checked={whole}
          onCheckedChange={(on) =>
            onChange(toggleScope(value, "clients", client.name, on === true))
          }
        />
        <span className="font-medium text-fg">{client.name}</span>
        <span className="text-xs text-fg-subtle">
          {client.repos.length === 1 ? "1 repo" : `${client.repos.length} repos`}
        </span>
      </label>
      {client.repos.length > 0 && (
        <div className="flex flex-wrap gap-x-4 gap-y-1.5 pl-6">
          {client.repos.map((r) => (
            <RepoBox
              key={r.name}
              name={r.name}
              whole={whole}
              ticked={(value?.repos ?? []).some((x) => x.toLowerCase() === r.name.toLowerCase())}
              onChange={(on) => onChange(toggleScope(value, "repos", r.name, on))}
            />
          ))}
        </div>
      )}
    </li>
  );
}

function RepoBox({
  name,
  whole,
  ticked,
  onChange,
}: {
  name: string;
  whole: boolean;
  ticked: boolean;
  onChange: (on: boolean) => void;
}) {
  const id = useId();
  return (
    <label htmlFor={id} className="flex items-center gap-2 text-xs text-fg-muted">
      <Checkbox
        id={id}
        // A ticked client covers every repo in it.
        checked={whole || ticked}
        disabled={whole}
        onCheckedChange={(on) => onChange(on === true)}
      />
      <span className="font-mono">{name}</span>
    </label>
  );
}

/**
 * The lists' client filter: every client, or one, which shows what's for it
 * and what's for every client. Hidden when there are no clients.
 */
export function ClientFilter({
  value,
  onChange,
  clients,
}: {
  value: string | null;
  onChange: (client: string | null) => void;
  clients: ClientSummary[];
}) {
  if (clients.length === 0) return null;
  return (
    <Select value={value ?? EVERY} onValueChange={(v) => onChange(v === EVERY ? null : v)}>
      <SelectTrigger aria-label="Client" className="w-48">
        <SelectValue />
      </SelectTrigger>
      <SelectContent>
        <SelectItem value={EVERY}>Every client</SelectItem>
        {clients.map((c) => (
          <SelectItem key={c.name} value={c.name}>
            {c.name}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}
