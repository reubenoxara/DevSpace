import { useState } from "react";
import { Link } from "react-router";
import { Segmented } from "@/components/ui/segmented";
import type { AgentConnector, ConnectorInfo, ConnectorWhen } from "@/lib/ipc";
import { useProjects } from "@/lib/queries";
import { cn } from "@/lib/utils";
import {
  BEFORE_WITHOUT_TICKET,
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
  const projects = useProjects();
  // Each repo's client, to group the repos under it.
  const groups = Object.fromEntries(
    (projects.data?.find((p) => p.id === projectId)?.clientOptions ?? []).map((o) => [
      o.name,
      o.group,
    ]),
  );

  return (
    <section aria-label="Connectors" className="flex max-w-[760px] flex-col gap-4">
      <p className="text-sm text-fg-muted">
        Read-only reads DevSpace makes with the client's logins, so the agent never holds a token.{" "}
        <strong className="font-medium text-fg">Before</strong> fetches what the ticket links before
        the agent starts; <strong className="font-medium text-fg">During</strong> lets the agent
        call it while it runs. Logins and tests are in{" "}
        <Link to="/settings/connectors">Settings › Connectors</Link>.
      </p>
      {CONNECTOR_GROUPS.map((group) => (
        <ServiceChoices
          key={group.id}
          group={group}
          info={info(group.id)}
          groups={groups}
          value={value}
          ticket={ticket}
          onChange={onChange}
        />
      ))}
    </section>
  );
}

function ServiceChoices({
  group,
  info,
  groups,
  value,
  ticket,
  onChange,
}: {
  group: (typeof CONNECTOR_GROUPS)[number];
  info: ConnectorInfo | undefined;
  /** Each repo's client, if it has one. */
  groups: Record<string, string | null>;
  value: ConnectorUses;
  ticket: boolean;
  onChange: (uses: ConnectorUses) => void;
}) {
  const connected = info?.clients.filter((c) => c.connected) ?? [];
  const notReady = connected.filter((c) => !c.ready).length;
  const [showRepos, setShowRepos] = useState(false);
  // The repos under their client, those without one last.
  const byClient = new Map<string, NonNullable<typeof info>["clients"]>();
  for (const c of info?.clients ?? []) {
    const key = groups[c.client] ?? "";
    byClient.set(key, [...(byClient.get(key) ?? []), c]);
  }
  const ordered = [...byClient.entries()].sort(([a], [b]) =>
    a === "" ? 1 : b === "" ? -1 : a.localeCompare(b),
  );

  return (
    <div
      role="group"
      aria-label={group.service}
      className="flex flex-col rounded-md border border-border"
    >
      <div className="flex items-baseline justify-between gap-4 border-b border-border px-4 py-2.5">
        <Link to={connectorPath(group.id)} className="text-sm font-medium">
          {group.service}
        </Link>
        {info && (
          <button
            type="button"
            aria-expanded={showRepos}
            onClick={() => setShowRepos((v) => !v)}
            className={cn(
              "focus-ring rounded-sm text-xs hover:underline",
              notReady > 0 ? "text-warning" : "text-fg-subtle",
            )}
          >
            {connected.length === 0
              ? "Not connected on any repo"
              : `Connected on ${connected.length} ${connected.length === 1 ? "repo" : "repos"}${notReady > 0 ? `, ${notReady} not set up` : ""}`}
          </button>
        )}
      </div>
      {showRepos && info && (
        <div
          role="region"
          aria-label={`${group.service} by repo`}
          className="flex flex-col gap-3 border-b border-border bg-bg px-4 py-3"
        >
          {ordered.map(([client, repos]) => (
            <div key={client || "none"} className="flex flex-col gap-1">
              <span className="text-xs text-fg-muted">{client || "No client"}</span>
              <ul className="flex flex-col gap-1">
                {repos.map((r) => (
                  <li key={r.client} className="flex items-baseline gap-2 text-[13px]">
                    <span
                      aria-hidden
                      className={cn(
                        "size-1.5 shrink-0 translate-y-[-1px] rounded-full",
                        !r.connected ? "bg-fg-subtle" : r.ready ? "bg-success" : "bg-warning",
                      )}
                    />
                    <span className="font-mono">{r.client}</span>
                    <span className="text-xs text-fg-muted">
                      {!r.connected
                        ? "not connected: its reads are skipped"
                        : r.ready
                          ? "set up"
                          : group.id === "sigrid" && r.missing.includes("SIGRID_SYSTEM")
                            ? "no SIGRID_SYSTEM: its Sigrid reads are skipped"
                            : `needs ${r.missing.join(", ")}`}
                    </span>
                  </li>
                ))}
              </ul>
            </div>
          ))}
        </div>
      )}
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
  const needsTicket = !BEFORE_WITHOUT_TICKET.includes(id);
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
            disabled: !canBefore || (needsTicket && !ticket),
            title: !canBefore
              ? "Only the agent can call this: there's nothing in a ticket to fetch it from."
              : needsTicket && !ticket
                ? "Before reads come from the ticket: turn on Fetch the ticket in Settings."
                : undefined,
          },
          { value: "during", label: "During" },
        ]}
      />
    </li>
  );
}
