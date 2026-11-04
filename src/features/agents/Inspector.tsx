import { useState, type ReactNode } from "react";
import { Badge } from "@/components/ui/badge";
import { formatDateTime, formatDuration } from "@/features/runs/format";
import type { AgentView, CallView, SessionView } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { ContextGauge } from "./ContextGauge";
import { formatCost, formatTokens, plural } from "./format";
import {
  agentState,
  callAt,
  compression,
  handoffs,
  layout,
  ms,
  PART_BG,
  PART_HINT,
  PART_LABEL,
  parts,
  peakContext,
  windowFor,
  type AgentState,
  type GraphMode,
} from "./model";
import type { Selection } from "./selection";

type Props = {
  view: SessionView;
  mode: GraphMode;
  live: boolean;
  t: number;
  start: number;
  selection: Selection;
  onSelect: (s: Selection) => void;
};

/** Details of what's selected, at the playhead. */
export function Inspector(props: Props) {
  const { view, mode, selection } = props;
  const agent = (i: number) => view.agents[i];
  switch (selection.kind) {
    case "agent":
      return agent(selection.index) ? (
        <AgentPanel {...props} agent={agent(selection.index)} />
      ) : null;
    case "call": {
      const a = agent(selection.agent);
      const call = a?.calls[selection.n];
      return call ? <CallPanel agent={a} call={call} n={selection.n} view={view} /> : null;
    }
    case "tool": {
      const a = agent(selection.agent);
      const tool = a?.tools[selection.n];
      if (!tool) return null;
      const s = ms(tool.startedAt);
      const e = ms(tool.endedAt);
      return (
        <Panel title={tool.name} subtitle={agentName(a)}>
          <Facts
            rows={[
              [
                "Called on",
                <span className="font-mono text-xs break-all">{tool.summary || "—"}</span>,
              ],
              ["Started", tool.startedAt ? formatDateTime(tool.startedAt) : "—"],
              ["Took", s !== null && e !== null ? formatDuration(e - s) : "Still going"],
              [
                "Outcome",
                tool.refused ? (
                  <Badge variant="error">Refused</Badge>
                ) : tool.isError ? (
                  <Badge variant="error">Error</Badge>
                ) : e !== null ? (
                  "Done"
                ) : (
                  "—"
                ),
              ],
            ]}
          />
        </Panel>
      );
    }
    case "node":
    case "edge": {
      const node = layout(view, mode).find((n) => n.key === selection.key);
      if (!node) return null;
      return selection.kind === "node" ? (
        <RolePanel {...props} members={node.members} label={node.label} />
      ) : (
        <EdgePanel {...props} members={node.members} label={node.label} />
      );
    }
  }
}

function agentName(a: AgentView) {
  return a.index === 0 ? "Orchestrator" : (a.description ?? a.role);
}

const STATE_LABEL: Record<AgentState, string> = {
  waiting: "Not spawned yet",
  active: "Active",
  done: "Done",
  failed: "Failed",
};

function AgentPanel({ view, live, t, start, agent: a, onSelect }: Props & { agent: AgentView }) {
  const call = callAt(a, t);
  const ratio = compression(a);
  const refused = a.tools.filter((x) => x.refused).length;
  const errors = a.tools.filter((x) => x.isError && !x.refused).length;
  return (
    <Panel title={agentName(a)} subtitle={a.index === 0 ? null : a.role}>
      <Facts
        rows={[
          ["Status", STATE_LABEL[agentState(a, view, live, t, start)]],
          ["Model calls", String(a.calls.length)],
          [
            "Tool calls",
            <>
              {a.tools.length}
              {refused > 0 && (
                <Badge variant="error" className="ml-2">
                  {refused} refused
                </Badge>
              )}
              {errors > 0 && (
                <Badge variant="warning" className="ml-2">
                  {plural(errors, "error")}
                </Badge>
              )}
            </>,
          ],
          ["Peak context", formatTokens(peakContext(a))],
          [
            "Cost",
            a.costUsd === null ? (
              "—"
            ) : (
              <span title="Its share of the session's cost, by its model calls at their model's prices">
                ~{formatCost(a.costUsd)}
              </span>
            ),
          ],
          ...(a.index === 0
            ? []
            : ([
                ["Task", `~${formatTokens(a.taskTokens)} tokens`],
                [
                  "Handed back",
                  a.resultTokens === null ? "Not yet" : `~${formatTokens(a.resultTokens)} tokens`,
                ],
                [
                  "Compression",
                  ratio === null ? (
                    "—"
                  ) : (
                    <span title="Peak context held ÷ tokens handed back">{ratio.toFixed(1)}×</span>
                  ),
                ],
              ] as [string, ReactNode][])),
        ]}
      />
      <Breakdown call={call} view={view} heading="Context now" />
      {call && (
        <button
          type="button"
          className="focus-ring self-start rounded-sm text-xs text-accent hover:underline"
          onClick={() => onSelect({ kind: "call", agent: a.index, n: a.calls.indexOf(call) })}
        >
          Open this model call
        </button>
      )}
      <ToolList agent={a} t={t} onSelect={onSelect} />
      {a.task && <Text heading={a.index === 0 ? "Prompt" : "Task"} text={a.task} />}
      {a.result && <Text heading="Handed back" text={a.result} />}
    </Panel>
  );
}

function CallPanel({
  agent: a,
  call,
  n,
  view,
}: {
  agent: AgentView;
  call: CallView;
  n: number;
  view: SessionView;
}) {
  return (
    <Panel title={`Model call ${n + 1} of ${a.calls.length}`} subtitle={agentName(a)}>
      <Facts
        rows={[
          ["At", call.at ? formatDateTime(call.at) : "—"],
          ["Context", <span className="font-mono">{call.context.toLocaleString("en-GB")}</span>],
          ["Not cached", <span className="font-mono">{call.input.toLocaleString("en-GB")}</span>],
          [
            "Read from cache",
            <span className="font-mono">{call.cacheRead.toLocaleString("en-GB")}</span>,
          ],
          [
            "Written to cache",
            <span className="font-mono">{call.cacheCreation.toLocaleString("en-GB")}</span>,
          ],
          ["Output", <span className="font-mono">{call.output.toLocaleString("en-GB")}</span>],
        ]}
      />
      <Breakdown call={call} view={view} heading="What it was made of" />
    </Panel>
  );
}

function RolePanel({
  view,
  live,
  t,
  start,
  members,
  label,
  onSelect,
}: Props & { members: AgentView[]; label: string }) {
  const contextWindow = windowFor(view);
  return (
    <Panel title={label} subtitle={plural(members.length, "instance")}>
      <ul className="flex flex-col gap-3">
        {members.map((a) => {
          const ratio = compression(a);
          return (
            <li key={a.index}>
              <button
                type="button"
                onClick={() => onSelect({ kind: "agent", index: a.index })}
                className="focus-ring flex w-full flex-col gap-1.5 rounded-sm border border-border p-2.5 text-left transition-colors hover:bg-bg-hover"
              >
                <span className="flex items-center justify-between gap-2 text-sm">
                  <span className="truncate font-medium">{agentName(a)}</span>
                  <span className="shrink-0 text-xs text-fg-muted">
                    {STATE_LABEL[agentState(a, view, live, t, start)]}
                  </span>
                </span>
                <ContextGauge call={callAt(a, t)} window={contextWindow} />
                <span className="flex justify-between font-mono text-xs text-fg-muted">
                  <span>held {formatTokens(peakContext(a))}</span>
                  <span>back {a.resultTokens === null ? "—" : formatTokens(a.resultTokens)}</span>
                  <span>{ratio === null ? "—" : `${ratio.toFixed(1)}×`}</span>
                  <span>{a.costUsd === null ? "—" : `~${formatCost(a.costUsd)}`}</span>
                </span>
              </button>
            </li>
          );
        })}
      </ul>
    </Panel>
  );
}

function EdgePanel({ t, start, members, label }: Props & { members: AgentView[]; label: string }) {
  const list = handoffs(members, start)
    .filter((h) => h.at <= t)
    .sort((a, b) => b.at - a.at);
  return (
    <Panel title={`Handoffs to ${label}`} subtitle={plural(list.length, "handoff")}>
      {list.length === 0 && <p className="text-sm text-fg-muted">Nothing handed over yet.</p>}
      {list.map((h) => (
        <section key={`${h.agent.index}-${h.direction}`} className="flex flex-col gap-1.5">
          <div className="flex items-center gap-2 text-sm">
            <span
              className={cn(
                "size-2 rounded-full",
                h.direction === "task" ? "bg-strand-task" : "bg-strand-result",
              )}
              aria-hidden
            />
            <span className="font-medium">
              {h.direction === "task" ? "Task down" : "Result up"}
            </span>
            <span className="font-mono text-xs text-fg-muted">~{formatTokens(h.tokens)}</span>
            <span
              className="ml-auto text-xs text-fg-subtle"
              title={formatDateTime(new Date(h.at).toISOString())}
            >
              +{formatDuration(h.at - start)}
            </span>
          </div>
          {members.length > 1 && (
            <span className="text-xs text-fg-muted">{agentName(h.agent)}</span>
          )}
          {h.text && <pre className={TEXT_CLASS}>{h.text}</pre>}
        </section>
      ))}
    </Panel>
  );
}

function Breakdown({
  call,
  view,
  heading,
}: {
  call: CallView | null;
  view: SessionView;
  heading: string;
}) {
  if (!call) return null;
  const contextWindow = windowFor(view);
  return (
    <section className="flex flex-col gap-2">
      <div className="flex items-baseline justify-between">
        <h3 className="text-xs font-medium text-fg-subtle">{heading}</h3>
        <span className="font-mono text-xs text-fg-muted">
          {formatTokens(call.context)} / {formatTokens(contextWindow)}
        </span>
      </div>
      <ContextGauge call={call} window={contextWindow} className="h-2" />
      <ul className="flex flex-col gap-1 text-xs">
        {parts(call).map((p) => (
          <li
            key={p.part}
            className="flex items-center gap-2"
            title={
              p.part === "unattributed" ? "What the estimate couldn't place" : PART_HINT[p.part]
            }
          >
            <span className={cn("size-2 rounded-[2px]", PART_BG[p.part])} aria-hidden />
            <span className="text-fg-muted">
              {p.part === "unattributed" ? "Unattributed" : PART_LABEL[p.part]}
            </span>
            <span className="ml-auto font-mono">~{formatTokens(Math.round(p.tokens))}</span>
          </li>
        ))}
      </ul>
      {call.breakdown && (
        <p className="text-xs text-fg-subtle">
          The total is exact; the parts are estimated at {view.charsPerToken} characters per token.
        </p>
      )}
    </section>
  );
}

/** How many tool calls the list shows before "Show all". */
const TOOLS_SHOWN = 30;

/** An agent's tool calls up to the playhead, newest first. */
function ToolList({
  agent: a,
  t,
  onSelect,
}: {
  agent: AgentView;
  t: number;
  onSelect: (s: Selection) => void;
}) {
  const [all, setAll] = useState(false);
  const made = a.tools
    .map((tool, n) => ({ tool, n, s: ms(tool.startedAt) }))
    .filter((x) => x.s !== null && x.s <= t)
    .reverse();
  if (made.length === 0) return null;
  const shown = all ? made : made.slice(0, TOOLS_SHOWN);
  return (
    <section aria-label="Tool calls" className="flex flex-col gap-1.5">
      <h3 className="text-xs font-medium text-fg-subtle">
        Tool calls{" "}
        <span className="font-normal">
          ({made.length}
          {made.length < a.tools.length && ` of ${a.tools.length}`})
        </span>
      </h3>
      <ul className="flex flex-col">
        {shown.map(({ tool, n, s }) => {
          const e = ms(tool.endedAt);
          const done = e !== null && e <= t;
          return (
            <li key={n}>
              <button
                type="button"
                onClick={() => onSelect({ kind: "tool", agent: a.index, n })}
                className="focus-ring flex w-full items-center gap-2 rounded-sm px-1.5 py-1 text-left text-xs transition-colors hover:bg-bg-hover"
              >
                <span
                  className={cn(
                    "w-16 shrink-0 truncate font-mono",
                    tool.refused || tool.isError ? "text-error" : "text-fg",
                  )}
                >
                  {tool.name}
                </span>
                <span
                  className="min-w-0 flex-1 truncate font-mono text-fg-muted"
                  title={tool.summary}
                >
                  {tool.summary || "—"}
                </span>
                <span className="shrink-0 font-mono text-fg-subtle">
                  {tool.refused ? "refused" : done && s !== null ? formatDuration(e - s) : "…"}
                </span>
              </button>
            </li>
          );
        })}
      </ul>
      {made.length > TOOLS_SHOWN && (
        <button
          type="button"
          onClick={() => setAll(!all)}
          className="focus-ring self-start rounded-sm text-xs text-accent hover:underline"
        >
          {all ? "Show fewer" : `Show all ${made.length}`}
        </button>
      )}
    </section>
  );
}

const TEXT_CLASS =
  "max-h-64 overflow-auto rounded-sm border border-border bg-bg p-2.5 font-mono text-xs whitespace-pre-wrap break-words text-fg-muted select-text";

function Text({ heading, text }: { heading: string; text: string }) {
  return (
    <section className="flex flex-col gap-1.5">
      <h3 className="text-xs font-medium text-fg-subtle">{heading}</h3>
      <pre className={TEXT_CLASS}>{text}</pre>
    </section>
  );
}

function Facts({ rows }: { rows: [string, ReactNode][] }) {
  return (
    <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1.5 text-sm">
      {rows.map(([k, v]) => (
        <div key={k} className="contents">
          <dt className="text-fg-subtle">{k}</dt>
          <dd className="min-w-0 text-right">{v}</dd>
        </div>
      ))}
    </dl>
  );
}

function Panel({
  title,
  subtitle,
  children,
}: {
  title: string;
  subtitle?: string | null;
  children: ReactNode;
}) {
  return (
    <div className="flex flex-col gap-5">
      <header className="flex flex-col gap-0.5">
        <h2 className="text-base font-semibold break-words">{title}</h2>
        {subtitle && <p className="text-xs text-fg-muted">{subtitle}</p>}
      </header>
      {children}
    </div>
  );
}
