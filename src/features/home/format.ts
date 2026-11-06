import type { NeedKind } from "@/lib/ipc";

/** How long something has waited: `under a minute`, `12m`, `3h 5m`, `2d 4h`. */
export function formatWait(ms: number): string {
  const m = Math.floor(Math.max(0, ms) / 60_000);
  if (m < 1) return "under a minute";
  if (m < 60) return `${m}m`;
  const h = Math.floor(m / 60);
  if (h < 24) return m % 60 ? `${h}h ${m % 60}m` : `${h}h`;
  const d = Math.floor(h / 24);
  return h % 24 ? `${d}d ${h % 24}h` : `${d}d`;
}

/** `14:20`, local time. */
export function formatClock(iso: string): string {
  return new Date(iso).toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" });
}

/** The button that opens the page where a row is answered. */
export const OPEN_LABEL: Record<NeedKind, string> = {
  paused: "Runs",
  gate: "Review",
  approval: "Review",
  question: "Answer",
  cap: "Review",
  failed: "Open run",
  lost: "Open run",
  refusals: "Review",
  incomplete: "Open run",
  tokenExpiry: "Claude accounts",
};

/** What a row waits for, in a word, beside its title. */
export const KIND_LABEL: Record<NeedKind, string> = {
  paused: "Paused",
  gate: "Gate",
  approval: "Approval",
  question: "Question",
  cap: "Caps",
  failed: "Failed",
  lost: "Lost",
  refusals: "Refused",
  incomplete: "Incomplete",
  tokenExpiry: "Token",
};

/** `80%`, or a dash before anything has finished. */
export function formatShare(share: number | null): string {
  return share === null ? "—" : `${Math.round(share * 100)}%`;
}
