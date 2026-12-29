import { useStore } from "../state/store";
import { comparedPair, matchSummary, pairsToCompare, sheetName } from "../state/sets";

/** Pairs the sheets of two multi-page sets and compares them pair by pair. */
export function SheetMatchPanel() {
  const { original, revised, setMatch, matching, batch, phase, project, result } = useStore();
  const { matchSheets, cancelMatching, comparePair, compareAll, stopBatch, selectComparison } = useStore.getState();
  if (!original || !revised) return null;
  const multi = original.info.pages.length > 1 || revised.info.pages.length > 1;
  if (!multi) return null;
  const busy = phase === "running" || !!matching || !!batch;
  const comparisons = project?.comparisons ?? [];
  const todo = setMatch ? pairsToCompare(setMatch, comparisons, original.info.sha256, revised.info.sha256) : [];

  return (
    <section className="sheet-match" aria-label="Sheet matching">
      <h3>Drawing sets</h3>
      {!setMatch && !matching && (
        <>
          <p className="muted small">
            {original.info.pages.length} original and {revised.info.pages.length} revised sheets. Match them to pair each sheet with its revision, even if the order changed.
          </p>
          <button className="btn sm" disabled={busy} onClick={() => void matchSheets()}>Match sheets</button>
        </>
      )}
      {matching && (
        <div className="progress-row">
          <span className="progress"><span className="spinner" aria-hidden />Reading {matching.set} sheets {Math.min(matching.done + 1, matching.total)} of {matching.total}…</span>
          <button className="btn ghost sm" onClick={() => void cancelMatching()}>Cancel</button>
        </div>
      )}
      {setMatch && (
        <>
          <div className="match-head">
            <span className="small">{matchSummary(setMatch)}</span>
            {batch ? (
              <button className="btn ghost sm" onClick={stopBatch}>Stop ({batch.done} of {batch.total})</button>
            ) : (
              <button className="btn primary sm" disabled={busy || todo.length === 0} onClick={() => void compareAll()} title="Compare every matched pair not compared yet">
                {todo.length === 0 ? "All compared" : `Compare ${todo.length}`}
              </button>
            )}
          </div>
          <ul className="pairs-list">
            {setMatch.pairs.map((p) => {
              const done = comparedPair(comparisons, original.info.sha256, revised.info.sha256, p);
              const on = !!done && done.comparison_id === result?.comparison_id;
              return (
                <li key={`${p.original_page}-${p.revised_page}`} className={on ? "on" : ""}>
                  <div className="pair-main" title={p.reasons.join("\n")}>
                    <span className="pair-names">
                      {sheetName(setMatch, "original", p.original_page)} <span className="muted">p{p.original_page + 1}</span>
                      {" → "}
                      {sheetName(setMatch, "revised", p.revised_page)} <span className="muted">p{p.revised_page + 1}</span>
                    </span>
                    {p.needs_review && <span className="badge warn" title={p.reasons.join("\n")}>check</span>}
                  </div>
                  <div className="pair-why muted small">{p.reasons[0]}{p.needs_review && p.reasons.length > 1 ? `; ${p.reasons[p.reasons.length - 1]}` : ""}</div>
                  {done ? (
                    <button className="btn ghost sm" disabled={busy || on} onClick={() => void selectComparison(done.comparison_id)}>{on ? "Showing" : "Show"}</button>
                  ) : (
                    <button className="btn ghost sm" disabled={busy} onClick={() => void comparePair(p.original_page, p.revised_page)}>Compare</button>
                  )}
                </li>
              );
            })}
          </ul>
          {setMatch.unmatched_original.length > 0 && (
            <p className="small"><span className="source-dot original" aria-hidden /> Not in the revised set: {setMatch.unmatched_original.map((p) => sheetName(setMatch, "original", p)).join(", ")}</p>
          )}
          {setMatch.unmatched_revised.length > 0 && (
            <p className="small"><span className="source-dot revised" aria-hidden /> New in the revised set: {setMatch.unmatched_revised.map((p) => sheetName(setMatch, "revised", p)).join(", ")}</p>
          )}
          {setMatch.notes.map((n) => <p key={n} className="muted small">{n}</p>)}
          <button className="btn ghost sm" disabled={busy} onClick={() => void matchSheets()}>Match again</button>
        </>
      )}
    </section>
  );
}
