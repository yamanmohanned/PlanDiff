import type { ComparisonResult, ProjectInfo } from "../contracts";

/** How often unsaved changes are copied to the recovery folder. */
export const AUTOSAVE_INTERVAL_MS = 20_000;

export function isProjectFile(path: string): boolean {
  return /\.plandiff$/i.test(path.trim());
}

export function baseName(path: string): string {
  return path.split(/[\\/]/).pop() ?? path;
}

/** Window/tool-bar title: name, then a dot when there are unsaved changes. */
export function projectTitle(p: ProjectInfo | null): string {
  if (!p) return "PlanDiff";
  return `${p.name}${p.dirty && p.comparisons.length > 0 ? " •" : ""}`;
}

/** Default file name for Save As: the project name with unsafe characters replaced. */
export function suggestedFileName(name: string): string {
  const clean = name.replace(/[<>:"/\\|?*\u0000-\u001f]/g, "-").replace(/\s+/g, " ").trim().slice(0, 120);
  return `${clean || "project"}.plandiff`;
}

/** "A-101 rev A → A-101 rev B" (with page numbers when the sources have several pages). */
export function comparisonLabel(r: ComparisonResult): string {
  const side = (s: ComparisonResult["original"]) =>
    `${s.file_name.replace(/\.[^.]+$/, "")}${s.page_count > 1 ? ` p${s.page_index + 1}` : ""}`;
  return `${side(r.original)} → ${side(r.revised)}`;
}

/** Review progress: decided (anything but pending) out of total. */
export function reviewProgress(r: ComparisonResult): { decided: number; total: number } {
  const total = r.changes.length;
  return { decided: r.changes.filter((c) => c.review_status !== "pending").length, total };
}

export function formatBytes(n: number): string {
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(0)} KB`;
  return `${(n / 1024 / 1024).toFixed(1)} MB`;
}

/** Short notes on settings a reviewer changed, to tell re-runs of one pair apart. */
export function settingsTags(r: Pick<ComparisonResult, "settings">): string[] {
  const tags: string[] = [];
  if (r.settings.manual_transform) tags.push("manual alignment");
  const n = r.settings.ignore_regions.length;
  if (n > 0) tags.push(`${n} ignore area${n === 1 ? "" : "s"}`);
  return tags;
}
