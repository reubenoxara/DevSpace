import type { Shape } from "@/lib/ipc";

const DAY_NAMES = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

const pad = (n: number) => String(n).padStart(2, "0");
const time = (hour: number, minute: number) => `${pad(hour)}:${pad(minute)}`;

/** `Weekdays at 08:30`, `Every 15 minutes`, `Mon, Wed, Fri at 18:00`. */
export function describeShape(shape: Shape): string {
  switch (shape.kind) {
    case "everyMinutes":
      return shape.minutes === 1 ? "Every minute" : `Every ${shape.minutes} minutes`;
    case "hourly":
      return `Every hour at :${pad(shape.minute)}`;
    case "daily":
      return `Every day at ${time(shape.hour, shape.minute)}`;
    case "weekdays":
      return `Weekdays at ${time(shape.hour, shape.minute)}`;
    case "days": {
      const days = [...new Set(shape.days)].sort((a, b) => a - b);
      return `${days.map((d) => DAY_NAMES[d]).join(", ")} at ${time(shape.hour, shape.minute)}`;
    }
  }
}

/** The name a duplicated schedule starts with: `Morning pickup (copy)`, or none if unnamed. */
export function copyName(name: string | null): string {
  return name ? `${name} (copy)` : "";
}

/**
 * When a calendar schedule next fires, in local time, as launchd counts it.
 * `null` for "every N minutes", which counts from when launchd loaded it.
 */
export function nextRun(shape: Shape, from = new Date()): Date | null {
  if (shape.kind === "everyMinutes") return null;
  if (shape.kind === "hourly") {
    const next = new Date(from);
    next.setSeconds(0, 0);
    next.setMinutes(shape.minute);
    if (next <= from) next.setHours(next.getHours() + 1);
    return next;
  }
  const days =
    shape.kind === "daily"
      ? [0, 1, 2, 3, 4, 5, 6]
      : shape.kind === "weekdays"
        ? [1, 2, 3, 4, 5]
        : shape.days;
  for (let offset = 0; offset <= 7; offset++) {
    const next = new Date(from);
    next.setDate(from.getDate() + offset);
    next.setHours(shape.hour, shape.minute, 0, 0);
    if (next > from && days.includes(next.getDay())) return next;
  }
  return null;
}

/** `in 5m`, `in 3h`, `tomorrow 08:30`, `Mon 08:30`. */
export function formatUntil(date: Date, now = new Date()): string {
  const mins = Math.round((date.getTime() - now.getTime()) / 60000);
  if (mins < 1) return "in under a minute";
  if (mins < 60) return `in ${mins}m`;
  if (mins < 6 * 60) return `in ${Math.floor(mins / 60)}h ${mins % 60}m`;
  const at = time(date.getHours(), date.getMinutes());
  const tomorrow = new Date(now);
  tomorrow.setDate(now.getDate() + 1);
  if (date.toDateString() === now.toDateString()) return `today ${at}`;
  if (date.toDateString() === tomorrow.toDateString()) return `tomorrow ${at}`;
  return `${DAY_NAMES[date.getDay()]} ${at}`;
}
