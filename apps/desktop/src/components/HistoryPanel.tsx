import { useMemo, useState } from "react";
import { REVIEW_LABEL } from "../contracts";
import { formatWhen, reviewers, reviewHistory } from "../state/history";
import { useStore } from "../state/store";

/** Review decisions and comments of the open comparison, newest first. */
export function HistoryPanel() {
  const result = useStore((s) => s.result);
  const select = useStore((s) => s.select);
  const selectedId = useStore((s) => s.selectedId);
  const [who, setWho] = useState("all");
  const entries = useMemo(() => reviewHistory(result?.changes ?? []), [result]);
  if (!result) return null;
  const names = reviewers(entries);
  const shown = entries.filter((e) => who === "all" || e.author === who).reverse();
  return (
    <section className="history-panel">
      <div className="filters">
        <select value={who} onChange={(e) => setWho(e.target.value)} aria-label="Reviewer">
          <option value="all">All reviewers</option>
          {names.map((n) => <option key={n} value={n}>{n}</option>)}
        </select>
      </div>
      <ol className="list" aria-label="Review history">
        {shown.map((e, i) => (
          <li key={`${e.changeId}-${e.atMs}-${i}`} className={e.changeId === selectedId ? "sel" : ""} onClick={() => select(e.changeId)}>
            <span className="row-main">
              <span className="row-title">
                {e.kind === "status" ? `${REVIEW_LABEL[e.from!]} → ${REVIEW_LABEL[e.to!]}` : "Comment"}
                <span className="muted"> · change {e.number}</span>
              </span>
              {e.kind === "comment" && <span className="row-sub comment-text" dir="auto">{e.text}</span>}
              <span className="row-sub">{e.author} · {formatWhen(e.atMs)}</span>
            </span>
          </li>
        ))}
        {shown.length === 0 && <li className="none">No review decisions or comments yet.</li>}
      </ol>
    </section>
  );
}
