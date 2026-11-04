import { Link } from "react-router";
import { Segmented } from "@/components/ui/segmented";
import type { AgentConnector, ConnectorInfo, ConnectorWhen } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import {
  CAN_BE_BEFORE,
  CONNECTOR_GROUPS,
  connectorPath,
  setConnector,
  type ConnectorUses,
} from "./model";
import { useConnectorLibrary } from "./queries";

type Choice = "off" | ConnectorWhen;

/** The Agent tab's Connectors: per read, Off, Before or During. */
export function ConnectorPicker({
  projectId,
  value,
  ticket,
  onChange,
}: {
  projectId: string;
  value: ConnectorUses;
  /** Whether the agent fetches a ticket, which Before reads come from. */
  ticket: boolean;
  onChange: (uses: ConnectorUses) => void;
}) {
  const library = useConnectorLibrary(projectId);
  const info = (id: string) => library.data?.find((c) => c.id === id);

  return (
    <section aria-label="Connectors" className="flex max-w-[760px] flex-col gap-4">
      <p className="text-sm text-fg-muted">
        Read-only reads DevSpace makes with the client's logins, so the agent never holds a token.{" "}
        <strong className="font-medium text-fg">Before</strong> fetches what the ticket links before
        the agent starts; <strong className="font-medium text-fg">During</strong> lets the agent
        call it while it runs. Logins and tests are on the <Link to="/agents">Agents</Link> page.
      </p>
      {CONNECTOR_GROUPS.map((group) => (
        <ServiceChoices
          key={group.id}
          projectId={projectId}
          group={group}
          info={info(group.id)}
          value={value}
          ticket={ticket}
          onChange={onChange}
        />
      ))}
    </section>
  );
}

function ServiceChoices({
  projectId,
  group,
  info,
  value,
  ticket,
  onChange,
}: {
  projectId: string;
  group: (typeof CONNECTOR_GROUPS)[number];
  info: ConnectorInfo | undefined;
  value: ConnectorUses;
  ticket: boolean;
  onChange: (uses: ConnectorUses) => void;
}) {
  const ready = info?.clients.filter((c) => c.ready).length ?? 0;
  const total = info?.clients.length ?? 0;

  return (
    <div
      role="group"
      aria-label={group.service}
      className="flex flex-col rounded-md border border-border"
    >
      <div className="flex items-baseline justify-between gap-4 border-b border-border px-4 py-2.5">
        <Link to={connectorPath(projectId, group.id)} className="text-sm font-medium">
          {group.service}
        </Link>
        {info && (
          <span className={cn("text-xs", ready < total ? "text-warning" : "text-fg-subtle")}>
            Login set up for {ready} of {total} {total === 1 ? "client" : "clients"}
          </span>
        )}
      </div>
      <ul className="divide-y divide-border">
        {group.reads.map((read) => {
          const detail = info?.reads.find((r) => r.id === read.id);
          return (
            <ReadChoice
              key={read.id}
              id={read.id}
              label={read.label}
              description={detail?.description}
              beforeFrom={detail?.before ?? null}
              value={value[read.id] ?? "off"}
              ticket={ticket}
              onChange={(choice) =>
                onChange(setConnector(value, read.id, choice === "off" ? null : choice))
              }
            />
          );
        })}
      </ul>
    </div>
  );
}

function ReadChoice({
  id,
  label,
  description,
  beforeFrom,
  value,
  ticket,
  onChange,
}: {
  id: AgentConnector;
  label: string;
  description: string | undefined;
  beforeFrom: string | null;
  value: Choice;
  ticket: boolean;
  onChange: (choice: Choice) => void;
}) {
  const canBefore = CAN_BE_BEFORE.includes(id);
  return (
    <li className="flex items-center gap-4 px-4 py-2.5">
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className="text-sm text-fg">{label}</span>
        {description && <span className="text-xs text-fg-muted">{description}</span>}
        {value === "before" && beforeFrom && (
          <span className="text-xs text-fg-subtle">Before the run: {beforeFrom}</span>
        )}
      </div>
      <Segmented
        aria-label={`${label} (${id})`}
        value={value}
        onValueChange={onChange}
        options={[
          { value: "off", label: "Off" },
          {
            value: "before",
            label: "Before",
            disabled: !canBefore || !ticket,
            title: !canBefore
              ? "Only the agent can call this: there's nothing in a ticket to fetch it from."
              : !ticket
                ? "Before reads come from the ticket: turn on Fetch the ticket in Settings."
                : undefined,
          },
          { value: "during", label: "During" },
        ]}
      />
    </li>
  );
}
