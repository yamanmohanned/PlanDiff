import { create } from "zustand";
import type { Point, Rect, SetMatch, ChangeRecord, ComparisonResult, DocumentInfo, OpenedProject, ProjectInfo, RecoveryEntry, ReportSettings, ReviewStatus } from "../contracts";
import { api, pickProjectSavePath, pickProjectToOpen, type LayerName } from "../api";
import { suggestedFileName } from "./project";
import type { Tool } from "../viewer/tools";
import { pairsToCompare } from "./sets";
import type { ComparisonLayers, LayerChoice } from "./layers";
import { EMPTY_FILTER, type ChangeFilter } from "./filters";

export type ViewMode = "overlay" | "side" | "swipe" | "blink" | "original" | "revised" | "changes" | "heatmap";

export const VIEW_MODES: { id: ViewMode; label: string; key: string }[] = [
  { id: "overlay", label: "Overlay", key: "1" },
  { id: "side", label: "Side by side", key: "2" },
  { id: "swipe", label: "Swipe", key: "3" },
  { id: "blink", label: "Blink", key: "4" },
  { id: "original", label: "Original", key: "5" },
  { id: "revised", label: "Revised", key: "6" },
  { id: "changes", label: "Changes only", key: "7" },
  { id: "heatmap", label: "Heatmap", key: "8" },
];

export interface SourceSlot { path: string; info: DocumentInfo; page: number }

type Phase = "idle" | "running" | "done" | "error";

/** Answer to "you have unsaved changes". */
export type UnsavedChoice = "save" | "discard" | "cancel";

interface State {
  original: SourceSlot | null;
  revised: SourceSlot | null;
  phase: Phase;
  stage: string | null;
  jobId: string | null;
  error: string | null;
  result: ComparisonResult | null;
  layers: Partial<Record<LayerName, ImageBitmap>>;
  mode: ViewMode;
  selectedId: string | null;
  focusToken: number;
  filter: ChangeFilter;
  reviewer: string;
  theme: "dark" | "light";
  changeOpacity: number;
  setSource: (slot: "original" | "revised", s: SourceSlot | null) => void;
  setPage: (slot: "original" | "revised", page: number) => void;
  setMode: (m: ViewMode) => void;
  select: (id: string | null, focus?: boolean) => void;
  setFilter: (f: Partial<ChangeFilter>) => void;
  setReviewer: (r: string) => void;
  toggleTheme: () => void;
  setChangeOpacity: (v: number) => void;
  setStage: (jobId: string, stage: string) => void;
  run: () => Promise<void>;
  cancel: () => Promise<void>;
  ensureLayer: (layer: LayerName) => Promise<void>;
  review: (id: string, status?: ReviewStatus, comment?: string) => Promise<void>;

  // Project
  project: ProjectInfo | null;
  /** Messages from opening a project (upgrades, recovery, engine differences). */
  notes: string[];
  recovery: RecoveryEntry[];
  /** Pending unsaved-changes question, answered through `answerUnsaved`. */
  unsavedPrompt: { action: string; resolve: (c: UnsavedChoice) => void } | null;
  saving: boolean;
  /** Report format being written, while an export runs. */
  exporting: string | null;
  refreshProject: () => Promise<void>;
  askUnsaved: (action: string) => Promise<boolean>;
  answerUnsaved: (c: UnsavedChoice) => void;
  newProject: () => Promise<void>;
  openProject: (path?: string) => Promise<void>;
  saveProject: (saveAs?: boolean) => Promise<boolean>;
  selectComparison: (id: string) => Promise<void>;
  removeComparison: (id: string) => Promise<void>;
  editProject: (edit: { name?: string; report?: ReportSettings }) => Promise<void>;
  checkRecovery: () => Promise<void>;
  restoreRecovery: (id: string) => Promise<void>;
  discardRecovery: (id: string) => Promise<void>;
  dismissNotes: () => void;

  // Workspace tools
  tool: Tool;
  loupeZoom: number;
  /** Ignore areas being edited (revised-sheet px); starts as the comparison's own. */
  ignoreDraft: Rect[];
  /** Picked point pairs: aligned original (as shown) -> revised. A pair may wait for its second point. */
  alignPairs: { a: Point | null; b: Point | null }[];
  measureLine: { a: Point; b: Point } | null;
  /** Drawing scale 1:N for real-world lengths. */
  drawingScale: string;
  setTool: (t: Tool) => void;
  setLoupeZoom: (z: number) => void;
  setIgnoreDraft: (r: Rect[]) => void;
  setAlignPairs: (p: { a: Point | null; b: Point | null }[]) => void;
  setMeasureLine: (m: { a: Point; b: Point } | null) => void;
  setDrawingScale: (s: string) => void;
  // Sheet matching
  setMatch: SetMatch | null;
  matching: { jobId: string; set: string; done: number; total: number } | null;
  /** Set while "Compare all" works through the pairs. */
  batch: { done: number; total: number; cancelled: boolean } | null;
  matchSheets: () => Promise<void>;
  cancelMatching: () => Promise<void>;
  comparePair: (originalPage: number, revisedPage: number) => Promise<boolean>;
  compareAll: () => Promise<void>;
  stopBatch: () => void;
  /** Compare the current comparison's documents again with new ignore areas or a manual alignment. */
  rerun: (change: { ignoreRegions?: Rect[]; controlPoints?: [Point, Point][]; layers?: LayerChoice[] }) => Promise<void>;
  // PDF layers of the comparison on screen
  layerInfo: (ComparisonLayers & { comparisonId: string }) | null;
  layerError: string | null;
  layerDraft: Record<string, boolean | null>;
  loadLayers: () => Promise<void>;
  setLayerDraft: (d: Record<string, boolean | null>) => void;
}

const saved = (k: string, d: string) => (typeof localStorage !== "undefined" ? localStorage.getItem(k) ?? d : d);

export const useStore = create<State>((set, get) => ({
  original: null,
  revised: null,
  phase: "idle",
  stage: null,
  jobId: null,
  error: null,
  result: null,
  layers: {},
  mode: "overlay",
  selectedId: null,
  focusToken: 0,
  filter: EMPTY_FILTER,
  reviewer: saved("plandiff.reviewer", ""),
  theme: saved("plandiff.theme", "dark") as "dark" | "light",
  changeOpacity: 0.85,
  setSource: (slot, s) => set({ [slot]: s, setMatch: null } as Partial<State>),
  setPage: (slot, page) => {
    const cur = get()[slot];
    if (cur) set({ [slot]: { ...cur, page } } as Partial<State>);
  },
  setMode: (mode) => {
    set({ mode });
    const need: Record<ViewMode, LayerName[]> = {
      overlay: ["overlay"], side: ["original", "revised"], swipe: ["original", "revised"], blink: ["original", "revised"],
      original: ["original"], revised: ["revised"], changes: ["revised", "changes"], heatmap: ["heatmap"],
    };
    need[mode].forEach((l) => void get().ensureLayer(l));
  },
  select: (id, focus = true) => set((s) => ({ selectedId: id, focusToken: focus ? s.focusToken + 1 : s.focusToken })),
  setFilter: (f) => set((s) => ({ filter: { ...s.filter, ...f } })),
  setReviewer: (reviewer) => {
    localStorage.setItem("plandiff.reviewer", reviewer);
    set({ reviewer });
  },
  toggleTheme: () => {
    const theme = get().theme === "dark" ? "light" : "dark";
    localStorage.setItem("plandiff.theme", theme);
    set({ theme });
  },
  setChangeOpacity: (changeOpacity) => set({ changeOpacity }),
  setStage: (jobId, stage) => {
    if (get().jobId === jobId) set({ stage });
  },
  run: async () => {
    const { original, revised } = get();
    if (!original || !revised || get().phase === "running") return;
    const jobId = `job-${Date.now()}`;
    set({ phase: "running", stage: "import_original", jobId, error: null, result: null, layers: {}, selectedId: null });
    try {
      const result = await api.compare({
        jobId, originalPath: original.path, originalPage: original.page, revisedPath: revised.path, revisedPage: revised.page,
      });
      if (get().jobId !== jobId) return;
      set({ result, phase: "done", stage: null, jobId: null });
      get().setMode(get().mode);
      await get().refreshProject();
    } catch (e) {
      if (get().jobId !== jobId) return;
      const msg = String(e);
      set({ phase: msg.includes("cancelled") ? "idle" : "error", error: msg.includes("cancelled") ? null : msg, stage: null, jobId: null });
    }
  },
  cancel: async () => {
    const id = get().jobId;
    if (id) await api.cancel(id);
  },
  ensureLayer: async (layer) => {
    const { result, layers } = get();
    if (!result || layers[layer]) return;
    const bmp = await api.layer(result.comparison_id, layer);
    if (get().result?.comparison_id === result.comparison_id) set((s) => ({ layers: { ...s.layers, [layer]: bmp } }));
  },
  review: async (id, status, comment) => {
    const { result, reviewer } = get();
    if (!result) return;
    const updated: ChangeRecord = await api.review({ comparisonId: result.comparison_id, changeId: id, reviewer, status, comment });
    set((s) => {
      if (!s.result || s.result.comparison_id !== result.comparison_id) return {};
      const next = { ...s.result, changes: s.result.changes.map((c) => (c.id === id ? updated : c)) };
      const changed = updated.modified_at_ms !== result.changes.find((c) => c.id === id)?.modified_at_ms;
      const project = s.project && {
        ...s.project,
        dirty: s.project.dirty || changed,
        comparisons: s.project.comparisons.map((c) => (c.comparison_id === next.comparison_id ? next : c)),
      };
      return { result: next, project };
    });
  },

  project: null,
  notes: [],
  recovery: [],
  unsavedPrompt: null,
  saving: false,
  exporting: null,
  refreshProject: async () => set({ project: await api.projectInfo() }),
  askUnsaved: async (action) => {
    const p = get().project;
    if (!p || !p.dirty || p.comparisons.length === 0) return true;
    const choice = await new Promise<UnsavedChoice>((resolve) => set({ unsavedPrompt: { action, resolve } }));
    set({ unsavedPrompt: null });
    if (choice === "cancel") return false;
    if (choice === "save") return get().saveProject();
    await api.discardUnsaved();
    return true;
  },
  answerUnsaved: (c) => get().unsavedPrompt?.resolve(c),
  newProject: async () => {
    if (get().phase === "running" || !(await get().askUnsaved("start a new project"))) return;
    const project = await api.newProject();
    set({ project, notes: [], result: null, layers: {}, selectedId: null, phase: "idle", original: null, revised: null, setMatch: null });
  },
  openProject: async (path) => {
    if (get().phase === "running" || !(await get().askUnsaved("open another project"))) return;
    const target = path ?? (await pickProjectToOpen());
    if (!target) return;
    try {
      applyOpened(await api.openProject(target));
    } catch (e) {
      set({ error: `Could not open the project: ${String(e)}` });
    }
  },
  saveProject: async (saveAs = false) => {
    const p = get().project ?? (await api.projectInfo());
    if (p.comparisons.length === 0) {
      set({ error: "Run a comparison before saving: a project needs at least one comparison." });
      return false;
    }
    let path: string | null = null;
    if (saveAs || !p.path) {
      path = await pickProjectSavePath(p.path ?? suggestedFileName(p.name));
      if (!path) return false;
    }
    set({ saving: true });
    try {
      const project = await api.saveProject(path);
      // Notes about recovery or upgrades no longer apply once saved.
      set({ project, saving: false, notes: project.dirty ? get().notes : [] });
      return true;
    } catch (e) {
      set({ saving: false, error: `The project was not saved: ${String(e)}. The previous file is unchanged.` });
      return false;
    }
  },
  selectComparison: async (id) => {
    const p = get().project;
    const r = p?.comparisons.find((c) => c.comparison_id === id);
    if (!p || !r || get().phase === "running" || get().result?.comparison_id === id) return;
    set({ result: r, layers: {}, selectedId: null });
    if (p.evidenceReady.includes(id)) {
      set({ phase: "done" });
      get().setMode(get().mode);
      return;
    }
    const jobId = `evidence-${Date.now()}`;
    set({ phase: "running", stage: "import_original", jobId, error: null });
    try {
      const check = await api.loadEvidence(jobId, id);
      if (get().jobId !== jobId) return;
      set((s) => ({
        phase: "done", stage: null, jobId: null,
        notes: check.note ? [...s.notes, check.note] : s.notes,
        project: s.project && { ...s.project, evidenceReady: [...s.project.evidenceReady, id] },
      }));
      get().setMode(get().mode);
    } catch (e) {
      if (get().jobId !== jobId) return;
      const msg = String(e);
      const cancelled = msg.includes("cancelled");
      set({
        phase: cancelled ? "idle" : "error", stage: null, jobId: null,
        error: cancelled ? null : `The saved records are shown, but the drawings could not be rebuilt: ${msg}`,
      });
    }
  },
  removeComparison: async (id) => {
    const project = await api.editProject({ removeComparison: id });
    set((s) => ({ project, ...(s.result?.comparison_id === id ? { result: null, layers: {}, selectedId: null, phase: "idle" as Phase } : {}) }));
  },
  editProject: async (edit) => set({ project: await api.editProject(edit) }),
  checkRecovery: async () => set({ recovery: await api.listRecovery() }),
  restoreRecovery: async (id) => {
    try {
      applyOpened(await api.restoreRecovery(id));
      set((s) => ({ recovery: s.recovery.filter((r) => r.projectId !== id) }));
    } catch (e) {
      set({ error: `Could not recover the project: ${String(e)}` });
    }
  },
  discardRecovery: async (id) => {
    await api.discardRecovery(id);
    set((s) => ({ recovery: s.recovery.filter((r) => r.projectId !== id) }));
  },
  dismissNotes: () => set({ notes: [] }),

  setMatch: null,
  matching: null,
  batch: null,
  matchSheets: async () => {
    const { original, revised } = get();
    if (!original || !revised || get().matching || get().phase === "running") return;
    const jobId = `match-${Date.now()}`;
    set({ matching: { jobId, set: "original", done: 0, total: original.info.pages.length }, setMatch: null, error: null });
    try {
      const m = await api.matchSheets({ jobId, originalPath: original.path, revisedPath: revised.path });
      if (get().matching?.jobId === jobId) set({ setMatch: m, matching: null });
    } catch (e) {
      const msg = String(e);
      if (get().matching?.jobId === jobId) set({ matching: null, error: msg.includes("cancelled") ? null : `The sheets could not be matched: ${msg}` });
    }
  },
  cancelMatching: async () => {
    const m = get().matching;
    if (m) await api.cancel(m.jobId);
  },
  comparePair: async (originalPage, revisedPage) => {
    const { original, revised } = get();
    if (!original || !revised || get().phase === "running") return false;
    set({ original: { ...original, page: originalPage }, revised: { ...revised, page: revisedPage } });
    await get().run();
    return get().phase === "done";
  },
  compareAll: async () => {
    const { setMatch, original, revised } = get();
    if (!setMatch || !original || !revised || get().batch) return;
    const todo = pairsToCompare(setMatch, get().project?.comparisons ?? [], original.info.sha256, revised.info.sha256);
    set({ batch: { done: 0, total: todo.length, cancelled: false } });
    for (const p of todo) {
      if (get().batch?.cancelled) break;
      const ok = await get().comparePair(p.original_page, p.revised_page);
      if (!ok) break;
      set((s) => ({ batch: s.batch && { ...s.batch, done: s.batch.done + 1 } }));
    }
    set({ batch: null });
  },
  stopBatch: () => {
    set((s) => ({ batch: s.batch && { ...s.batch, cancelled: true } }));
    void get().cancel();
  },

  tool: "pan",
  loupeZoom: 4,
  ignoreDraft: [],
  alignPairs: [],
  measureLine: null,
  drawingScale: saved("plandiff.drawingScale", ""),
  setTool: (tool) => {
    set({ tool });
    if (tool === "align" && get().result && get().mode !== "side") get().setMode("side");
    if (tool === "layers") void get().loadLayers();
  },
  setLoupeZoom: (loupeZoom) => set({ loupeZoom: Math.min(16, Math.max(1.5, loupeZoom)) }),
  setIgnoreDraft: (ignoreDraft) => set({ ignoreDraft }),
  setAlignPairs: (alignPairs) => set({ alignPairs }),
  setMeasureLine: (measureLine) => set({ measureLine }),
  setDrawingScale: (drawingScale) => {
    localStorage.setItem("plandiff.drawingScale", drawingScale);
    set({ drawingScale });
  },
  layerInfo: null,
  layerError: null,
  layerDraft: {},
  setLayerDraft: (layerDraft) => set({ layerDraft }),
  loadLayers: async () => {
    const id = get().result?.comparison_id;
    if (!id) return;
    if (get().layerInfo?.comparisonId === id) return;
    try {
      const info = await api.comparisonLayers(id);
      if (get().result?.comparison_id !== id) return;
      set({ layerInfo: { ...info, comparisonId: id }, layerError: null, layerDraft: {} });
    } catch (e) {
      set({ layerInfo: null, layerError: `The layers could not be read: ${String(e)}` });
    }
  },
  rerun: async (change) => {
    const current = get().result;
    if (!current || get().phase === "running") return;
    const jobId = `rerun-${Date.now()}`;
    set({ phase: "running", stage: "import_original", jobId, error: null });
    try {
      const { result } = await api.rerun({ jobId, comparisonId: current.comparison_id, ...change });
      if (get().jobId !== jobId) return;
      set({ result, layers: {}, selectedId: null, phase: "done", stage: null, jobId: null });
      get().setMode(get().mode);
      await get().refreshProject();
    } catch (e) {
      if (get().jobId !== jobId) return;
      const msg = String(e);
      const cancelled = msg.includes("cancelled");
      set({ phase: "done", stage: null, jobId: null, error: cancelled ? null : `The comparison was not run again: ${msg}` });
    }
  },
}));

// Tool drafts follow the comparison on screen.
useStore.subscribe((s, prev) => {
  if (s.result?.comparison_id !== prev.result?.comparison_id) {
    useStore.setState({ ignoreDraft: s.result?.settings.ignore_regions ?? [], alignPairs: [], measureLine: null, layerInfo: null, layerError: null, layerDraft: {} });
    if (s.tool === "layers" && s.result) void useStore.getState().loadLayers();
  }
});

/** Show an opened project: its first comparison is selected and its evidence rebuilt. */
function applyOpened(o: OpenedProject) {
  useStore.setState({
    project: o.project, notes: o.notes, result: null, layers: {}, selectedId: null, phase: "idle", error: null,
    original: null, revised: null, setMatch: null,
  });
  const first = o.project.comparisons[0];
  if (first) void useStore.getState().selectComparison(first.comparison_id);
}
