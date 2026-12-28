import { describe, expect, it } from "vitest";
import { fitRect, hitTest, lerpViewport, toScreen, toSheet, zoomAt } from "./viewport";

describe("viewport math", () => {
  it("round-trips sheet and screen coordinates", () => {
    const v = { scale: 2.5, x: 30, y: -12 };
    const p = { x: 123.4, y: 56.7 };
    const q = toSheet(v, toScreen(v, p));
    expect(q.x).toBeCloseTo(p.x, 9);
    expect(q.y).toBeCloseTo(p.y, 9);
  });

  it("keeps the anchor fixed while zooming", () => {
    const v = { scale: 1, x: 10, y: 20 };
    const anchor = { x: 300, y: 200 };
    const before = toSheet(v, anchor);
    const after = toSheet(zoomAt(v, anchor, 1.7), anchor);
    expect(after.x).toBeCloseTo(before.x, 9);
    expect(after.y).toBeCloseTo(before.y, 9);
  });

  it("fits a change rectangle in the centre", () => {
    const v = fitRect({ x0: 100, y0: 100, x1: 200, y1: 150 }, 800, 600, 20, 100);
    const c = toScreen(v, { x: 150, y: 125 });
    expect(c.x).toBeCloseTo(400, 6);
    expect(c.y).toBeCloseTo(300, 6);
  });

  it("interpolates endpoints exactly", () => {
    const a = { scale: 1, x: 0, y: 0 };
    const b = { scale: 4, x: 100, y: -50 };
    expect(lerpViewport(a, b, 0)).toEqual(a);
    const end = lerpViewport(a, b, 1);
    expect(end.scale).toBeCloseTo(4, 9);
    expect(end.x).toBeCloseTo(100, 9);
  });

  it("hit-tests the smallest enclosing change", () => {
    const items = [
      { id: "big", bounds_revised: { x0: 0, y0: 0, x1: 100, y1: 100 } },
      { id: "small", bounds_revised: { x0: 40, y0: 40, x1: 60, y1: 60 } },
    ];
    expect(hitTest(items, { x: 50, y: 50 }, 0)?.id).toBe("small");
    expect(hitTest(items, { x: 10, y: 10 }, 0)?.id).toBe("big");
    expect(hitTest(items, { x: 200, y: 10 }, 0)).toBeNull();
  });
});
