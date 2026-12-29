import type { ComparisonResult, SetMatch, SheetPair } from "../contracts";

/** Sheet number of a page, or "page N". */
export function sheetName(m: SetMatch, set: "original" | "revised", page: number): string {
  const id = m[set].find((s) => s.page_index === page)?.sheet_id;
  return id ?? `page ${page + 1}`;
}

/** The comparison of this pair already in the project, if any. */
export function comparedPair(
  comparisons: ComparisonResult[], originalSha: string, revisedSha: string, pair: Pick<SheetPair, "original_page" | "revised_page">,
): ComparisonResult | undefined {
  return comparisons.find((c) =>
    c.original.sha256 === originalSha && c.revised.sha256 === revisedSha &&
    c.original.page_index === pair.original_page && c.revised.page_index === pair.revised_page);
}

/** Pairs not compared yet, in revised-set order. */
export function pairsToCompare(m: SetMatch, comparisons: ComparisonResult[], originalSha: string, revisedSha: string): SheetPair[] {
  return m.pairs.filter((p) => !comparedPair(comparisons, originalSha, revisedSha, p));
}

/** One-line summary of a match. */
export function matchSummary(m: SetMatch): string {
  const parts = [`${m.pairs.length} pair${m.pairs.length === 1 ? "" : "s"}`];
  const review = m.pairs.filter((p) => p.needs_review).length;
  if (review) parts.push(`${review} to check`);
  if (m.unmatched_original.length) parts.push(`${m.unmatched_original.length} removed`);
  if (m.unmatched_revised.length) parts.push(`${m.unmatched_revised.length} new`);
  return parts.join(" · ");
}
