import { describe, expect, it } from "vitest";
import { buckets, byDay, dayKey, firstWeekday, hourTicks, review, streaks, sum } from "../src/lib/stats";

const at = (y: number, m: number, d: number, h = 12, min = 0) => new Date(y, m - 1, d, h, min);
const span = (start: Date, minutes: number, gameId = "a") => ({ gameId, startedAt: start.toISOString(), endedAt: new Date(start.getTime() + minutes * 60_000).toISOString() });

describe("play stats", () => {
  it("splits a session at local midnight", () => {
    const d = byDay([span(at(2026, 12, 31, 23, 30), 90)]);
    expect([sum(d.get("2026-12-31")), sum(d.get("2027-01-01"))]).toEqual([1800, 3600]);
  });

  it("fills every bucket and puts today in the last one", () => {
    const now = at(2026, 12, 22, 9);
    const d = byDay([span(at(2026, 12, 22, 8), 30), span(at(2026, 12, 9), 60), span(at(2026, 12, 8), 60), span(at(2026, 1, 5), 60, "b")]);
    const days = buckets(d, "days", now);
    expect(days).toHaveLength(14);
    expect([days[13].seconds, days[0].seconds]).toEqual([1800, 3600]);
    const weeks = buckets(d, "weeks", now);
    expect([weeks.length, dayKey(weeks[25].from), dayKey(weeks[25].to)]).toEqual([26, "2026-12-16", "2026-12-22"]);
    // Neighbouring weeks touch without overlapping.
    weeks.slice(1).forEach((w, i) => expect(w.from.getTime()).toBeGreaterThan(weeks[i].to.getTime()));
    const months = buckets(d, "months", now);
    expect([months.length, months[0].seconds, months[11].seconds]).toEqual([12, 3600, 9000]);
  });

  it("counts streaks, forgiving a today that hasn't been played yet", () => {
    const d = byDay([1, 2, 3, 10, 11].map((x) => span(at(2026, 12, x), 30)));
    expect(streaks(d, at(2026, 12, 12))).toEqual({ current: 2, longest: 3 });
    expect(streaks(d, at(2026, 12, 13))).toEqual({ current: 0, longest: 3 });
    expect(streaks(new Map())).toEqual({ current: 0, longest: 0 });
  });

  it("reviews one year only", () => {
    const d = byDay([span(at(2025, 6, 1), 600), span(at(2026, 3, 7), 60), span(at(2026, 3, 8), 120, "b"), span(at(2026, 5, 1), 30)]);
    const r = review(d, 2026)!;
    expect([r.seconds, r.daysPlayed, r.topMonth, r.games[0].gameId, r.biggestDay.key, r.longestStreak]).toEqual([12600, 3, 2, "b", "2026-03-08", 2]);
    expect(review(d, 2024)).toBeNull();
  });

  it("picks axis steps that cover the tallest bar", () => {
    for (const s of [0, 60, 3600, 5000, 40_000, 400_000, 9_000_000]) {
      const t = hourTicks(s);
      expect(t[t.length - 1] * 3600).toBeGreaterThanOrEqual(s);
      expect(t.length).toBeLessThanOrEqual(5);
    }
    expect(firstWeekday("not a locale!")).toBe(1);
  });
});
