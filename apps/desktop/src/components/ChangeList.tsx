import { useMemo } from "react";
import { CATEGORY_GLYPH, CATEGORY_LABEL, REVIEW_LABEL, type ChangeCategory, type ReviewStatus } from "../contracts";
import { countBy, visibleChanges } from "../state/filters";
import { useStore } from "../state/store";
import { CATEGORY_COLOR } from "../viewer/Viewer";

export function ChangeList() {
  const { result, filter, setFilter, selectedId, select } = useStore();
  const list = useMemo(() => (result ? visibleChanges(result.changes, filter) : []), [result, filter]);
  const counts = useMemo(() => countBy(result?.changes ?? []), [result]);
  if (!result) return null;
  const cats = Object.keys(counts) as ChangeCategory[];
  const toggle = (c: ChangeCategory) =>
    setFilter({ hiddenCategories: filter.hiddenCategories.includes(c) ? filter.hiddenCategories.filter((x) => x !== c) : [...filter.hiddenCategories, c] });
  return (
    <section className="changes">
      <div className="changes-head">
        <h3>Changes <span className="count">{list.length}/{result.changes.length}</span></h3>
      </div>
      {!result.authoritative && (
        <div className="banner danger" role="alert">Alignment is unreliable. These detections are not authoritative.</div>
      )}
      <div className="chips" role="group" aria-label="Category filter">
        {cats.map((c) => (
          <button key={c} className={`chip ${filter.hiddenCategories.includes(c) ? "off" : ""}`} onClick={() => toggle(c)} aria-pressed={!filter.hiddenCategories.includes(c)}>
            <span className="glyph" style={{ background: CATEGORY_COLOR[c] }}>{CATEGORY_GLYPH[c]}</span>
            {CATEGORY_LABEL[c]} <span className="n">{counts[c]}</span>
          </button>
        ))}
      </div>
      <div className="filters">
        <input className="search" dir="auto" placeholder="Search" value={filter.search} onChange={(e) => setFilter({ search: e.target.value })} aria-label="Search changes" />
        <select value={filter.review} onChange={(e) => setFilter({ review: e.target.value as ReviewStatus | "all" })} aria-label="Review state">
          <option value="all">All states</option>
          {(Object.keys(REVIEW_LABEL) as ReviewStatus[]).map((s) => <option key={s} value={s}>{REVIEW_LABEL[s]}</option>)}
        </select>
      </div>
      <ol className="list" role="listbox" aria-label="Detected changes">
        {list.map((c, i) => (
          <li
            key={c.id}
            role="option"
            aria-selected={c.id === selectedId}
            className={c.id === selectedId ? "sel" : ""}
            onClick={() => select(c.id)}
          >
            <span className="glyph" style={{ background: CATEGORY_COLOR[c.category] }}>{CATEGORY_GLYPH[c.category]}</span>
            <span className="row-main">
              <span className="row-title">{i + 1}. {CATEGORY_LABEL[c.category]}</span>
              <span className="row-sub">
                {c.text ? `${c.text.before ?? "∅"} → ${c.text.after ?? "∅"}` : `${Math.round(c.bounds_revised.x0)}, ${Math.round(c.bounds_revised.y0)} · ${c.measurements.added_pixels + c.measurements.removed_pixels} px`}
                {c.uncertainty_notes.length > 0 && " · review note"}
              </span>
            </span>
            <span className={`status ${c.review_status}`}>{REVIEW_LABEL[c.review_status]}</span>
          </li>
        ))}
        {list.length === 0 && <li className="none">{result.changes.length === 0 ? "No changes detected above the comparison tolerance." : "No changes match the filters."}</li>}
      </ol>
    </section>
  );
}
