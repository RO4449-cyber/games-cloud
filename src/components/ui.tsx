import clsx from "clsx";
import { motion } from "framer-motion";
import { useId, type ButtonHTMLAttributes, type InputHTMLAttributes, type ReactNode } from "react";

type Variant = "primary" | "secondary" | "ghost" | "danger";

export function Button({
  variant = "secondary", size = "md", className, children, ...rest
}: ButtonHTMLAttributes<HTMLButtonElement> & { variant?: Variant; size?: "sm" | "md" | "lg" }) {
  return (
    <button
      className={clsx(
        "inline-flex items-center justify-center gap-2 rounded-xl font-medium transition-all duration-150 active:scale-[0.97] disabled:pointer-events-none disabled:opacity-40",
        size === "sm" && "h-8 px-3 text-xs",
        size === "md" && "h-10 px-4 text-sm",
        size === "lg" && "h-12 px-6 text-[15px]",
        variant === "primary" && "bg-gradient-to-r from-accent-400 to-accent2-500 text-slate-950 shadow-lg shadow-accent2-500/20 hover:brightness-110",
        variant === "secondary" && "bg-white/[0.06] text-slate-100 ring-1 ring-white/10 hover:bg-white/[0.1]",
        variant === "ghost" && "text-muted hover:bg-white/[0.06] hover:text-slate-100",
        variant === "danger" && "bg-rose-500/15 text-rose-300 ring-1 ring-rose-500/30 hover:bg-rose-500/25",
        className,
      )}
      {...rest}
    >
      {children}
    </button>
  );
}

export function Toggle({ checked, onChange, disabled, label }: { checked: boolean; onChange: (v: boolean) => void; disabled?: boolean; label?: string }) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className={clsx(
        "relative h-6 w-11 shrink-0 rounded-full transition-colors duration-200 disabled:opacity-40",
        checked ? "bg-gradient-to-r from-accent-400 to-accent2-500" : "bg-white/10",
      )}
    >
      <motion.span
        layout
        transition={{ type: "spring", stiffness: 600, damping: 35 }}
        className={clsx("absolute top-0.5 size-5 rounded-full bg-white shadow", checked ? "right-0.5" : "left-0.5")}
      />
    </button>
  );
}

export function Input({ className, ...rest }: InputHTMLAttributes<HTMLInputElement>) {
  return (
    <input
      className={clsx(
        "h-10 rounded-xl bg-black/30 px-3 text-sm text-slate-100 ring-1 ring-white/10 placeholder:text-slate-500 transition focus:outline-none focus:ring-2 focus:ring-accent-400/60",
        // Full width unless the caller sets its own width (clsx doesn't resolve Tailwind conflicts).
        /(^|\s)w-/.test(className ?? "") ? "shrink-0" : "w-full",
        className,
      )}
      {...rest}
    />
  );
}

export function Row({ title, desc, children, icon }: { title: string; desc?: ReactNode; children?: ReactNode; icon?: ReactNode }) {
  return (
    // Controls wrap under the text when the row is too narrow, instead of squeezing it.
    <div className="flex flex-wrap items-center gap-x-4 gap-y-3 px-5 py-4">
      <div className="flex min-w-[min(100%,15rem)] flex-1 basis-60 items-center gap-4">
        {icon && <div className="grid size-9 shrink-0 place-items-center rounded-xl bg-white/[0.05] text-muted">{icon}</div>}
        <div className="min-w-0 flex-1">
          <div className="text-sm font-medium text-slate-100">{title}</div>
          {desc && <div className="mt-0.5 text-xs leading-relaxed text-muted">{desc}</div>}
        </div>
      </div>
      {children && <div className="ml-auto flex max-w-full shrink-0 items-center">{children}</div>}
    </div>
  );
}

export function Card({ children, className }: { children: ReactNode; className?: string }) {
  return <div className={clsx("divide-y divide-white/[0.05] overflow-hidden rounded-2xl bg-surface ring-1 ring-line", className)}>{children}</div>;
}

export function Pill({ children, tone = "neutral" }: { children: ReactNode; tone?: "neutral" | "good" | "warn" | "bad" | "info" }) {
  return (
    <span
      className={clsx(
        "inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-medium ring-1",
        tone === "neutral" && "bg-white/5 text-slate-300 ring-white/10",
        tone === "good" && "bg-emerald-400/10 text-emerald-300 ring-emerald-400/25",
        tone === "warn" && "bg-amber-400/10 text-amber-300 ring-amber-400/25",
        tone === "bad" && "bg-rose-400/10 text-rose-300 ring-rose-400/25",
        tone === "info" && "bg-accent-400/10 text-accent-300 ring-accent-400/25",
      )}
    >
      {children}
    </span>
  );
}

export function Segmented<T extends string>({ value, options, onChange }: { value: T; options: { value: T; label: string }[]; onChange: (v: T) => void }) {
  // Unique per instance: a shared layoutId would make sibling controls steal each other's highlight.
  const id = useId();
  return (
    <div className="inline-flex rounded-xl bg-black/30 p-1 ring-1 ring-white/10">
      {options.map((o) => (
        <button
          key={o.value}
          type="button"
          aria-pressed={value === o.value}
          onClick={() => onChange(o.value)}
          className={clsx("relative rounded-lg px-3 py-1.5 text-xs font-medium transition-colors", value === o.value ? "text-slate-950" : "text-muted hover:text-slate-100")}
        >
          {value === o.value && (
            <motion.span layoutId={`seg-${id}`} className="absolute inset-0 rounded-lg bg-gradient-to-r from-accent-300 to-accent2-400" transition={{ type: "spring", stiffness: 500, damping: 38 }} />
          )}
          <span className="relative">{o.label}</span>
        </button>
      ))}
    </div>
  );
}
