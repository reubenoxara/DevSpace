import { Link } from "react-router";
import { Badge } from "@/components/ui/badge";
import { StatusDot } from "@/components/ui/status-dot";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import { formatDateTime, formatRelative } from "@/features/runs/format";
import { useNow } from "@/features/runs/useNow";
import type { AgentSession } from "@/lib/ipc";
import { formatCost, formatTokens, isLive, plural, sessionDuration, sessionStatus } from "./format";

/** Agent sessions, newest first: one row per log. */
export function SessionsTable({ sessions }: { sessions: AgentSession[] }) {
  const now = useNow(sessions.some((s) => isLive(s)));

  return (
    <Table aria-label="Agent sessions">
      <TableHeader>
        <TableRow className="hover:bg-transparent">
          <TableHead className="w-28">Status</TableHead>
          <TableHead>Ticket</TableHead>
          <TableHead className="w-28">Started</TableHead>
          <TableHead className="w-24 text-right">Duration</TableHead>
          <TableHead className="w-20 text-right">Agents</TableHead>
          <TableHead className="w-28 text-right">Peak context</TableHead>
          <TableHead className="w-20 text-right">Cost</TableHead>
          <TableHead className="w-20">Run</TableHead>
        </TableRow>
      </TableHeader>
      <TableBody>
        {sessions.map((s) => {
          const { status, label } = sessionStatus(s, now);
          return (
            <TableRow key={s.id}>
              <TableCell>
                <StatusDot status={status} label={label} />
              </TableCell>
              <TableCell className="max-w-0">
                <div className="flex items-center gap-2">
                  <span className="truncate font-mono text-xs" title={s.id}>
                    {s.ticket ?? s.id}
                  </span>
                  <SessionFlags session={s} />
                </div>
              </TableCell>
              <TableCell
                className="text-fg-muted"
                title={s.startedAt ? formatDateTime(s.startedAt) : undefined}
              >
                {s.startedAt ? formatRelative(s.startedAt, now) : "—"}
              </TableCell>
              <TableCell className="text-right font-mono text-xs text-fg-muted">
                {sessionDuration(s, now) ?? "—"}
              </TableCell>
              <TableCell
                className="text-right font-mono text-xs"
                title={`${plural(s.modelCalls, "model call")}${s.turns === null ? "" : `, ${plural(s.turns, "turn")}`}`}
              >
                {s.agents}
              </TableCell>
              <TableCell className="text-right font-mono text-xs">
                {s.peakContext ? formatTokens(s.peakContext) : "—"}
              </TableCell>
              <TableCell className="text-right font-mono text-xs">
                {formatCost(s.costUsd)}
              </TableCell>
              <TableCell>
                {s.runId ? (
                  <Link
                    to={`/runs/${s.runId}`}
                    className="focus-ring rounded-sm text-accent hover:underline"
                  >
                    Open
                  </Link>
                ) : (
                  <span
                    className="text-fg-subtle"
                    title="Started outside DevSpace, from a terminal or the tool's own UI"
                  >
                    —
                  </span>
                )}
              </TableCell>
            </TableRow>
          );
        })}
      </TableBody>
    </Table>
  );
}

/** Refused tool calls and rate limits, as small badges. */
export function SessionFlags({ session }: { session: AgentSession }) {
  return (
    <>
      {session.refusals > 0 && (
        <Badge variant="warning" title="Tool calls the agent's permissions turned away">
          {session.refusals} refused
        </Badge>
      )}
      {session.rateLimited && (
        <Badge variant="error" title="A model call was turned away by a usage limit">
          Rate-limited
        </Badge>
      )}
    </>
  );
}
