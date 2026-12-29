import { describe, expect, it } from "vitest";
import type { ComparisonResult, SetMatch } from "../contracts";
import { comparedPair, matchSummary, pairsToCompare, sheetName } from "./sets";

const m: SetMatch = {
  original: [{ page_index: 0, sheet_id: "A-101", width: 842, height: 595, word_count: 9 }, { page_index: 1, sheet_id: null, width: 842, height: 595, word_count: 0 }, { page_index: 2, sheet_id: "A-103", width: 842, height: 595, word_count: 4 }],
  revised: [{ page_index: 0, sheet_id: "A-103", width: 842, height: 595, word_count: 4 }, { page_index: 1, sheet_id: "A-101", width: 842, height: 595, word_count: 9 }, { page_index: 2, sheet_id: "A-109", width: 842, height: 595, word_count: 5 }],
  pairs: [
    { original_page: 2, revised_page: 0, score: 1.1, reasons: ["same sheet number A-103"], needs_review: false },
    { original_page: 0, revised_page: 1, score: 0.5, reasons: ["weak match"], needs_review: true },
  ],
  unmatched_original: [1], unmatched_revised: [2], notes: [],
};
const cmp = (o: number, r: number, os = "aaa", rs = "bbb") =>
  ({ original: { sha256: os, page_index: o }, revised: { sha256: rs, page_index: r } }) as unknown as ComparisonResult;

describe("sheet matching helpers", () => {
  it("names sheets by number or page", () => {
    expect(sheetName(m, "original", 0)).toBe("A-101");
    expect(sheetName(m, "original", 1)).toBe("page 2");
    expect(sheetName(m, "revised", 2)).toBe("A-109");
  });
  it("finds pairs already compared, by document and page", () => {
    const list = [cmp(2, 0), cmp(0, 1, "aaa", "other")];
    expect(comparedPair(list, "aaa", "bbb", m.pairs[0])).toBe(list[0]);
    expect(comparedPair(list, "aaa", "bbb", m.pairs[1])).toBeUndefined();
    expect(pairsToCompare(m, list, "aaa", "bbb")).toEqual([m.pairs[1]]);
    expect(pairsToCompare(m, [], "aaa", "bbb")).toEqual(m.pairs);
  });
  it("summarises", () => {
    expect(matchSummary(m)).toBe("2 pairs · 1 to check · 1 removed · 1 new");
    expect(matchSummary({ ...m, pairs: [m.pairs[0]], unmatched_original: [], unmatched_revised: [] })).toBe("1 pair");
  });
});
