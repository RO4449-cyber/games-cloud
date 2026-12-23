import { AnimatePresence, motion } from "framer-motion";
import { useEffect, useState } from "react";
import { useApp } from "../lib/store";
import { Art, hue } from "./Artwork";

/**
 * Live background: the artwork of the game in view, blurred into soft light behind the glass.
 * On a game's page that's the game; in the library it's the card being pointed at, and
 * otherwise the last one played. Elsewhere the theme's own light stays.
 */
export function Backdrop() {
  const id = useApp((s) => {
    if (s.view === "game") return s.gameId;
    if (s.view !== "library" && s.view !== "favorites" && s.view !== "recent") return null;
    if (s.glance && s.games.some((g) => g.id === s.glance)) return s.glance;
    return s.games.reduce<{ id: string; at: string } | null>((a, g) => (g.lastPlayedAt && g.lastPlayedAt > (a?.at ?? "") ? { id: g.id, at: g.lastPlayedAt } : a), null)?.id ?? null;
  });
  // Wait a moment, so sweeping the pointer across the grid doesn't flicker through every game.
  const [settled, setSettled] = useState(id);
  useEffect(() => {
    const t = setTimeout(() => setSettled(id), 180);
    return () => clearTimeout(t);
  }, [id]);
  const game = useApp((s) => s.games.find((g) => g.id === settled));

  return (
    <div aria-hidden className="live-background pointer-events-none fixed inset-0 overflow-hidden">
      <AnimatePresence>
        {game && (
          <motion.div key={game.id} className="absolute inset-0" initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }} transition={{ duration: 0.9, ease: "easeInOut" }}>
            <Art url={game.heroUrl ?? game.coverUrl} className="live-art object-cover"
              fallback={<div className="live-art" style={{ background: `hsl(${hue(game.name)} 45% 45%)` }} />} />
          </motion.div>
        )}
      </AnimatePresence>
      <div className="absolute inset-0 bg-gradient-to-b from-transparent via-transparent to-base/45" />
    </div>
  );
}
