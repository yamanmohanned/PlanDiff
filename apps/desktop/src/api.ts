import type { ComparisonLayers, LayerChoice } from "./state/layers";
import type {
  ChangeRecord, ComparisonResult, ComparisonSettings, DocumentInfo, EvidenceCheck, OpenedProject, ProjectInfo, RecoveryEntry,
  Point, Rect, ReportSettings, ReviewStatus, SetMatch,
} from "./contracts";

export type ReportFormat = "pdf" | "xlsx" | "csv" | "json";

const REPORT_FILTER: Record<ReportFormat, string> = { pdf: "PDF report", xlsx: "Excel workbook", csv: "CSV", json: "JSON" };

export type LayerName = "original" | "revised" | "overlay" | "changes" | "heatmap";

export function isTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

async function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  const core = await import("@tauri-apps/api/core");
  return core.invoke<T>(cmd, args);
}

export const api = {
  startupFiles: () => invoke<string[]>("startup_files"),
  inspect: (path: string) => invoke<DocumentInfo>("inspect_document", { path }),
  compare: (request: {
    jobId: string; originalPath: string; originalPage: number; revisedPath: string; revisedPage: number;
    settings?: ComparisonSettings;
  }) => invoke<ComparisonResult>("run_comparison", { request }),
  rerun: (request: { jobId: string; comparisonId: string; ignoreRegions?: Rect[]; controlPoints?: [Point, Point][]; layers?: LayerChoice[] }) =>
    invoke<{ result: ComparisonResult; replaced: boolean }>("rerun_comparison", { request }),
  comparisonLayers: (comparisonId: string) => invoke<ComparisonLayers>("comparison_layers", { comparisonId }),
  matchSheets: (request: { jobId: string; originalPath: string; revisedPath: string }) => invoke<SetMatch>("match_sheets", { request }),
  cancel: (jobId: string) => invoke<boolean>("cancel_comparison", { jobId }),
  layer: async (comparisonId: string, layer: LayerName): Promise<ImageBitmap> => {
    const bytes = await invoke<ArrayBuffer>("get_layer", { comparisonId, layer });
    return createImageBitmap(new Blob([bytes], { type: "image/png" }));
  },
  review: (update: { comparisonId: string; changeId: string; reviewer: string; status?: ReviewStatus; comment?: string }) =>
    invoke<ChangeRecord>("set_review", { update }),
  exportReport: (comparisonId: string, path: string, format: ReportFormat) =>
    invoke<void>("export_report", { comparisonId, path, format }),
  projectInfo: () => invoke<ProjectInfo>("project_info"),
  newProject: () => invoke<ProjectInfo>("new_project"),
  editProject: (edit: { name?: string; report?: ReportSettings; removeComparison?: string }) => invoke<ProjectInfo>("edit_project", { edit }),
  saveProject: (path: string | null) => invoke<ProjectInfo>("save_project", { path }),
  openProject: (path: string) => invoke<OpenedProject>("open_project", { path }),
  loadEvidence: (jobId: string, comparisonId: string) => invoke<EvidenceCheck>("load_evidence", { jobId, comparisonId }),
  autosave: () => invoke<boolean>("autosave"),
  listRecovery: () => invoke<RecoveryEntry[]>("list_recovery"),
  restoreRecovery: (projectId: string) => invoke<OpenedProject>("restore_recovery", { projectId }),
  discardRecovery: (projectId: string) => invoke<void>("discard_recovery", { projectId }),
  discardUnsaved: () => invoke<void>("discard_unsaved"),
  quit: () => invoke<void>("quit"),
};

export async function pickFile(title: string): Promise<string | null> {
  const { open } = await import("@tauri-apps/plugin-dialog");
  const r = await open({
    title,
    multiple: false,
    directory: false,
    filters: [{ name: "Drawings", extensions: ["pdf", "png", "jpg", "jpeg", "tif", "tiff"] }],
  });
  return typeof r === "string" ? r : null;
}

export async function pickSavePath(defaultName: string, ext: ReportFormat): Promise<string | null> {
  const { save } = await import("@tauri-apps/plugin-dialog");
  return save({ defaultPath: defaultName, filters: [{ name: REPORT_FILTER[ext], extensions: [ext] }] });
}

export async function pickProjectToOpen(): Promise<string | null> {
  const { open } = await import("@tauri-apps/plugin-dialog");
  const r = await open({ title: "Open project", multiple: false, directory: false, filters: [{ name: "PlanDiff project", extensions: ["plandiff"] }] });
  return typeof r === "string" ? r : null;
}

export async function pickProjectSavePath(defaultName: string): Promise<string | null> {
  const { save } = await import("@tauri-apps/plugin-dialog");
  return save({ title: "Save project", defaultPath: defaultName, filters: [{ name: "PlanDiff project", extensions: ["plandiff"] }] });
}
