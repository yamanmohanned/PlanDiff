import { formatWhen } from "../state/history";
import { useState } from "react";
import { CATEGORY_LABEL, REVIEW_LABEL, type ReviewStatus } from "../contracts";
import { useStore } from "../state/store";

const METHOD_LABEL: Record<string, string> = { raster: "Rendered image", vector: "Vector geometry", text: "PDF text", manual: "Reviewer" };

const ACTIONS: { status: ReviewStatus; key: string }[] = [
  { status: "confirmed", key: "C" },
  { status: "dismissed", key: "D" },
  { status: "requires_clarification", key: "Q" },
  { status: "resolved", key: "R" },
];

export function Inspector() {
  const { result, selectedId, review, reviewer, setReviewer } = useStore();
  const [comment, setComment] = useState("");
  const c = result?.changes.find((x) => x.id === selectedId);
  if (!result) return null;
  if (!c) return <section className="inspector muted">Select a change to inspect and review it.</section>;
  const m = c.measurements;
  return (
    <section className="inspector">
      <div className="insp-head">
        <h3>{CATEGORY_LABEL[c.category]}</h3>
        <span className="origin">{c.origin === "machine" ? "Machine detection" : "Reviewer"}</span>
      </div>
      <dl className="kv">
        <dt>ID</dt><dd className="mono">{c.id}</dd>
        <dt>Location</dt><dd>{Math.round(c.bounds_revised.x0)}, {Math.round(c.bounds_revised.y0)} → {Math.round(c.bounds_revised.x1)}, {Math.round(c.bounds_revised.y1)} px</dd>
        <dt>Size</dt><dd>+{m.added_pixels} / −{m.removed_pixels} px · separation {m.mean_separation_px.toFixed(1)} px</dd>
        {m.displacement_px && <><dt>Displacement</dt><dd>{m.displacement_px.x.toFixed(1)}, {m.displacement_px.y.toFixed(1)} px</dd></>}
        <dt>Confidence</dt><dd title="Heuristic score from alignment quality and evidence size. Not a professional approval.">{(c.confidence * 100).toFixed(0)}% (heuristic)</dd>
        <dt>Evidence</dt><dd>{(c.evidence_methods?.length ? c.evidence_methods : [c.method]).map((m) => METHOD_LABEL[m] ?? m).join(" + ")}</dd>
      </dl>
      {c.text && (
        <div className="textchange">
          <div className="tc-row"><span className="tc-label">Before</span><span className="mono tc-before">{c.text.before ?? "(none)"}</span></div>
          <div className="tc-row"><span className="tc-label">After</span><span className="mono tc-after">{c.text.after ?? "(none)"}</span></div>
        </div>
      )}
      {c.uncertainty_notes.length > 0 && <ul className="notes">{c.uncertainty_notes.map((n, i) => <li key={i}>{n}</li>)}</ul>}
      <div className="review">
        <div className="eyebrow">Review · {REVIEW_LABEL[c.review_status]}</div>
        <div className="actions">
          {ACTIONS.map((a) => (
            <button key={a.status} className={`btn sm ${c.review_status === a.status ? "on" : ""}`} onClick={() => review(c.id, a.status)} title={`Shortcut: ${a.key}`}>
              {REVIEW_LABEL[a.status]}
            </button>
          ))}
        </div>
        <label className="field">
          Reviewer
          <input dir="auto" value={reviewer} placeholder="Your name or initials" onChange={(e) => setReviewer(e.target.value)} />
        </label>
        <textarea dir="auto" placeholder="Add a comment" value={comment} onChange={(e) => setComment(e.target.value)} rows={2} />
        <button className="btn sm primary" disabled={!comment.trim()} onClick={async () => { await review(c.id, undefined, comment); setComment(""); }}>Add comment</button>
        {(c.comments.length > 0 || c.review_history.length > 0) && (
          <ul className="history">
            {c.comments.map((m, i) => <li key={`c${i}`} dir="auto"><b>{m.author}</b> <bdi>{m.text}</bdi></li>)}
            {c.review_history.map((h, i) => <li key={`h${i}`} className="muted">{h.author}: {REVIEW_LABEL[h.from]} → {REVIEW_LABEL[h.to]} · {formatWhen(h.at_ms)}</li>)}
          </ul>
        )}
      </div>
    </section>
  );
}
