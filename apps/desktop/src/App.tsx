import { useEffect, useMemo, useState } from "react";
import { api, isTauri } from "./api";
import { ChangeList } from "./components/ChangeList";
import { Inspector } from "./components/Inspector";
import { SourcesPanel, loadSource } from "./components/Sources";
import { Toolbar } from "./components/Toolbar";
import { step, visibleChanges } from "./state/filters";
import { useStore, VIEW_MODES } from "./state/store";
import { AUTOSAVE_INTERVAL_MS, isProjectFile, projectTitle } from "./state/project";
import { Dialogs } from "./components/Dialogs";
import { HistoryPanel } from "./components/HistoryPanel";
import { reviewHistory } from "./state/history";
import { Viewer, type ViewerStatus } from "./viewer/Viewer";
import { ToolPanel } from "./components/ToolPanel";
import { TOOLS } from "./viewer/tools";

export function App() {
  const theme = useStore((s) => s.theme);
  const error = useStore((s) => s.error);
  const result = useStore((s) => s.result);
  const project = useStore((s) => s.project);
  const [status, setStatus] = useState<ViewerStatus>({ zoom: 1, cursor: null });
  const [rightTab, setRightTab] = useState<"changes" | "history">("changes");
  const historyCount = useMemo(() => (result ? reviewHistory(result.changes).length : 0), [result]);

  useEffect(() => { document.documentElement.dataset.theme = theme; }, [theme]);

  // Progress events and file drops from the native shell.
  useEffect(() => {
    if (!isTauri()) return;
    const unsub: (() => void)[] = [];
    void (async () => {
      const { listen } = await import("@tauri-apps/api/event");
      await useStore.getState().refreshProject();
      const files = await api.startupFiles();
      if (files.length >= 1 && isProjectFile(files[0])) {
        await useStore.getState().openProject(files[0]);
      } else {
        if (files.length >= 1) await loadSource("original", files[0]);
        if (files.length >= 2) {
          await loadSource("revised", files[1]);
          await useStore.getState().run();
        }
      }
      await useStore.getState().checkRecovery();
      // Closing with unsaved review work asks first (the native shell holds the close).
      unsub.push(await listen("close-requested", async () => {
        if (await useStore.getState().askUnsaved("close PlanDiff")) await api.quit();
      }));
      unsub.push(await listen<{ jobId: string; stage: string }>("comparison-progress", (e) => useStore.getState().setStage(e.payload.jobId, e.payload.stage)));
      unsub.push(await listen<{ jobId: string; set: string; done: number; total: number }>("match-progress", (e) => {
        const m = useStore.getState().matching;
        if (m && m.jobId === e.payload.jobId) useStore.setState({ matching: { ...m, ...e.payload } });
      }));
      const { getCurrentWebview } = await import("@tauri-apps/api/webview");
      unsub.push(await getCurrentWebview().onDragDropEvent(async (e) => {
        if (e.payload.type !== "drop") return;
        const paths = e.payload.paths;
        const s = useStore.getState();
        const proj = paths.find(isProjectFile);
        if (proj) return void s.openProject(proj);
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
      if (s.unsavedPrompt) return;
      const mod = e.ctrlKey || e.metaKey;
      if (mod && e.key === "Enter") return void s.run();
      if (mod && e.key.toLowerCase() === "s") { e.preventDefault(); return void s.saveProject(e.shiftKey); }
      if (mod && e.key.toLowerCase() === "o") { e.preventDefault(); return void s.openProject(); }
      if (mod && e.key.toLowerCase() === "n") { e.preventDefault(); return void s.newProject(); }
      if (mod) return;
      if (!s.result) return;
      const list = visibleChanges(s.result.changes, s.filter);
      const k = e.key.toLowerCase();
      const mode = VIEW_MODES.find((m) => m.key === e.key);
      if (mode) return s.setMode(mode.id);
      const tool = TOOLS.find((t) => t.key.toLowerCase() === k && !e.shiftKey && !e.altKey);
      if (tool) return s.setTool(tool.id);
      if (k === "j" || k === "n" || e.key === "ArrowDown") { e.preventDefault(); s.select(step(list, s.selectedId, 1)); }
      else if (k === "k" || k === "p" || e.key === "ArrowUp") { e.preventDefault(); s.select(step(list, s.selectedId, -1)); }
      else if (k === "f") window.dispatchEvent(new Event("plandiff-fit"));
      else if (s.selectedId && k === "c") void s.review(s.selectedId, "confirmed");
      else if (s.selectedId && k === "d") void s.review(s.selectedId, "dismissed");
      else if (s.selectedId && k === "q") void s.review(s.selectedId, "requires_clarification");
      else if (s.selectedId && k === "r") void s.review(s.selectedId, "resolved");
      else if (e.key === "Escape") {
        if (s.tool !== "pan") s.setTool("pan");
        else s.select(null, false);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  // Autosave unsaved work to the recovery folder (never over the user's file).
  useEffect(() => {
    if (!isTauri()) return;
    const t = window.setInterval(() => {
      const p = useStore.getState().project;
      if (p?.dirty && p.comparisons.length > 0) api.autosave().catch(() => undefined);
    }, AUTOSAVE_INTERVAL_MS);
    return () => window.clearInterval(t);
  }, []);

  // Window title follows the project.
  useEffect(() => {
    const title = project ? `${projectTitle(project)} — PlanDiff` : "PlanDiff";
    document.title = title;
    if (!isTauri()) return;
    void import("@tauri-apps/api/window").then((w) => w.getCurrentWindow().setTitle(title)).catch(() => undefined);
  }, [project]);

  const summary = useMemo(() => {
    if (!result) return null;
    const pending = result.changes.filter((c) => c.review_status === "pending").length;
    return `${result.changes.length} changes · ${pending} pending review`;
  }, [result]);

  return (
    <div className="app">
      <Toolbar />
      <Dialogs />
      <div className="body">
        <SourcesPanel />
        <main className="stage">
          <Viewer onStatus={setStatus} />
          <ToolPanel />
          {error && <div className="toast error" role="alert" onClick={() => useStore.setState({ error: null })}>{error}</div>}
          {!isTauri() && <div className="toast">Running outside the desktop shell: file access is unavailable.</div>}
        </main>
        <aside className="panel right">
          {result && (
            <div className="panel-tabs" role="tablist" aria-label="Right panel">
              <button role="tab" aria-selected={rightTab === "changes"} className={rightTab === "changes" ? "on" : ""} onClick={() => setRightTab("changes")}>Changes</button>
              <button role="tab" aria-selected={rightTab === "history"} className={rightTab === "history" ? "on" : ""} onClick={() => setRightTab("history")}>History {historyCount > 0 ? `(${historyCount})` : ""}</button>
            </div>
          )}
          {rightTab === "history" && result ? <HistoryPanel /> : <ChangeList />}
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
