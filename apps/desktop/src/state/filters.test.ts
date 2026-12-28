import { describe, expect, it } from "vitest";
import type { ChangeRecord } from "../contracts";
import { EMPTY_FILTER, countBy, step, visibleChanges } from "./filters";

function rec(id: string, category: ChangeRecord["category"], review: ChangeRecord["review_status"] = "pending"): ChangeRecord {
  return {
    id, original_revision: "A", revised_revision: "B", sheet_id: "S", category, review_status: review,
    bounds_revised: { x0: 0, y0: 0, x1: 1, y1: 1 }, bounds_original: { x0: 0, y0: 0, x1: 1, y1: 1 },
    method: "raster", confidence: 0.9, uncertainty_notes: id === "c" ? ["near tolerance"] : [], origin: "machine",
    review_history: [], comments: [], measurements: { added_pixels: 1, removed_pixels: 0, mean_separation_px: 3, displacement_px: null },
    related_ids: [], created_at_ms: 0, modified_at_ms: 0,
    evidence_methods: ["raster"], text: id === "b" ? { before: "6830", after: "6630", numeric: true } : null,
  };
}

const list = [rec("a", "added"), rec("b", "removed", "confirmed"), rec("c", "moved_candidate")];

describe("change filtering", () => {
  it("keeps authoritative order and hides categories", () => {
    expect(visibleChanges(list, EMPTY_FILTER).map((c) => c.id)).toEqual(["a", "b", "c"]);
    expect(visibleChanges(list, { ...EMPTY_FILTER, hiddenCategories: ["removed"] }).map((c) => c.id)).toEqual(["a", "c"]);
  });
  it("filters by review state and free text", () => {
    expect(visibleChanges(list, { ...EMPTY_FILTER, review: "confirmed" }).map((c) => c.id)).toEqual(["b"]);
    expect(visibleChanges(list, { ...EMPTY_FILTER, search: "tolerance" }).map((c) => c.id)).toEqual(["c"]);
    expect(visibleChanges(list, { ...EMPTY_FILTER, search: "candidate" }).map((c) => c.id)).toEqual(["c"]);
    expect(visibleChanges(list, { ...EMPTY_FILTER, search: "6630" }).map((c) => c.id)).toEqual(["b"]);
  });
  it("steps with wrap-around", () => {
    expect(step(list, null, 1)).toBe("a");
    expect(step(list, "c", 1)).toBe("a");
    expect(step(list, "a", -1)).toBe("c");
    expect(step([], "a", 1)).toBeNull();
  });
  it("counts categories", () => {
    expect(countBy(list)).toEqual({ added: 1, removed: 1, moved_candidate: 1 });
  });
});
