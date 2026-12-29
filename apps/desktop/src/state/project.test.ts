import { describe, expect, it } from "vitest";
import type { ComparisonResult, ProjectInfo } from "../contracts";
import { comparisonLabel, formatBytes, isProjectFile, projectTitle, reviewProgress, suggestedFileName } from "./project";

const src = (file_name: string, page_index = 0, page_count = 1) => ({
  file_name, sha256: "x", format: "pdf", page_index, page_count, width_px: 1, height_px: 1, dpi: 150, content_kind: "vector",
});

function result(statuses: ComparisonResult["changes"][number]["review_status"][]): ComparisonResult {
  return {
    original: src("A-101 rev A.pdf"), revised: src("A-101 rev B.pdf", 2, 5),
    changes: statuses.map((review_status, i) => ({ id: String(i), review_status })),
  } as unknown as ComparisonResult;
}

const info = (over: Partial<ProjectInfo>): ProjectInfo => ({
  projectId: "prj-1", name: "Tower A", path: null, dirty: false,
  report: { author: "", include_dismissed: true, default_format: "csv" }, comparisons: [], evidenceReady: [], embeddedBytes: 0, ...over,
});

describe("project helpers", () => {
  it("recognises project files by extension only", () => {
    expect(isProjectFile("C:\\work\\Tower.PlanDiff")).toBe(true);
    expect(isProjectFile("/home/a/tower.plandiff ")).toBe(true);
    expect(isProjectFile("/home/a/tower.plandiff.bak")).toBe(false);
    expect(isProjectFile("/home/a/plan.pdf")).toBe(false);
  });
  it("marks unsaved work in the title only when there is work", () => {
    expect(projectTitle(null)).toBe("PlanDiff");
    expect(projectTitle(info({ dirty: true }))).toBe("Tower A");
    expect(projectTitle(info({ dirty: true, comparisons: [result([])] }))).toBe("Tower A •");
    expect(projectTitle(info({ dirty: false, comparisons: [result([])] }))).toBe("Tower A");
  });
  it("suggests safe file names", () => {
    expect(suggestedFileName("Tower A: L3/L4 <rev>")).toBe("Tower A- L3-L4 -rev-.plandiff");
    expect(suggestedFileName("   ")).toBe("project.plandiff");
  });
  it("labels comparisons and counts review progress", () => {
    const r = result(["pending", "confirmed", "dismissed", "pending"]);
    expect(comparisonLabel(r)).toBe("A-101 rev A → A-101 rev B p3");
    expect(reviewProgress(r)).toEqual({ decided: 2, total: 4 });
  });
  it("formats sizes", () => {
    expect(formatBytes(512)).toBe("512 B");
    expect(formatBytes(2048)).toBe("2 KB");
    expect(formatBytes(5 * 1024 * 1024)).toBe("5.0 MB");
  });
});

import { settingsTags } from "./project";
describe("settings tags", () => {
  it("names manual alignment and ignore areas", () => {
    const base = { manual_transform: null, ignore_regions: [] } as unknown as ComparisonResult["settings"];
    expect(settingsTags({ settings: base })).toEqual([]);
    const r = { x0: 0, y0: 0, x1: 5, y1: 5 };
    expect(settingsTags({ settings: { ...base, ignore_regions: [r] } })).toEqual(["1 ignore area"]);
    expect(settingsTags({ settings: { ...base, ignore_regions: [r, r], manual_transform: { a: 1, b: 0, tx: 0, ty: 0 } } })).toEqual(["manual alignment", "2 ignore areas"]);
  });
});
