import { create } from "zustand";
import type { ChangeRecord, ComparisonResult, DocumentInfo, ReviewStatus } from "../contracts";
import { api, type LayerName } from "../api";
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
  setSource: (slot, s) => set({ [slot]: s } as Partial<State>),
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
    set((s) => s.result ? { result: { ...s.result, changes: s.result.changes.map((c) => (c.id === id ? updated : c)) } } : {});
  },
}));
