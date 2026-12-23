// Dates and numbers. The UI is English, so format them in English too: following the system
// locale put e.g. Hebrew month names inside left-to-right text, which scrambled the order.
// The 12/24-hour preference still comes from the system.

const hour12 = new Intl.DateTimeFormat(undefined, { hour: "numeric" }).resolvedOptions().hour12;
const make = (o: Intl.DateTimeFormatOptions) => {
  const f = new Intl.DateTimeFormat("en-GB", { ...o, ...(o.hour ? { hour12 } : {}) });
  return (d: string | Date) => f.format(new Date(d));
};

const date = { day: "numeric", month: "short", year: "numeric" } as const;
const time = { hour: "2-digit", minute: "2-digit" } as const;

export const fmtDate = make(date);
export const fmtTime = make(time);
export const fmtDateTime = make({ ...date, ...time });
export const fmtFull = make({ ...date, ...time, second: "2-digit" });
export const fmtDay = make({ weekday: "long", month: "long", day: "numeric" });
export const fmtCount = (n: number) => n.toLocaleString("en");
