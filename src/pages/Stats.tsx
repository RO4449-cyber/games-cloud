import clsx from "clsx";
import { ChartColumn, Flame, Gamepad2, Loader2 } from "lucide-react";
import { useEffect, useMemo, useState, type ReactNode } from "react";
import { Art } from "../components/Artwork";
import { Card, Segmented } from "../components/ui";
import { api } from "../lib/api";
import { fmtDate } from "../lib/format";
import { addDays, buckets, byDay, dayKey, firstWeekday, hourTicks, merge, ranked, review, streaks, sum, type Bucket, type Days, type Range } from "../lib/stats";
import { formatDuration, useApp } from "../lib/store";
import type { Game, PlaySpan } from "../lib/types";

const MONTHS = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const WEEKDAYS = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const dur = (s: number) => formatDuration(Math.round(s));
const RANGES: { value: Range; label: string; title: string }[] = [
  { value: "days", label: "2 weeks", title: "Last 14 days" }, { value: "weeks", label: "6 months", title: "Last 26 weeks" }, { value: "months", label: "Year", title: "Last 12 months" },
];

const short = (d: Date) => fmtDate(d).replace(/ \d{4}$/, "");
const span = (b: Bucket, r: Range) => (r === "days" ? short(b.from) : r === "months" ? `${MONTHS[b.from.getMonth()]} ${b.from.getFullYear()}` : `${short(b.from)} – ${short(b.to)}`);

export function Stats() {
  const games = useApp((s) => s.games);
  const running = useApp((s) => s.running);
  const toast = useApp((s) => s.toast);
  const [spans, setSpans] = useState<PlaySpan[] | null>(null);
  const [range, setRange] = useState<Range>("days");
  const [year, setYear] = useState(new Date().getFullYear());
  // Reload when a session ends or a game is removed.
  useEffect(() => { api.playHistory().then(setSpans).catch((e) => { setSpans([]); toast(String(e), "error"); }); }, [games.length, running, toast]);

  const days = useMemo(() => byDay(spans ?? []), [spans]);
  const list = useMemo(() => buckets(days, range), [days, range]);
  const names = useMemo(() => new Map(games.map((g) => [g.id, g])), [games]);
  const years = useMemo(() => [...new Set([...days.keys()].map((k) => Number(k.slice(0, 4))))].sort((a, b) => b - a), [days]);
  const shownYear = years.includes(year) ? year : years[0];

  return (
    <div className="flex h-full flex-col">
      <header data-tauri-drag-region className="px-8 pb-6 pt-10">
        <h1 className="text-2xl font-semibold tracking-tight">Play Stats</h1>
        <p className="mt-0.5 text-[13px] text-faint">From sessions Games Cloud tracked on this device</p>
      </header>
      <div className="flex-1 overflow-y-auto px-8 pb-10 pt-1">
        {!spans ? <div className="grid place-items-center py-24"><Loader2 className="animate-spin text-muted" /></div>
          : days.size === 0 ? <Empty />
          : (
            <div className="mx-auto max-w-5xl space-y-6">
              <Tiles days={days} />
              <Card className="!divide-y-0 p-5">
                <div className="mb-5 flex flex-wrap items-center gap-3">
                  <div className="mr-auto">
                    <h2 className="text-sm font-medium">{RANGES.find((r) => r.value === range)!.title}</h2>
                    <p className="text-xs text-muted">{dur(list.reduce((a, b) => a + b.seconds, 0))} played</p>
                  </div>
                  <Segmented value={range} onChange={setRange} options={RANGES} />
                </div>
                <Bars list={list} range={range} names={names} />
              </Card>
              <TopGames games={ranked(merge(list)).slice(0, 5)} names={names} />
              {shownYear && <YearReview days={days} year={shownYear} years={years} onYear={setYear} names={names} />}
            </div>
          )}
      </div>
    </div>
  );
}

function Empty() {
  return (
    <div className="mx-auto mt-24 flex max-w-sm flex-col items-center text-center">
      <div className="glaze mb-5 grid size-14 place-items-center rounded-xl bg-white/[0.06] ring-1 ring-line"><ChartColumn size={24} className="text-muted" /></div>
      <p className="text-sm leading-relaxed text-muted">Play something from your library and your hours, streaks and year in review will build up here.</p>
    </div>
  );
}

function Tile({ label, value, sub, icon }: { label: string; value: string; sub: string; icon?: ReactNode }) {
  return (
    <div className="pane rounded-xl px-5 py-4 ring-1 ring-line">
      <div className="text-xs text-muted">{label}</div>
      <div className="mt-1 flex items-center gap-2 text-xl font-semibold tracking-tight">{icon}{value}</div>
      <div className="mt-0.5 text-xs text-faint">{sub}</div>
    </div>
  );
}

function Tiles({ days }: { days: Days }) {
  const weeks = buckets(days, "weeks");
  const [last, week] = [weeks[24].seconds, weeks[25].seconds];
  const st = streaks(days);
  const total = [...days.values()].reduce((a, d) => a + sum(d), 0);
  const diff = week - last;
  const d = (n: number) => `${n} day${n === 1 ? "" : "s"}`;
  return (
    <div className="grid grid-cols-2 gap-4 lg:grid-cols-4">
      <Tile label="Last 7 days" value={dur(week)} sub={Math.abs(diff) < 60 ? "Same as the week before" : `${dur(Math.abs(diff))} ${diff > 0 ? "more" : "less"} than the week before`} />
      <Tile label="Current streak" value={d(st.current)} sub={`Longest: ${d(st.longest)}`} icon={st.current > 1 ? <Flame size={18} className="text-amber-300" /> : undefined} />
      <Tile label="Per day played" value={dur(total / days.size)} sub={`Over ${d(days.size)}`} />
      <Tile label="All tracked play" value={dur(total)} sub={`Since ${fmtDate([...days.keys()].sort()[0])}`} />
    </div>
  );
}

function Bars({ list, range, names }: { list: Bucket[]; range: Range; names: Map<string, Game> }) {
  const [hover, setHover] = useState<number | null>(null);
  const ticks = hourTicks(Math.max(...list.map((b) => b.seconds)));
  const top = ticks[ticks.length - 1] * 3600;
  const every = range === "weeks" ? 4 : range === "days" ? 2 : 1;
  const tip = hover === null ? null : list[hover];
  return (
    <div className="flex gap-3">
      <div aria-hidden className="relative h-48 w-8 shrink-0 text-right text-[11px] tabular-nums text-faint">
        {ticks.map((t) => <span key={t} className="absolute right-0 translate-y-1/2" style={{ bottom: `${(t * 3600 / top) * 100}%` }}>{t}h</span>)}
      </div>
      <div className="min-w-0 flex-1">
        <div className="relative h-48" onMouseLeave={() => setHover(null)}>
          {ticks.map((t) => <div key={t} aria-hidden className="absolute inset-x-0 h-px bg-line" style={{ bottom: `${(t * 3600 / top) * 100}%` }} />)}
          <div className="absolute inset-0 flex" aria-hidden>
            {list.map((b, i) => (
              <div key={i} onMouseEnter={() => setHover(i)} className="flex h-full min-w-0 flex-1 items-end justify-center px-px">
                <div className={clsx("w-full max-w-6 rounded-t bg-accent-500 transition-opacity", hover !== null && hover !== i && "opacity-50")}
                  style={{ height: b.seconds ? `max(2px, ${(b.seconds / top) * 100}%)` : 0 }} />
              </div>
            ))}
          </div>
          {tip && (
            <div className="glass pointer-events-none absolute top-0 z-10 w-48 rounded-lg px-3 py-2 text-xs"
              style={hover! < list.length / 2 ? { left: `calc(${((hover! + 1) / list.length) * 100}% + 4px)` } : { right: `calc(${(1 - hover! / list.length) * 100}% + 4px)` }}>
              <div className="text-muted">{span(tip, range)}</div>
              <div className="mt-0.5 text-sm font-medium">{tip.seconds ? dur(tip.seconds) : "Nothing played"}</div>
              {ranked(tip.games).slice(0, 3).map((g) => (
                <div key={g.gameId} className="mt-1 flex gap-2 text-slate-300"><span className="min-w-0 flex-1 truncate">{names.get(g.gameId)?.name}</span><span className="tabular-nums">{dur(g.seconds)}</span></div>
              ))}
            </div>
          )}
        </div>
        <div aria-hidden className="mt-2 flex text-[11px] text-faint">
          {list.map((b, i) => (
            // Counted from the right, so today always has its label.
            <div key={i} className="flex min-w-0 flex-1 justify-center"><span className="whitespace-nowrap">{(list.length - 1 - i) % every === 0 ? (range === "months" ? MONTHS[b.from.getMonth()].slice(0, 3) : short(b.to)) : ""}</span></div>
          ))}
        </div>
        <table className="sr-only"><caption>Time played</caption><tbody>{list.map((b, i) => <tr key={i}><th scope="row">{span(b, range)}</th><td>{dur(b.seconds)}</td></tr>)}</tbody></table>
      </div>
    </div>
  );
}

function TopGames({ games, names }: { games: { gameId: string; seconds: number }[]; names: Map<string, Game> }) {
  const openGame = useApp((s) => s.openGame);
  if (!games.length) return null;
  return (
    <section>
      <h2 className="mb-3 px-1 text-sm font-medium">Most played in this period</h2>
      <Card>
        {games.map((g) => {
          const game = names.get(g.gameId);
          return (
            <button key={g.gameId} onClick={() => game && openGame(game.id)} className="flex w-full items-center gap-4 px-5 py-3 text-left transition hover:bg-white/[0.03]">
              <span className="grid h-12 w-9 shrink-0 place-items-center overflow-hidden rounded-md bg-white/[0.06] text-faint"><Art url={game?.coverUrl} className="size-full object-cover" fallback={<Gamepad2 size={15} />} /></span>
              <span className="min-w-0 flex-1">
                <span className="flex items-baseline gap-3 text-[13px]"><span className="min-w-0 flex-1 truncate font-medium">{game?.name}</span><span className="tabular-nums text-muted">{dur(g.seconds)}</span></span>
                <span className="mt-2 block h-1.5 rounded-full bg-white/[0.06]"><span className="block h-full rounded-full bg-accent-500" style={{ width: `max(6px, ${(g.seconds / games[0].seconds) * 100}%)` }} /></span>
              </span>
            </button>
          );
        })}
      </Card>
    </section>
  );
}

function YearReview({ days, year, years, onYear, names }: { days: Days; year: number; years: number[]; onYear: (y: number) => void; names: Map<string, Game> }) {
  const r = useMemo(() => review(days, year), [days, year]);
  if (!r) return null;
  const top = names.get(r.games[0].gameId);
  const now = new Date().getFullYear() === year;
  const facts: [string, string][] = [
    ["Days played", String(r.daysPlayed)], ["Games played", String(r.games.length)], ["Biggest month", MONTHS[r.topMonth]],
    ["Favourite day", `${WEEKDAYS[r.topWeekday]}s`], ["Longest streak", `${r.longestStreak} day${r.longestStreak === 1 ? "" : "s"}`], ["Biggest day", `${dur(r.biggestDay.seconds)} · ${short(new Date(`${r.biggestDay.key}T12:00`))}`],
  ];
  return (
    <section aria-label={`${year} in review`}>
      <div className="mb-3 flex items-center px-1">
        <h2 className="flex-1 text-sm font-medium">{year} {now ? "so far" : "in review"}</h2>
        {years.length > 1 && <Segmented value={String(year)} onChange={(v) => onYear(Number(v))} options={years.slice(0, 4).map((y) => ({ value: String(y), label: String(y) }))} />}
      </div>
      <Card>
        <div className="relative overflow-hidden px-6 py-6">
          <Art url={top?.heroUrl ?? top?.coverUrl} className="absolute inset-0 size-full object-cover opacity-45" />
          <div className="absolute inset-0 bg-gradient-to-r from-base/90 via-base/60 to-transparent" />
          <div className="relative">
            <div className="text-4xl font-semibold tracking-tight">{dur(r.seconds)}</div>
            <p className="mt-1 text-sm text-slate-300">{top ? <>Mostly <span className="font-medium text-fg">{top.name}</span>, for {dur(r.games[0].seconds)}</> : "played"}</p>
          </div>
        </div>
        <dl className="grid grid-cols-2 gap-x-6 gap-y-4 px-6 py-5 sm:grid-cols-3">
          {facts.map(([k, v]) => <div key={k}><dt className="text-xs text-muted">{k}</dt><dd className="mt-0.5 text-sm font-medium">{v}</dd></div>)}
        </dl>
        <Calendar days={days} year={year} />
      </Card>
    </section>
  );
}

// One hue, more opaque = longer. Fixed steps, so a colour means the same in every year.
const LEVELS = [[1, 30], [1800, 50], [3600, 74], [10800, 100]] as const;
const shade = (s: number) => { const l = LEVELS.filter(([min]) => s >= min).pop(); return l ? `color-mix(in oklab, var(--color-accent-400) ${l[1]}%, var(--color-surface-2))` : "rgb(255 255 255 / 0.05)"; };

function Calendar({ days, year }: { days: Days; year: number }) {
  const [tip, setTip] = useState<string | null>(null);
  const first = firstWeekday();
  const jan1 = new Date(year, 0, 1);
  const pad = (jan1.getDay() - first + 7) % 7;
  const all: Date[] = [];
  for (let d = jan1; d.getFullYear() === year; d = addDays(d, 1)) all.push(d);
  return (
    <div className="px-6 py-5">
      <div role="img" aria-label={`Calendar of ${year}: played on ${[...days.keys()].filter((k) => k.startsWith(`${year}-`)).length} days`} onMouseLeave={() => setTip(null)}
        className="grid grid-flow-col grid-rows-7 gap-[3px]" style={{ gridAutoColumns: "minmax(0,1fr)" }}>
        {Array.from({ length: pad }, (_, i) => <span key={`p${i}`} />)}
        {all.map((d) => {
          const s = sum(days.get(dayKey(d)));
          return <span key={+d} onMouseEnter={() => setTip(`${fmtDate(d)}: ${s ? dur(s) : "nothing played"}`)} className="aspect-square rounded-[3px]" style={{ background: shade(s) }} />;
        })}
      </div>
      <div className="mt-3 flex items-center gap-2 text-[11px] text-muted">
        <span className="mr-auto tabular-nums">{tip ?? "Each square is a day"}</span>
        <span>Less</span>{[0, ...LEVELS.map((l) => l[0])].map((s) => <span key={s} className="size-2.5 rounded-[3px]" style={{ background: shade(s) }} />)}<span>3h+</span>
      </div>
    </div>
  );
}
