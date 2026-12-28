import type { ChangeRecord, ReviewStatus } from "../contracts";

/** One review event or comment, mirrored from `plandiff_report::review_history`. */
export interface HistoryEntry {
  atMs: number;
  author: string;
  /** 1-based change number in the comparison (as in the change list and reports). */
  number: number;
  changeId: string;
  kind: "status" | "comment";
  from?: ReviewStatus;
  to?: ReviewStatus;
  text?: string;
}

/** All review events and comments, oldest first; ties keep change order, status before comment. */
export function reviewHistory(changes: ChangeRecord[]): HistoryEntry[] {
  const out: (HistoryEntry & { order: number })[] = [];
  changes.forEach((c, i) => {
    for (const h of c.review_history) {
      out.push({ atMs: h.at_ms, author: h.author, number: i + 1, changeId: c.id, kind: "status", from: h.from, to: h.to, order: 0 });
    }
    for (const m of c.comments) {
      out.push({ atMs: m.created_at_ms, author: m.author, number: i + 1, changeId: c.id, kind: "comment", text: m.text, order: 1 });
    }
  });
  out.sort((a, b) => a.atMs - b.atMs || a.number - b.number || a.order - b.order);
  return out.map(({ order: _order, ...e }) => e);
}

export function reviewers(entries: HistoryEntry[]): string[] {
  return [...new Set(entries.map((e) => e.author))].sort((a, b) => a.localeCompare(b));
}

export function formatWhen(ms: number): string {
  return new Date(ms).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
}
