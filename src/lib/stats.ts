// Play-time maths for the Stats page. Days are the user's local calendar days, and a
// session that runs past midnight counts towards both.

import type { PlaySpan } from "./types";

/** Seconds per game, per local day ("2026-12-22"). */
export type Days = Map<string, Map<string, number>>;

const startOf = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate());
/** Calendar arithmetic, so days that are 23 or 25 hours long don't shift anything. */
export const addDays = (d: Date, n: number) => new Date(d.getFullYear(), d.getMonth(), d.getDate() + n);
export const dayKey = (d: Date) => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
export const fromKey = (k: string) => { const [y, m, d] = k.split("-").map(Number); return new Date(y, m - 1, d); };
export const sum = (m: Map<string, number> | undefined) => (m ? [...m.values()].reduce((a, b) => a + b, 0) : 0);

export function byDay(spans: PlaySpan[]): Days {
  const days: Days = new Map();
  for (const s of spans) {
    let from = new Date(s.startedAt);
    const end = new Date(s.endedAt);
    while (from < end) {
      const midnight = addDays(from, 1);
      const to = midnight < end ? midnight : end;
      const k = dayKey(from);
      const day = days.get(k) ?? new Map<string, number>();
      day.set(s.gameId, (day.get(s.gameId) ?? 0) + (to.getTime() - from.getTime()) / 1000);
      days.set(k, day);
      from = to;
    }
  }
  return days;
}

export type Range = "days" | "weeks" | "months";
export interface Bucket { from: Date; /** Inclusive. */ to: Date; seconds: number; games: Map<string, number> }

function collect(days: Days, from: Date, to: Date): Bucket {
  const games = new Map<string, number>();
  for (let d = from; d <= to; d = addDays(d, 1)) for (const [g, s] of days.get(dayKey(d)) ?? []) games.set(g, (games.get(g) ?? 0) + s);
  return { from, to, seconds: sum(games), games };
}

/** The last 14 days, 26 seven-day weeks ending today, or 12 calendar months. Oldest first. */
export function buckets(days: Days, range: Range, now = new Date()): Bucket[] {
  const today = startOf(now);
  if (range === "days") return Array.from({ length: 14 }, (_, i) => { const d = addDays(today, i - 13); return collect(days, d, d); });
  if (range === "weeks") return Array.from({ length: 26 }, (_, i) => { const end = addDays(today, (i - 25) * 7); return collect(days, addDays(end, -6), end); });
  return Array.from({ length: 12 }, (_, i) => {
    const first = new Date(today.getFullYear(), today.getMonth() + i - 11, 1);
    return collect(days, first, new Date(first.getFullYear(), first.getMonth() + 1, 0));
  });
}

/** Most played first. */
export const ranked = (games: Map<string, number>) => [...games].map(([gameId, seconds]) => ({ gameId, seconds })).sort((a, b) => b.seconds - a.seconds);

export function merge(list: Bucket[]): Map<string, number> {
  const out = new Map<string, number>();
  for (const b of list) for (const [g, s] of b.games) out.set(g, (out.get(g) ?? 0) + s);
  return out;
}

/** Days in a row with play. Today not played yet doesn't break the current streak. */
export function streaks(days: Days, now = new Date()): { current: number; longest: number } {
  const run = (from: Date) => { let n = 0; for (let d = from; days.has(dayKey(d)); d = addDays(d, -1)) n++; return n; };
  const today = startOf(now);
  let longest = 0;
  for (const k of days.keys()) if (!days.has(dayKey(addDays(fromKey(k), 1)))) longest = Math.max(longest, run(fromKey(k)));
  return { current: run(days.has(dayKey(today)) ? today : addDays(today, -1)), longest };
}

export interface Review {
  year: number; seconds: number; daysPlayed: number; games: { gameId: string; seconds: number }[];
  /** 0 = January. */ topMonth: number; /** 0 = Sunday. */ topWeekday: number; longestStreak: number; biggestDay: { key: string; seconds: number };
}

export function review(days: Days, year: number): Review | null {
  const mine: Days = new Map([...days].filter(([k]) => k.startsWith(`${year}-`)));
  if (!mine.size) return null;
  const months = Array<number>(12).fill(0), weekdays = Array<number>(7).fill(0);
  const games = new Map<string, number>();
  let biggestDay = { key: "", seconds: 0 };
  for (const [key, day] of mine) {
    const d = fromKey(key), s = sum(day);
    months[d.getMonth()] += s;
    weekdays[d.getDay()] += s;
    if (s > biggestDay.seconds) biggestDay = { key, seconds: s };
    for (const [g, x] of day) games.set(g, (games.get(g) ?? 0) + x);
  }
  const top = (a: number[]) => a.indexOf(Math.max(...a));
  return { year, seconds: sum(games), daysPlayed: mine.size, games: ranked(games), topMonth: top(months), topWeekday: top(weekdays), longestStreak: streaks(mine, new Date(year, 11, 31)).longest, biggestDay };
}

/** Axis in hours: at most four even steps that cover `seconds`. */
export function hourTicks(seconds: number): number[] {
  const h = seconds / 3600;
  const step = [0.25, 0.5, 1, 2, 5, 10, 20, 50, 100, 200].find((s) => h / s <= 4) ?? Math.ceil(h / 4);
  return Array.from({ length: Math.max(1, Math.ceil(h / step - 1e-9)) + 1 }, (_, i) => i * step);
}

/** 0 = Sunday. Follows the system region, falling back to Monday. */
export function firstWeekday(locale = typeof navigator === "undefined" ? "en" : navigator.language): number {
  try {
    const l = new Intl.Locale(locale) as Intl.Locale & { getWeekInfo?: () => { firstDay: number }; weekInfo?: { firstDay: number } };
    return (l.getWeekInfo?.() ?? l.weekInfo)!.firstDay % 7;
  } catch { return 1; }
}
