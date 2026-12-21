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

export function Cover({ game, className }: { game: Game; className?: string }) {
  return game.coverUrl ? (
    <img src={game.coverUrl} alt="" className={className} draggable={false} />
  ) : (
    <div className={`flex items-end p-4 ${className ?? ""}`} style={{ background: fallbackBackground(game.name) }}>
      <span className="text-2xl font-bold leading-tight tracking-tight text-white/90 drop-shadow">{game.name}</span>
    </div>
  );
}
