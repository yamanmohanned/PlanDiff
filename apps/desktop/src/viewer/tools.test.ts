import { describe, expect, it } from "vitest";
import { apply, clampRect, constrainEnd, fitSimilarity, formatLength, formatMeasurement, loupeSource, measure, normRect, parseScale, previewAlignment, regionAt, sameRegions } from "./tools";

describe("measuring", () => {
  it("converts pixels to paper and real lengths", () => {
    // 300 px at 150 dpi = 2 in = 50.8 mm on paper; at 1:100 that is 5.08 m.
    const m = measure({ x: 10, y: 10 }, { x: 190, y: 250 }, 150, 100);
    expect(m.px).toBeCloseTo(300, 9);
    expect(m.paperMm).toBeCloseTo(50.8, 9);
    expect(m.realMm).toBeCloseTo(5080, 6);
    expect(formatMeasurement(m)).toBe("300.0 px · 50.8 mm on paper · 5.080 m real");
  });
  it("reports pixels only when the resolution is unknown", () => {
    const m = measure({ x: 0, y: 0 }, { x: 3, y: 4 }, null, 100);
    expect(m).toMatchObject({ px: 5, paperMm: null, realMm: null });
    expect(formatMeasurement(m)).toBe("5.0 px");
  });
  it("gives the angle as on paper (counter-clockwise, y up)", () => {
    expect(measure({ x: 0, y: 0 }, { x: 10, y: 0 }, null, null).angleDeg).toBeCloseTo(0);
    expect(measure({ x: 0, y: 0 }, { x: 0, y: -10 }, null, null).angleDeg).toBeCloseTo(90);
    expect(measure({ x: 0, y: 0 }, { x: -10, y: 0 }, null, null).angleDeg).toBeCloseTo(180);
  });
  it("constrains to horizontal or vertical with Shift", () => {
    expect(constrainEnd({ x: 0, y: 0 }, { x: 10, y: 3 }, true)).toEqual({ x: 10, y: 0 });
    expect(constrainEnd({ x: 0, y: 0 }, { x: 2, y: -9 }, true)).toEqual({ x: 0, y: -9 });
    expect(constrainEnd({ x: 0, y: 0 }, { x: 2, y: -9 }, false)).toEqual({ x: 2, y: -9 });
  });
  it("parses drawing scales", () => {
    expect(parseScale("1:100")).toBe(100);
    expect(parseScale(" 1 / 50 ")).toBe(50);
    expect(parseScale("200")).toBe(200);
    expect(parseScale("1:2.5")).toBe(2.5);
    for (const bad of ["", "abc", "1:0", "-5", "2:100", "1:1000000"]) expect(parseScale(bad)).toBeNull();
  });
  it("formats lengths", () => {
    expect(formatLength(12.34)).toBe("12.3 mm");
    expect(formatLength(250)).toBe("250 mm");
    expect(formatLength(1234)).toBe("1.234 m");
  });
});

describe("rectangles", () => {
  it("orders corners and clamps to the sheet", () => {
    expect(normRect({ x: 50, y: 5 }, { x: 10, y: 40 })).toEqual({ x0: 10, y0: 5, x1: 50, y1: 40 });
    expect(clampRect({ x0: -20, y0: 10, x1: 30, y1: 500 }, 100, 200)).toEqual({ x0: 0, y0: 10, x1: 30, y1: 200 });
    expect(clampRect({ x0: 150, y0: 10, x1: 180, y1: 50 }, 100, 200)).toBeNull();
    expect(clampRect({ x0: 10, y0: 10, x1: 11, y1: 50 }, 100, 200)).toBeNull();
  });
  it("finds the topmost region and compares region lists", () => {
    const rs = [{ x0: 0, y0: 0, x1: 100, y1: 100 }, { x0: 40, y0: 40, x1: 60, y1: 60 }];
    expect(regionAt(rs, { x: 50, y: 50 })).toBe(1);
    expect(regionAt(rs, { x: 10, y: 10 })).toBe(0);
    expect(regionAt(rs, { x: 101, y: 50 })).toBe(-1);
    expect(regionAt(rs, { x: 101, y: 50 }, 2)).toBe(0);
    expect(sameRegions(rs, [rs[1], { x0: 0.2, y0: 0, x1: 100, y1: 99.8 }])).toBe(true);
    expect(sameRegions(rs, [rs[1]])).toBe(false);
  });
  it("sizes the loupe source", () => {
    expect(loupeSource({ x: 100, y: 50 }, 80, 0.5, 4)).toEqual({ x0: 60, y0: 10, x1: 140, y1: 90 });
  });
});

describe("alignment fit", () => {
  const truth = { a: 1.02 * Math.cos(0.03), b: 1.02 * Math.sin(0.03), tx: 14, ty: -9 };
  const from = [{ x: 100, y: 80 }, { x: 1400, y: 900 }, { x: 300, y: 1100 }];
  it("recovers a similarity transform from two or more pairs", () => {
    for (const n of [2, 3]) {
      const t = fitSimilarity(from.slice(0, n).map((p) => [p, apply(truth, p)]))!;
      for (const k of ["a", "b", "tx", "ty"] as const) expect(t[k]).toBeCloseTo(truth[k], 6);
    }
  });
  it("uses one pair as a translation and rejects coincident points", () => {
    expect(fitSimilarity([[{ x: 5, y: 5 }, { x: 8, y: 1 }]])).toEqual({ a: 1, b: 0, tx: 3, ty: -4 });
    expect(fitSimilarity([[{ x: 5, y: 5 }, { x: 8, y: 1 }], [{ x: 5, y: 5 }, { x: 9, y: 1 }]])).toBeNull();
    expect(fitSimilarity([])).toBeNull();
  });
  it("previews the correction and the residual", () => {
    const p = previewAlignment([[{ x: 0, y: 0 }, { x: 3, y: 4 }], [{ x: 100, y: 0 }, { x: 103, y: 4 }]])!;
    expect(p.shift).toBeCloseTo(5);
    expect(p.rotationDeg).toBeCloseTo(0);
    expect(p.scale).toBeCloseTo(1);
    expect(p.maxResidualPx).toBeCloseTo(0);
    const q = previewAlignment([[{ x: 0, y: 0 }, { x: 0, y: 0 }], [{ x: 100, y: 0 }, { x: 100, y: 0 }], [{ x: 0, y: 100 }, { x: 6, y: 100 }]])!;
    expect(q.maxResidualPx).toBeGreaterThan(2);
  });
});

import { undoPoint } from "../components/ToolPanel";
describe("align point undo", () => {
  it("removes the revised point of a complete pair, then the pair", () => {
    const p = { x: 1, y: 2 };
    expect(undoPoint([{ a: p, b: p }])).toEqual([{ a: p, b: null }]);
    expect(undoPoint([{ a: p, b: null }])).toEqual([]);
    expect(undoPoint([])).toEqual([]);
  });
});
