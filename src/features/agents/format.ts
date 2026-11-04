import type { Status } from "@/components/ui/status-dot";
import { formatDuration } from "@/features/runs/format";
import type { AgentSession } from "@/lib/ipc";

/**
 * A session without its closing result whose log was written to this
 * recently is taken to be still going; an older one was cut off. Tool calls
 * such as a test run can go quiet for a few minutes, hence the margin.
 */
export const LIVE_FOR_MS = 10 * 60 * 1000;

export function isLive(session: AgentSession, now = Date.now()): boolean {
  if (session.finished || !session.endedAt) return false;
  return now - Date.parse(session.endedAt) < LIVE_FOR_MS;
}

/** The status dot and its label for a session. */
export function sessionStatus(
  session: AgentSession,
  now = Date.now(),
): { status: Status; label: string } {
  if (session.finished) {
    return session.isError
      ? { status: "failed", label: "Failed" }
      : { status: "succeeded", label: "Finished" };
  }
  if (isLive(session, now)) return { status: "running", label: "Running" };
  return { status: "lost", label: "Cut off" };
}

/** `$0.42`, `$12.30`; `—` before the session reports its cost. */
export function formatCost(usd: number | null): string {
  return usd === null ? "—" : `$${usd.toFixed(2)}`;
}

/** Tokens as `850`, `12.4k`, `184k`, `1.2M`. */
export function formatTokens(n: number): string {
  if (n < 1000) return String(n);
  if (n < 100_000) return `${(n / 1000).toFixed(1).replace(/\.0$/, "")}k`;
  if (n < 1_000_000) return `${Math.round(n / 1000)}k`;
  return `${(n / 1_000_000).toFixed(1).replace(/\.0$/, "")}M`;
}

/** The sum of the sessions' reported costs. */
export function totalCost(sessions: AgentSession[]): number {
  return sessions.reduce((sum, s) => sum + (s.costUsd ?? 0), 0);
}

/** `1 agent`, `3 agents`, and the like. */
export function plural(n: number, one: string, many = `${one}s`): string {
  return `${n} ${n === 1 ? one : many}`;
}

/** From the log's first line to its last (or now, while it's going). */
export function sessionDuration(s: AgentSession, now = Date.now()): string | null {
  if (!s.startedAt) return null;
  const end = isLive(s, now) ? now : s.endedAt ? Date.parse(s.endedAt) : null;
  return end === null ? null : formatDuration(end - Date.parse(s.startedAt));
}

/** The URL of a session's page. Log ids are paths (`logs/x.jsonl`). */
export function sessionPath(projectId: string, id: string): string {
  const path = id.split("/").map(encodeURIComponent).join("/");
  return `/runs/sessions/${encodeURIComponent(projectId)}/${path}`;
}
