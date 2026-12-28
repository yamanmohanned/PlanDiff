import type { ChangeRecord, ComparisonResult, ComparisonSettings, DocumentInfo, ReviewStatus } from "./contracts";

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
  cancel: (jobId: string) => invoke<boolean>("cancel_comparison", { jobId }),
  layer: async (comparisonId: string, layer: LayerName): Promise<ImageBitmap> => {
    const bytes = await invoke<ArrayBuffer>("get_layer", { comparisonId, layer });
    return createImageBitmap(new Blob([bytes], { type: "image/png" }));
  },
  review: (update: { comparisonId: string; changeId: string; reviewer: string; status?: ReviewStatus; comment?: string }) =>
    invoke<ChangeRecord>("set_review", { update }),
  exportReport: (comparisonId: string, path: string, format: "json" | "csv") =>
    invoke<void>("export_report", { comparisonId, path, format }),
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

export async function pickSavePath(defaultName: string, ext: "json" | "csv"): Promise<string | null> {
  const { save } = await import("@tauri-apps/plugin-dialog");
  return save({ defaultPath: defaultName, filters: [{ name: ext.toUpperCase(), extensions: [ext] }] });
}
