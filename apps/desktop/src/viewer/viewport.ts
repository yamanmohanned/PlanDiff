import type { Rect } from "../contracts";

/** Screen = sheet * scale + (x, y). Pure functions so they can be unit tested. */
export interface Viewport { scale: number; x: number; y: number }

export const MIN_SCALE = 0.02;
export const MAX_SCALE = 40;

export function clampScale(s: number): number {
  return Math.min(MAX_SCALE, Math.max(MIN_SCALE, s));
}

export function toScreen(v: Viewport, p: { x: number; y: number }) {
  return { x: p.x * v.scale + v.x, y: p.y * v.scale + v.y };
}

export function toSheet(v: Viewport, p: { x: number; y: number }) {
  return { x: (p.x - v.x) / v.scale, y: (p.y - v.y) / v.scale };
}

/** Zoom by `factor` keeping the sheet point under `anchor` (screen px) fixed. */
export function zoomAt(v: Viewport, anchor: { x: number; y: number }, factor: number): Viewport {
  const scale = clampScale(v.scale * factor);
  const k = scale / v.scale;
  return { scale, x: anchor.x - (anchor.x - v.x) * k, y: anchor.y - (anchor.y - v.y) * k };
}

/** Fit `rect` (sheet px) into a `w x h` screen area with `pad` screen px margin. */
export function fitRect(rect: Rect, w: number, h: number, pad = 24, maxScale = 8): Viewport {
  const rw = Math.max(1, rect.x1 - rect.x0);
  const rh = Math.max(1, rect.y1 - rect.y0);
  const scale = clampScale(Math.min((w - 2 * pad) / rw, (h - 2 * pad) / rh, maxScale));
  return { scale, x: w / 2 - ((rect.x0 + rect.x1) / 2) * scale, y: h / 2 - ((rect.y0 + rect.y1) / 2) * scale };
}

/** Interpolate viewports in log-scale space for smooth, purposeful navigation. */
export function lerpViewport(a: Viewport, b: Viewport, t: number): Viewport {
  const e = t < 0.5 ? 2 * t * t : 1 - Math.pow(-2 * t + 2, 2) / 2;
  const scale = Math.exp(Math.log(a.scale) + (Math.log(b.scale) - Math.log(a.scale)) * e);
  return { scale, x: a.x + (b.x - a.x) * e, y: a.y + (b.y - a.y) * e };
}

/** Topmost change rect (sheet px) under a sheet point, with screen-space slack. */
export function hitTest<T extends { bounds_revised: Rect }>(items: T[], p: { x: number; y: number }, slackSheet: number): T | null {
  let best: T | null = null;
  let bestArea = Infinity;
  for (const it of items) {
    const r = it.bounds_revised;
    if (p.x >= r.x0 - slackSheet && p.x <= r.x1 + slackSheet && p.y >= r.y0 - slackSheet && p.y <= r.y1 + slackSheet) {
      const area = (r.x1 - r.x0) * (r.y1 - r.y0);
      if (area < bestArea) { best = it; bestArea = area; }
    }
  }
  return best;
}
