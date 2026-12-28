import { useState } from "react";
import { useStore } from "../state/store";

function when(ms: number): string {
  return new Date(ms).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
}

/** Unsaved-changes question, recovery offer and notes from opening a project. */
export function Dialogs() {
  const prompt = useStore((s) => s.unsavedPrompt);
  const recovery = useStore((s) => s.recovery);
  const notes = useStore((s) => s.notes);
  const { answerUnsaved, restoreRecovery, discardRecovery, dismissNotes } = useStore.getState();
  const [armed, setArmed] = useState<string | null>(null);
  return (
    <>
      {prompt && (
        <div className="modal-backdrop">
          <div className="modal" role="alertdialog" aria-modal="true" aria-labelledby="unsaved-title">
            <h2 id="unsaved-title">Save changes to this project?</h2>
            <p>Your review decisions are not saved yet. Save them before you {prompt.action}?</p>
            <div className="modal-actions">
              <button className="btn" onClick={() => answerUnsaved("cancel")}>Cancel</button>
              <button className="btn" onClick={() => answerUnsaved("discard")}>Don't save</button>
              <button className="btn primary" autoFocus onClick={() => answerUnsaved("save")}>Save</button>
            </div>
          </div>
        </div>
      )}
      {!prompt && recovery.length > 0 && (
        <div className="modal-backdrop">
          <div className="modal" role="dialog" aria-modal="true" aria-labelledby="recover-title">
            <h2 id="recover-title">Recover unsaved work?</h2>
            <p>PlanDiff closed before these changes were saved. Recovered work opens as an unsaved project.</p>
            <ul className="recovery-list">
              {recovery.map((r) => (
                <li key={r.projectId}>
                  <div>
                    <div className="file">{r.name}</div>
                    <div className="meta">
                      {r.comparisons} comparison{r.comparisons === 1 ? "" : "s"} · autosaved {when(r.autosavedAtMs)}
                    </div>
                  </div>
                  <div className="modal-actions">
                    <button
                      className={`btn${armed === r.projectId ? " danger" : ""}`}
                      onBlur={() => setArmed(null)}
                      onClick={() => { if (armed !== r.projectId) return setArmed(r.projectId); void discardRecovery(r.projectId); }}
                    >{armed === r.projectId ? "Discard for good?" : "Discard"}</button>
                    <button className="btn primary" onClick={() => void restoreRecovery(r.projectId)}>Recover</button>
                  </div>
                </li>
              ))}
            </ul>
            <div className="modal-actions">
              <button className="btn ghost" onClick={() => useStore.setState({ recovery: [] })} title="Ask again next time PlanDiff starts">Not now</button>
            </div>
          </div>
        </div>
      )}
      {notes.length > 0 && (
        <div className="notes-banner" role="status">
          <ul>{notes.map((n, i) => <li key={i}>{n}</li>)}</ul>
          <button className="btn ghost sm" onClick={dismissNotes} aria-label="Dismiss">Dismiss</button>
        </div>
      )}
    </>
  );
}
