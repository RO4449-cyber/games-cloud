import { convertFileSrc } from "@tauri-apps/api/core";
import { useState } from "react";
import { isTauri } from "../lib/api";
import type { Game } from "../lib/types";

// Deterministic gradient so art-less games still look distinct.
export function hue(name: string) {
  let h = 0;
  for (const c of name) h = (h * 31 + c.charCodeAt(0)) % 360;
  return h;
}

/** Matte placeholder in the theme's surface colors with a faint per-game tint, so art-less games still differ without neon gradients. */
export function fallbackBackground(name: string) {
  const h = hue(name);
  return `radial-gradient(90% 60% at 15% 0%, hsl(${h} 35% 40% / .22), transparent 70%), linear-gradient(180deg, var(--color-surface-2), var(--color-surface))`;
}

/** Web URLs pass through; local files (artwork copied from Steam's cache) go through the asset protocol. */
export function artSrc(url: string | null | undefined): string | null {
  if (!url) return null;
  if (/^(https?:|data:|blob:|asset:)/.test(url)) return url;
  return isTauri ? convertFileSrc(url) : null;
}

/** An <img> that disappears (letting the fallback show) if the art fails to load. */
export function Art({ url, className, alt = "", fallback = null }: { url: string | null | undefined; className?: string; alt?: string; fallback?: React.ReactNode }) {
  const src = artSrc(url);
  const [failed, setFailed] = useState<string | null>(null);
  if (!src || failed === src) return <>{fallback}</>;
  return <img src={src} alt={alt} className={className} draggable={false} onError={() => setFailed(src)} />;
}

export function Cover({ game, className }: { game: Game; className?: string }) {
  return (
    <Art
      url={game.coverUrl}
      className={className}
      fallback={
        <div className={`flex items-end p-4 ${className ?? ""}`} style={{ background: fallbackBackground(game.name) }}>
          <span className="text-xl font-semibold leading-tight tracking-tight text-slate-200">{game.name}</span>
        </div>
      }
    />
  );
}
