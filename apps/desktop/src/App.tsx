import { useEffect, useMemo, useState } from "react";
import { api, isTauri } from "./api";
import { ChangeList } from "./components/ChangeList";
import { Inspector } from "./components/Inspector";
import { SourcesPanel, loadSource } from "./components/Sources";
import { Toolbar } from "./components/Toolbar";
import { step, visibleChanges } from "./state/filters";
import { useStore, VIEW_MODES } from "./state/store";
import { Viewer, type ViewerStatus } from "./viewer/Viewer";

export function App() {
  const theme = useStore((s) => s.theme);
  const error = useStore((s) => s.error);
  const result = useStore((s) => s.result);
  const [status, setStatus] = useState<ViewerStatus>({ zoom: 1, cursor: null });

  useEffect(() => { document.documentElement.dataset.theme = theme; }, [theme]);

  // Progress events and file drops from the native shell.
  useEffect(() => {
    if (!isTauri()) return;
    const unsub: (() => void)[] = [];
    void (async () => {
      const files = await api.startupFiles();
      if (files.length >= 1) await loadSource("original", files[0]);
      if (files.length >= 2) {
        await loadSource("revised", files[1]);
        await useStore.getState().run();
      }
      const { listen } = await import("@tauri-apps/api/event");
      unsub.push(await listen<{ jobId: string; stage: string }>("comparison-progress", (e) => useStore.getState().setStage(e.payload.jobId, e.payload.stage)));
      const { getCurrentWebview } = await import("@tauri-apps/api/webview");
      unsub.push(await getCurrentWebview().onDragDropEvent(async (e) => {
        if (e.payload.type !== "drop") return;
        const paths = e.payload.paths;
        const s = useStore.getState();
        if (paths.length >= 2) {
          await loadSource("original", paths[0]);
          await loadSource("revised", paths[1]);
        } else if (paths.length === 1) {
          await loadSource(!s.original || (s.original && s.revised) ? (s.original && !s.revised ? "revised" : "original") : "revised", paths[0]);
        }
      }));
    })();
    return () => unsub.forEach((f) => f());
  }, []);

  // Keyboard navigation and review shortcuts.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const t = e.target as HTMLElement;
      if (t && (t.tagName === "INPUT" || t.tagName === "TEXTAREA" || t.tagName === "SELECT")) return;
      const s = useStore.getState();
      if (e.ctrlKey && e.key === "Enter") return void s.run();
      if (!s.result) return;
      const list = visibleChanges(s.result.changes, s.filter);
      const k = e.key.toLowerCase();
      const mode = VIEW_MODES.find((m) => m.key === e.key);
      if (mode) return s.setMode(mode.id);
      if (k === "j" || k === "n" || e.key === "ArrowDown") { e.preventDefault(); s.select(step(list, s.selectedId, 1)); }
      else if (k === "k" || k === "p" || e.key === "ArrowUp") { e.preventDefault(); s.select(step(list, s.selectedId, -1)); }
      else if (k === "f") window.dispatchEvent(new Event("plandiff-fit"));
      else if (s.selectedId && k === "c") void s.review(s.selectedId, "confirmed");
      else if (s.selectedId && k === "d") void s.review(s.selectedId, "dismissed");
      else if (s.selectedId && k === "q") void s.review(s.selectedId, "requires_clarification");
      else if (s.selectedId && k === "r") void s.review(s.selectedId, "resolved");
      else if (e.key === "Escape") s.select(null, false);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const summary = useMemo(() => {
    if (!result) return null;
    const pending = result.changes.filter((c) => c.review_status === "pending").length;
    return `${result.changes.length} changes · ${pending} pending review`;
  }, [result]);

  return (
    <div className="app">
      <Toolbar />
      <div className="body">
        <SourcesPanel />
        <main className="stage">
          <Viewer onStatus={setStatus} />
          {error && <div className="toast error" role="alert" onClick={() => useStore.setState({ error: null })}>{error}</div>}
          {!isTauri() && <div className="toast">Running outside the desktop shell: file access is unavailable.</div>}
        </main>
        <aside className="panel right">
          <ChangeList />
          <Inspector />
        </aside>
      </div>
      <footer className="statusbar">
        <span>{summary ?? "Ready"}</span>
        <span className="spacer" />
        <span className="mono">{status.cursor ? `x ${status.cursor.x.toFixed(0)}  y ${status.cursor.y.toFixed(0)} px` : "—"}</span>
        <span className="mono">{(status.zoom * 100).toFixed(0)}%</span>
        <span className="muted">Automated comparison supports professional review; it does not replace engineering verification.</span>
      </footer>
    </div>
  );
}
