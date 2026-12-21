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

export function fallbackBackground(name: string) {
  const h = hue(name);
  return `radial-gradient(120% 80% at 20% 10%, hsl(${h} 70% 45% / .55), transparent 60%), linear-gradient(160deg, hsl(${(h + 40) % 360} 45% 22%), #0d1018)`;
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
          <span className="text-2xl font-bold leading-tight tracking-tight text-white/90 drop-shadow">{game.name}</span>
        </div>
      }
    />
  );
}
