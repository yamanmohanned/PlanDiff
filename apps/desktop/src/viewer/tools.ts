import type { Point, Rect, SimilarityTransform } from "../contracts";

/** Workspace tools on the viewer. Pure helpers so they can be unit tested. */
export type Tool = "pan" | "loupe" | "measure" | "ignore" | "align" | "layers";

export const TOOLS: { id: Tool; label: string; key: string; hint: string }[] = [
  { id: "pan", label: "Select", key: "V", hint: "Click a change to select it; drag to pan" },
  { id: "loupe", label: "Magnifier", key: "M", hint: "Move over the sheet to magnify; scroll with Shift to change the zoom" },
  { id: "measure", label: "Measure", key: "L", hint: "Drag to measure; hold Shift for horizontal or vertical" },
  { id: "ignore", label: "Ignore area", key: "I", hint: "Drag rectangles over areas to leave out, then compare again" },
  { id: "layers", label: "Layers", key: "Y", hint: "Turn PDF layers on or off, then compare again" },
  { id: "align", label: "Align", key: "A", hint: "Click a point on the original (left), then the same point on the revised (right); the magnifier helps you hit it exactly" },
];

export const MM_PER_INCH = 25.4;

/** Rectangle spanned by two points, with ordered corners. */
export function normRect(a: Point, b: Point): Rect {
  return { x0: Math.min(a.x, b.x), y0: Math.min(a.y, b.y), x1: Math.max(a.x, b.x), y1: Math.max(a.y, b.y) };
}

/** Clamp a rectangle to the sheet; null when less than `min` px remains on either side. */
export function clampRect(r: Rect, w: number, h: number, min = 2): Rect | null {
  const c = { x0: Math.max(0, r.x0), y0: Math.max(0, r.y0), x1: Math.min(w, r.x1), y1: Math.min(h, r.y1) };
  return c.x1 - c.x0 >= min && c.y1 - c.y0 >= min ? c : null;
}

/** With `constrain`, snap the end point to the horizontal or vertical through `a`. */
export function constrainEnd(a: Point, b: Point, constrain: boolean): Point {
  if (!constrain) return b;
  return Math.abs(b.x - a.x) >= Math.abs(b.y - a.y) ? { x: b.x, y: a.y } : { x: a.x, y: b.y };
}

export interface Measurement {
  px: number;
  dx: number;
  dy: number;
  /** Length on the printed sheet, when the sheet's resolution is known. */
  paperMm: number | null;
  /** Length in the real building, when a drawing scale (1:N) is set. */
  realMm: number | null;
  angleDeg: number;
}

/** Distance between two sheet points (revised raster px). */
export function measure(a: Point, b: Point, dpi: number | null, scaleDenominator: number | null): Measurement {
  const dx = b.x - a.x;
  const dy = b.y - a.y;
  const px = Math.hypot(dx, dy);
  const paperMm = dpi && dpi > 0 ? (px / dpi) * MM_PER_INCH : null;
  const realMm = paperMm !== null && scaleDenominator && scaleDenominator > 0 ? paperMm * scaleDenominator : null;
  // Screen y points down; report the angle counter-clockwise from +x, as on paper.
  const angleDeg = px === 0 ? 0 : ((Math.atan2(-dy, dx) * 180) / Math.PI + 360) % 360;
  return { px, dx, dy, paperMm, realMm, angleDeg };
}

/** Readable length: mm below 1 m, metres above. */
export function formatLength(mm: number): string {
  if (Math.abs(mm) >= 1000) return `${(mm / 1000).toFixed(mm >= 100_000 ? 1 : 3)} m`;
  return `${mm.toFixed(mm >= 100 ? 0 : 1)} mm`;
}

export function formatMeasurement(m: Measurement): string {
  const parts = [`${m.px.toFixed(1)} px`];
  if (m.paperMm !== null) parts.push(`${formatLength(m.paperMm)} on paper`);
  if (m.realMm !== null) parts.push(`${formatLength(m.realMm)} real`);
  return parts.join(" · ");
}

/** Parse a drawing scale such as "1:100", "1/50" or "200". */
export function parseScale(s: string): number | null {
  const t = s.trim().replace(/\s+/g, "");
  if (!t) return null;
  const m = /^(?:1[:/])?(\d+(?:\.\d+)?)$/.exec(t);
  if (!m) return null;
  const n = Number(m[1]);
  return Number.isFinite(n) && n > 0 && n <= 100_000 ? n : null;
}

/** Sheet rectangle shown magnified in a loupe of `radius` screen px at `zoom` x the current scale. */
export function loupeSource(center: Point, radius: number, viewScale: number, zoom: number): Rect {
  const half = radius / (viewScale * zoom);
  return { x0: center.x - half, y0: center.y - half, x1: center.x + half, y1: center.y + half };
}

export const apply = (t: SimilarityTransform, p: Point): Point => ({ x: t.a * p.x - t.b * p.y + t.tx, y: t.b * p.x + t.a * p.y + t.ty });

/**
 * Least-squares similarity transform taking `from` points to `to` points
 * (one pair: translation only). Mirrors `transform_from_control_points` in
 * the registration engine, which makes the authoritative fit.
 */
export function fitSimilarity(pairs: [Point, Point][]): SimilarityTransform | null {
  const n = pairs.length;
  if (n === 0) return null;
  const mean = (f: (p: [Point, Point]) => number) => pairs.reduce((s, p) => s + f(p), 0) / n;
  const [fx, fy, tx, ty] = [mean((p) => p[0].x), mean((p) => p[0].y), mean((p) => p[1].x), mean((p) => p[1].y)];
  if (n === 1) return { a: 1, b: 0, tx: tx - fx, ty: ty - fy };
  let sxx = 0, sab = 0, sba = 0;
  for (const [p, q] of pairs) {
    const ux = p.x - fx, uy = p.y - fy, vx = q.x - tx, vy = q.y - ty;
    sxx += ux * ux + uy * uy;
    sab += ux * vx + uy * vy;
    sba += ux * vy - uy * vx;
  }
  if (sxx < 1e-9) return null;
  const a = sab / sxx;
  const b = sba / sxx;
  return { a, b, tx: tx - (a * fx - b * fy), ty: ty - (b * fx + a * fy) };
}

export interface AlignmentPreview {
  shift: number;
  rotationDeg: number;
  scale: number;
  /** Largest distance between a picked revised point and where the fit sends its partner. */
  maxResidualPx: number;
}

/** What the picked pairs would change, measured in the aligned view. */
export function previewAlignment(pairs: [Point, Point][]): AlignmentPreview | null {
  const t = fitSimilarity(pairs);
  if (!t) return null;
  const scale = Math.hypot(t.a, t.b);
  const maxResidualPx = Math.max(0, ...pairs.map(([p, q]) => { const r = apply(t, p); return Math.hypot(r.x - q.x, r.y - q.y); }));
  const c = pairs.reduce((s, [p]) => ({ x: s.x + p.x / pairs.length, y: s.y + p.y / pairs.length }), { x: 0, y: 0 });
  const moved = apply(t, c);
  return { shift: Math.hypot(moved.x - c.x, moved.y - c.y), rotationDeg: (Math.atan2(t.b, t.a) * 180) / Math.PI, scale, maxResidualPx };
}

/** Ignore areas equal up to rounding, so the UI can tell whether anything changed. */
export function sameRegions(a: Rect[], b: Rect[]): boolean {
  const k = (r: Rect) => [r.x0, r.y0, r.x1, r.y1].map((v) => Math.round(v)).join(",");
  return a.length === b.length && a.map(k).sort().join(";") === b.map(k).sort().join(";");
}

/** Index of the region under a sheet point (last drawn wins), or -1. */
export function regionAt(regions: Rect[], p: Point, slack = 0): number {
  for (let i = regions.length - 1; i >= 0; i--) {
    const r = regions[i];
    if (p.x >= r.x0 - slack && p.x <= r.x1 + slack && p.y >= r.y0 - slack && p.y <= r.y1 + slack) return i;
  }
  return -1;
}
