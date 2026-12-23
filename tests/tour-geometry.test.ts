import { expect, it } from "vitest";
import { holeFor, placeCard, type Box } from "../src/tour/geometry";

const card = { w: 348, h: 260 };
const overlaps = (a: Box, b: Box) => a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;

it("keeps the card on screen, and off the highlight whenever there is room", () => {
  for (const vp of [{ w: 960, h: 600 }, { w: 1280, h: 800 }, { w: 1920, h: 1080 }])
    for (let x = 0; x < vp.w; x += 97)
      for (let y = 36; y < vp.h; y += 61)
        for (const [w, h] of [[180, 40], [200, 300], [620, 90]]) {
          const hole = holeFor({ x, y, w, h }, vp, 36);
          const p = { ...placeCard(hole, card, vp, 36), ...card };
          expect(p.x).toBeGreaterThanOrEqual(0);
          expect(p.y).toBeGreaterThanOrEqual(36);
          expect(p.x + p.w).toBeLessThanOrEqual(vp.w);
          expect(p.y + p.h).toBeLessThanOrEqual(vp.h);
          if (hole && (hole.x + hole.w + 14 + card.w + 16 <= vp.w || hole.x >= card.w + 30)) expect(overlaps(p, hole)).toBe(false);
        }
});

it("has no hole for something scrolled out of view", () => {
  expect(holeFor({ x: 10, y: 2000, w: 100, h: 100 }, { w: 1280, h: 800 }, 36)).toBeNull();
});
