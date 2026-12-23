export interface Box { x: number; y: number; w: number; h: number }
export interface Size { w: number; h: number }

const GAP = 14;
const EDGE = 16;
const clamp = (v: number, lo: number, hi: number) => Math.max(lo, Math.min(v, Math.max(lo, hi)));

/** The highlighted area: the element plus padding, clipped to the visible window below the banner. */
export function holeFor(r: Box, vp: Size, top: number, pad = 8): Box | null {
  const x1 = Math.max(4, r.x - pad), y1 = Math.max(top + 4, r.y - pad);
  const x2 = Math.min(vp.w - 4, r.x + r.w + pad), y2 = Math.min(vp.h - 4, r.y + r.h + pad);
  return x2 - x1 > 8 && y2 - y1 > 8 ? { x: x1, y: y1, w: x2 - x1, h: y2 - y1 } : null;
}

/** Put the card beside the hole where it fits without covering it: right, left, below, above. */
export function placeCard(hole: Box | null, card: Size, vp: Size, top: number): { x: number; y: number } {
  const minY = top + EDGE, maxY = vp.h - card.h - EDGE, maxX = vp.w - card.w - EDGE;
  if (!hole) return { x: (vp.w - card.w) / 2, y: Math.max(minY, (vp.h - card.h + top) / 2) };
  const midX = clamp(hole.x + hole.w / 2 - card.w / 2, EDGE, maxX);
  const midY = clamp(hole.y + hole.h / 2 - card.h / 2, minY, maxY);
  if (hole.x + hole.w + GAP <= maxX) return { x: hole.x + hole.w + GAP, y: midY };
  if (hole.x - GAP - card.w >= EDGE) return { x: hole.x - GAP - card.w, y: midY };
  if (hole.y + hole.h + GAP <= maxY) return { x: midX, y: hole.y + hole.h + GAP };
  if (hole.y - GAP - card.h >= minY) return { x: midX, y: hole.y - GAP - card.h };
  // Nowhere clear: bottom left, since the app's action buttons sit on the right.
  return { x: EDGE, y: Math.max(minY, maxY) };
}
