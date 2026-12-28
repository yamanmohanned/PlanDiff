import { api, pickSavePath, type ReportFormat } from "../api";
import { useStore, VIEW_MODES } from "../state/store";

const STAGE_LABEL: Record<string, string> = {
  import_original: "Reading original",
  import_revised: "Reading revised",
  registration: "Aligning sheets",
  rebuilding: "Rebuilding drawings",
  comparison: "Comparing",
  done: "Finishing",
};

export function Toolbar() {
  const { original, revised, phase, stage, run, cancel, result, mode, setMode, theme, toggleTheme, changeOpacity, setChangeOpacity, project, saving, exporting } = useStore();
  const { newProject, openProject, saveProject } = useStore.getState();
  const busy = phase === "running" || saving;
  const hasWork = (project?.comparisons.length ?? 0) > 0;
  const exportAs = async (format: ReportFormat) => {
    if (!result) return;
    const base = `${result.revised.file_name.replace(/\.[^.]+$/, "")}-${format === "csv" || format === "json" ? "changes" : "report"}.${format}`;
    const path = await pickSavePath(base, format);
    if (!path) return;
    useStore.setState({ exporting: format });
    try {
      await api.exportReport(result.comparison_id, path, format);
    } catch (e) {
      useStore.setState({ error: `The report was not saved: ${String(e)}` });
    } finally {
      useStore.setState({ exporting: null });
    }
  };
  return (
    <header className="toolbar">
      <div className="brand">
        <span className="logo" aria-hidden />
        <span className="name">PlanDiff</span>
        <span className="by">VELQOR</span>
      </div>
      <div className="tb-group project-actions">
        <button className="btn ghost sm" disabled={busy} onClick={() => void newProject()} title="New project (Ctrl+N)">New</button>
        <button className="btn ghost sm" disabled={busy} onClick={() => void openProject()} title="Open project (Ctrl+O)">Open…</button>
        <button className="btn ghost sm" disabled={busy || !hasWork} onClick={() => void saveProject()} title="Save project (Ctrl+S)">{saving ? "Saving…" : "Save"}</button>
        <button className="btn ghost sm" disabled={busy || !hasWork} onClick={() => void saveProject(true)} title="Save project as (Ctrl+Shift+S)">Save as…</button>
      </div>
      <div className="tb-group">
        {phase === "running" ? (
          <>
            <span className="progress" role="status"><span className="spinner" aria-hidden />{STAGE_LABEL[stage ?? ""] ?? "Working"}…</span>
            <button className="btn" onClick={() => void cancel()}>Cancel</button>
          </>
        ) : (
          <button className="btn primary" disabled={!original || !revised} onClick={() => void run()} title="Run comparison (Ctrl+Enter)">
            Compare
          </button>
        )}
      </div>
      <nav className="modes" role="tablist" aria-label="View mode">
        {VIEW_MODES.map((m) => (
          <button key={m.id} role="tab" aria-selected={mode === m.id} disabled={!result} className={mode === m.id ? "on" : ""} onClick={() => setMode(m.id)} title={`${m.label} (${m.key})`}>
            {m.label}
          </button>
        ))}
      </nav>
      {mode === "changes" && result && (
        <label className="opacity" title="Change evidence emphasis">
          Emphasis
          <input type="range" min={0} max={1} step={0.05} value={changeOpacity} onChange={(e) => setChangeOpacity(Number(e.target.value))} />
        </label>
      )}
      <div className="tb-group right">
        <button className="btn ghost" disabled={!result} onClick={() => window.dispatchEvent(new Event("plandiff-fit"))} title="Fit page (F)">Fit</button>
        <span className="tb-label">{exporting ? "Exporting…" : "Export"}</span>
        <button className="btn ghost" disabled={!result || !!exporting} onClick={() => void exportAs("pdf")} title="PDF report with the sheet, the change list and the review history">PDF</button>
        <button className="btn ghost" disabled={!result || !!exporting} onClick={() => void exportAs("xlsx")} title="Excel workbook: summary, changes and review history">Excel</button>
        <button className="btn ghost" disabled={!result || !!exporting} onClick={() => void exportAs("csv")} title="Export the change list as CSV">CSV</button>
        <button className="btn ghost" disabled={!result || !!exporting} onClick={() => void exportAs("json")} title="Export the comparison as JSON">JSON</button>
        <button className="btn ghost icon" onClick={toggleTheme} aria-label="Toggle theme" title="Toggle light/dark theme">{theme === "dark" ? "☀" : "☾"}</button>
      </div>
    </header>
  );
}
