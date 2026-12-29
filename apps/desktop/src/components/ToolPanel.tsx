import type { Point } from "../contracts";
import { useStore } from "../state/store";
import { formatMeasurement, measure, parseScale, previewAlignment, sameRegions, TOOLS } from "../viewer/tools";

/** Workspace tools floating over the drawing. */
export function ToolPanel() {
  const { result, tool, setTool, phase, loupeZoom, setLoupeZoom, measureLine, drawingScale, setDrawingScale, ignoreDraft, setIgnoreDraft, alignPairs, setAlignPairs, rerun } = useStore();
  if (!result) return null;
  const busy = phase === "running";
  const active = TOOLS.find((t) => t.id === tool)!;
  const scale = parseScale(drawingScale);
  const dpi = result.revised.dpi;
  const current = result.settings.ignore_regions;
  const complete = alignPairs.filter((p): p is { a: Point; b: Point } => !!p.a && !!p.b).map((p) => [p.a, p.b] as [Point, Point]);
  const waiting = alignPairs.some((p) => !p.a || !p.b);
  const preview = previewAlignment(complete);
  const manual = result.registration.kind === "manual";

  return (
    <div className="tool-panel" role="toolbar" aria-label="Workspace tools">
      <div className="tool-row">
        {TOOLS.map((t) => (
          <button key={t.id} className={tool === t.id ? "on" : ""} aria-pressed={tool === t.id} onClick={() => setTool(t.id)} title={`${t.label} (${t.key})`}>
            {t.label}
          </button>
        ))}
      </div>
      {tool !== "pan" && <p className="tool-hint">{active.hint}</p>}

      {tool === "loupe" && (
        <div className="tool-body">
          <label>Zoom
            <select value={loupeZoom} onChange={(e) => setLoupeZoom(Number(e.target.value))}>
              {[2, 4, 8, 16].map((z) => <option key={z} value={z}>{z}×</option>)}
              {![2, 4, 8, 16].includes(loupeZoom) && <option value={loupeZoom}>{loupeZoom.toFixed(1)}×</option>}
            </select>
          </label>
        </div>
      )}

      {tool === "measure" && (
        <div className="tool-body">
          <div className="readout mono" data-testid="measure-readout">
            {measureLine ? formatMeasurement(measure(measureLine.a, measureLine.b, dpi, scale)) : "Drag on the drawing to measure"}
          </div>
          <label>Drawing scale 1:
            <input value={drawingScale} placeholder="100" inputMode="decimal" onChange={(e) => setDrawingScale(e.target.value)} aria-invalid={drawingScale.trim() !== "" && scale === null} />
          </label>
          {dpi ? <p className="tool-note">Sheet resolution {dpi} dpi. Paper lengths are exact for PDFs and for images that record their resolution; check one known dimension before relying on real lengths.</p>
               : <p className="tool-note">This image does not record its resolution, so lengths are in pixels only.</p>}
        </div>
      )}

      {tool === "ignore" && (
        <div className="tool-body">
          <div className="readout">{ignoreDraft.length === 0 ? "No ignore areas" : `${ignoreDraft.length} ignore area${ignoreDraft.length === 1 ? "" : "s"}`}{sameRegions(ignoreDraft, current) ? "" : " (not applied yet)"}</div>
          <div className="tool-actions">
            <button className="btn sm" disabled={busy || ignoreDraft.length === 0} onClick={() => setIgnoreDraft([])}>Clear</button>
            <button className="btn sm" disabled={busy || sameRegions(ignoreDraft, current)} onClick={() => setIgnoreDraft(current)}>Undo edits</button>
            <button className="btn primary sm" disabled={busy || sameRegions(ignoreDraft, current)} onClick={() => void rerun({ ignoreRegions: ignoreDraft })}>Compare again</button>
          </div>
          <p className="tool-note">Changes inside these areas are left out of the drawing comparison, the PDF line comparison and the text comparison. Reviewed comparisons are kept; the new result is added beside them.</p>
        </div>
      )}

      {tool === "align" && (
        <div className="tool-body">
          <div className="readout">Alignment now: {manual ? "manual points" : "automatic"}</div>
          {alignPairs.length === 0 ? (
            <p className="tool-note">Click a sharp corner or grid crossing on the original, then the same spot on the revised. Two pairs far apart fix shift, rotation and scale; one pair fixes shift only.</p>
          ) : (
            <ol className="pairs">
              {alignPairs.map((p, i) => (
                <li key={i}>{p.a ? "original ✓" : "original …"} · {p.b ? "revised ✓" : "revised …"}</li>
              ))}
            </ol>
          )}
          {preview && (
            <div className="readout mono" data-testid="align-preview">
              shift {preview.shift.toFixed(1)} px · rotate {preview.rotationDeg.toFixed(2)}° · scale {preview.scale.toFixed(4)}
              {complete.length > 2 ? ` · largest miss ${preview.maxResidualPx.toFixed(1)} px` : ""}
            </div>
          )}
          <div className="tool-actions">
            <button className="btn sm" disabled={busy || alignPairs.length === 0} onClick={() => setAlignPairs(undoPoint(alignPairs))}>Undo point</button>
            <button className="btn sm" disabled={busy || alignPairs.length === 0} onClick={() => setAlignPairs([])}>Clear</button>
            <button className="btn primary sm" disabled={busy || complete.length === 0 || waiting || !preview} onClick={() => void rerun({ controlPoints: complete })}>Compare with these points</button>
          </div>
          {manual && <button className="btn ghost sm" disabled={busy} onClick={() => void rerun({ controlPoints: [] })}>Return to automatic alignment</button>}
        </div>
      )}
    </div>
  );
}

/** Remove the most recently picked point. */
export function undoPoint(pairs: { a: Point | null; b: Point | null }[]) {
  const out = pairs.map((p) => ({ ...p }));
  const last = out[out.length - 1];
  if (!last) return out;
  if (last.a && last.b) {
    // Remove whichever was picked last is unknown; drop the revised point first.
    last.b = null;
  } else {
    out.pop();
  }
  return out;
}
