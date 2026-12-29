import { api, pickFile } from "../api";
import { useStore, type SourceSlot } from "../state/store";
import { ProjectPanel } from "./ProjectPanel";
import { SheetMatchPanel } from "./SheetMatch";

export async function loadSource(slot: "original" | "revised", path: string) {
  const { setSource } = useStore.getState();
  try {
    const info = await api.inspect(path);
    setSource(slot, { path, info, page: 0 });
  } catch (e) {
    useStore.setState({ error: `Could not open ${path.split(/[\\/]/).pop()}: ${String(e)}`, phase: "error" });
  }
}

function Slot({ slot, label }: { slot: "original" | "revised"; label: string }) {
  const s: SourceSlot | null = useStore((st) => st[slot]);
  const setPage = useStore((st) => st.setPage);
  return (
    <div className="source">
      <div className="source-head">
        <span className={`source-dot ${slot}`} aria-hidden />
        <span className="eyebrow">{label}</span>
        <button className="btn ghost sm" onClick={async () => { const p = await pickFile(`Open ${label.toLowerCase()} drawing`); if (p) await loadSource(slot, p); }}>
          {s ? "Replace" : "Open…"}
        </button>
      </div>
      {s ? (
        <div className="source-body">
          <div className="file" title={s.info.file_name}>{s.info.file_name}</div>
          <div className="meta">
            {s.info.format.toUpperCase()} · {s.info.pages.length} page{s.info.pages.length === 1 ? "" : "s"} · {s.info.pages[s.page]?.content_kind}
          </div>
          {s.info.pages.length > 1 && (
            <label className="field-inline">
              Page
              <select value={s.page} onChange={(e) => setPage(slot, Number(e.target.value))}>
                {s.info.pages.map((p) => <option key={p.index} value={p.index}>{p.index + 1}</option>)}
              </select>
            </label>
          )}
          <div className="hash" title={`SHA-256 ${s.info.sha256}`}>SHA-256 {s.info.sha256.slice(0, 12)}…</div>
        </div>
      ) : (
        <div className="source-body muted">No file. Drop a file on the window or use Open.</div>
      )}
    </div>
  );
}

export function SourcesPanel() {
  const result = useStore((s) => s.result);
  const reg = result?.registration;
  return (
    <aside className="panel left">
      <ProjectPanel />
      <section>
        <h3>New comparison</h3>
        <Slot slot="original" label="Original" />
        <Slot slot="revised" label="Revised" />
      </section>
      <SheetMatchPanel />
      {reg && result && (
        <section>
          <h3>Alignment</h3>
          <div className={`quality ${reg.quality}`}>
            <span className="quality-mark" aria-hidden />
            {reg.quality === "reliable" ? "Reliable" : reg.quality === "questionable" ? "Questionable" : "Unreliable"}
          </div>
          <dl className="kv">
            <dt>Transform</dt><dd>{reg.kind === "manual" ? "manual points" : reg.kind}</dd>
            <dt>Scale</dt><dd>{reg.scale.toFixed(4)}</dd>
            <dt>Rotation</dt><dd>{reg.rotation_deg.toFixed(3)}°</dd>
            <dt>Inliers</dt><dd>{(reg.inlier_ratio * 100).toFixed(1)}%</dd>
            <dt>Residual</dt><dd title="Median / 90th percentile">{reg.median_residual_px.toFixed(2)} / {reg.p90_residual_px.toFixed(2)} px</dd>
            <dt>Overlap</dt><dd>{(reg.overlap_coverage * 100).toFixed(1)}%</dd>
            <dt>Resolution</dt><dd>{result.revised.dpi ? `${result.revised.dpi.toFixed(0)} DPI` : "unknown"}</dd>
            <dt>Ignore areas</dt><dd>{result.settings.ignore_regions.length || "none"}</dd>
            {(result.settings.layers?.length ?? 0) > 0 && <><dt>PDF layers</dt><dd>{result.settings.layers!.map((l) => `${l.name} ${l.visible ? "on" : "off"}`).join(", ")}</dd></>}
            <dt>Time</dt><dd>{(result.timings.total_ms / 1000).toFixed(2)} s</dd>
          </dl>
        </section>
      )}
      {result && (
        <section>
          <h3>Analyses</h3>
          <ul className="analyses">
            <li className="on">Rendered image</li>
            <li className={result.analysis?.vector ? "on" : "off"}>Vector geometry{result.analysis?.vector ? ` · ${result.analysis.revised_segments.toLocaleString()} segments` : ""}</li>
            <li className={result.analysis?.text ? "on" : "off"}>PDF text{result.analysis?.text ? ` · ${result.analysis.revised_glyphs.toLocaleString()} glyphs` : ""}</li>
          </ul>
          {result.analysis?.notes.length > 0 && <ul className="notes muted">{result.analysis.notes.map((n, i) => <li key={i}>{n}</li>)}</ul>}
          {result.warnings.length > 0 && (
            <ul className="warnings">{result.warnings.map((w, i) => <li key={i}>{w}</li>)}</ul>
          )}
        </section>
      )}
    </aside>
  );
}
