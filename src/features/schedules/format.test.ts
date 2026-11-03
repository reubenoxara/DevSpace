import { describe, expect, it } from "vitest";
import { describeShape, formatUntil, nextRun } from "./format";

// Wednesday 4 November 2026, 09:00 local time.
const wed = new Date(2026, 10, 4, 9, 0, 0);

describe("schedule format", () => {
  it("describes shapes", () => {
    expect(describeShape({ kind: "weekdays", hour: 8, minute: 30 })).toBe("Weekdays at 08:30");
    expect(describeShape({ kind: "everyMinutes", minutes: 15 })).toBe("Every 15 minutes");
    expect(describeShape({ kind: "hourly", minute: 5 })).toBe("Every hour at :05");
    expect(describeShape({ kind: "days", days: [5, 1, 3, 1], hour: 18, minute: 0 })).toBe(
      "Mon, Wed, Fri at 18:00",
    );
  });

  it("finds the next run in local time", () => {
    expect(wed.getDay()).toBe(3);
    // Weekdays 08:30 has passed today, so Thursday.
    expect(nextRun({ kind: "weekdays", hour: 8, minute: 30 }, wed)).toEqual(
      new Date(2026, 10, 5, 8, 30),
    );
    expect(nextRun({ kind: "daily", hour: 17, minute: 0 }, wed)).toEqual(
      new Date(2026, 10, 4, 17, 0),
    );
    expect(nextRun({ kind: "hourly", minute: 0 }, wed)).toEqual(new Date(2026, 10, 4, 10, 0));
    // Friday evening, a weekday schedule waits for Monday.
    const fri = new Date(2026, 10, 6, 20, 0);
    expect(nextRun({ kind: "weekdays", hour: 8, minute: 30 }, fri)).toEqual(
      new Date(2026, 10, 9, 8, 30),
    );
    expect(nextRun({ kind: "days", days: [3], hour: 9, minute: 0 }, wed)).toEqual(
      new Date(2026, 10, 11, 9, 0),
    );
    expect(nextRun({ kind: "everyMinutes", minutes: 5 }, wed)).toBeNull();
  });

  it("says how long until then", () => {
    expect(formatUntil(new Date(2026, 10, 4, 9, 20), wed)).toBe("in 20m");
    expect(formatUntil(new Date(2026, 10, 4, 11, 30), wed)).toBe("in 2h 30m");
    expect(formatUntil(new Date(2026, 10, 4, 17, 0), wed)).toBe("today 17:00");
    expect(formatUntil(new Date(2026, 10, 5, 8, 30), wed)).toBe("tomorrow 08:30");
    expect(formatUntil(new Date(2026, 10, 10, 8, 30), wed)).toBe("Tue 08:30");
  });
});
