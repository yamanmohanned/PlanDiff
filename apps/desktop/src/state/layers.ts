/** PDF layer choices: pure helpers so they can be unit tested. */

export interface PdfLayer { name: string; visible_by_default: boolean }
export interface LayerChoice { name: string; visible: boolean }
export interface ComparisonLayers { original: PdfLayer[]; revised: PdfLayer[]; chosen: LayerChoice[] }

export interface LayerRow {
  name: string;
  /** Default visibility in each file, or null when the file lacks the layer. */
  original: boolean | null;
  revised: boolean | null;
  /** Visibility wanted; null when no choice is made and the two files' defaults differ. */
  visible: boolean | null;
}

/** One row per layer name, in the revised file's order, then layers only in the original. */
/** `draft` holds the reviewer's unsent edits: true/false, or null for "the file's own default". */
export function layerRows(info: ComparisonLayers, draft: Record<string, boolean | null> = {}): LayerRow[] {
  const chosen = new Map(info.chosen.map((c) => [c.name, c.visible]));
  const a = new Map(info.original.map((l) => [l.name, l.visible_by_default]));
  const b = new Map(info.revised.map((l) => [l.name, l.visible_by_default]));
  const names: string[] = [];
  for (const l of [...info.revised, ...info.original]) if (!names.includes(l.name)) names.push(l.name);
  return names.map((name) => {
    const original = a.has(name) ? a.get(name)! : null;
    const revised = b.has(name) ? b.get(name)! : null;
    const fileDefault = original !== null && revised !== null && original !== revised ? null : (revised ?? original ?? true);
    const visible = name in draft ? (draft[name] ?? fileDefault) : (chosen.get(name) ?? fileDefault);
    return { name, original, revised, visible };
  });
}

/** The choices to send: only layers whose wanted state differs from a file's default, sorted by name. */
export function choicesFor(rows: LayerRow[]): LayerChoice[] {
  return rows
    .filter((r): r is LayerRow & { visible: boolean } => r.visible !== null)
    .filter((r) => (r.original !== null && r.original !== r.visible) || (r.revised !== null && r.revised !== r.visible))
    .map((r) => ({ name: r.name, visible: r.visible }))
    .sort((x, y) => (x.name < y.name ? -1 : x.name > y.name ? 1 : 0));
}

export function sameChoices(a: LayerChoice[], b: LayerChoice[]): boolean {
  const key = (l: LayerChoice[]) => JSON.stringify([...l].sort((x, y) => (x.name < y.name ? -1 : 1)).map((c) => [c.name, c.visible]));
  return key(a) === key(b);
}

/** Rows whose name matches a filter (case-insensitive). */
export function filterRows(rows: LayerRow[], query: string): LayerRow[] {
  const q = query.trim().toLowerCase();
  return q ? rows.filter((r) => r.name.toLowerCase().includes(q)) : rows;
}
