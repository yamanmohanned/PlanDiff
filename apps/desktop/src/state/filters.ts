import type { ChangeCategory, ChangeRecord, ReviewStatus } from "../contracts";
import { CATEGORY_LABEL, REVIEW_LABEL } from "../contracts";

export interface ChangeFilter {
  hiddenCategories: ChangeCategory[];
  review: ReviewStatus | "all";
  search: string;
}

export const EMPTY_FILTER: ChangeFilter = { hiddenCategories: [], review: "all", search: "" };

/** Changes shown in the list and on the canvas, in authoritative order. */
export function visibleChanges(changes: ChangeRecord[], f: ChangeFilter): ChangeRecord[] {
  const q = f.search.trim().toLowerCase();
  return changes.filter((c) => {
    if (f.hiddenCategories.includes(c.category)) return false;
    if (f.review !== "all" && c.review_status !== f.review) return false;
    if (!q) return true;
    const hay = [
      c.id, CATEGORY_LABEL[c.category], REVIEW_LABEL[c.review_status],
      ...c.uncertainty_notes, ...c.comments.map((m) => `${m.author} ${m.text}`),
      c.text?.before ?? "", c.text?.after ?? "",
    ].join(" ").toLowerCase();
    return hay.includes(q);
  });
}

/** Next/previous change id relative to `current`, wrapping around. */
export function step(list: ChangeRecord[], current: string | null, dir: 1 | -1): string | null {
  if (list.length === 0) return null;
  const i = list.findIndex((c) => c.id === current);
  if (i < 0) return dir === 1 ? list[0].id : list[list.length - 1].id;
  return list[(i + dir + list.length) % list.length].id;
}

export function countBy(changes: ChangeRecord[]): Partial<Record<ChangeCategory, number>> {
  const out: Partial<Record<ChangeCategory, number>> = {};
  for (const c of changes) out[c.category] = (out[c.category] ?? 0) + 1;
  return out;
}
