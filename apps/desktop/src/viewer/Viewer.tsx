import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { CATEGORY_GLYPH, type ChangeCategory, type ChangeRecord, type Rect } from "../contracts";
import { useStore } from "../state/store";
import { visibleChanges } from "../state/filters";
import { fitRect, hitTest, lerpViewport, toSheet, zoomAt, type Viewport } from "./viewport";

export const CATEGORY_COLOR: Record<ChangeCategory, string> = {
  added: "#16a05c", removed: "#d63031", modified: "#e0a100", moved_candidate: "#3d8bfd",
  dimension_annotation_changed: "#e0a100", text_changed: "#e0a100", specification_changed: "#e0a100",
  presentation_only: "#8a93a3", unclassified: "#8a93a3", requires_review: "#b06ef5",
};

/** Dash patterns give each category a non-colour cue on the canvas. */
const CATEGORY_DASH: Partial<Record<ChangeCategory, number[]>> = {
  removed: [6, 4], modified: [2, 3], moved_candidate: [10, 3, 2, 3],
};

export interface ViewerStatus { zoom: number; cursor: { x: number; y: number } | null }

export function Viewer({ onStatus }: { onStatus: (s: ViewerStatus) => void }) {
  const wrapRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const [size, setSize] = useState({ w: 800, h: 600 });
  const [view, setView] = useState<Viewport>({ scale: 0.5, x: 40, y: 40 });
  const [swipe, setSwipe] = useState(0.5);
  const [blinkOn, setBlinkOn] = useState(false);
  const drag = useRef<{ x: number; y: number; vx: number; vy: number; moved: boolean; swipe: boolean } | null>(null);
  const anim = useRef<number | null>(null);

  const { result, layers, mode, selectedId, focusToken, filter, theme, changeOpacity, select } = useStore();
  const changes = useMemo(() => (result ? visibleChanges(result.changes, filter) : []), [result, filter]);
  const sheet = result ? { w: result.revised.width_px, h: result.revised.height_px } : null;
  const split = mode === "side";
  const paneW = split ? size.w / 2 : size.w;

  // Track container size.
  useEffect(() => {
    const el = wrapRef.current;
    if (!el) return;
    const ro = new ResizeObserver(([e]) => setSize({ w: Math.max(1, e.contentRect.width), h: Math.max(1, e.contentRect.height) }));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const animateTo = useCallback((target: Viewport) => {
    if (anim.current) cancelAnimationFrame(anim.current);
    const from = view;
    const t0 = performance.now();
    const dur = 220;
    const tick = (t: number) => {
      const k = Math.min(1, (t - t0) / dur);
      setView(lerpViewport(from, target, k));
      if (k < 1) anim.current = requestAnimationFrame(tick);
    };
    anim.current = requestAnimationFrame(tick);
  }, [view]);

  const fitPage = useCallback(() => {
    if (sheet) setView(fitRect({ x0: 0, y0: 0, x1: sheet.w, y1: sheet.h }, paneW, size.h, 28, 40));
  }, [sheet?.w, sheet?.h, paneW, size.h]); // eslint-disable-line react-hooks/exhaustive-deps

  // Fit on new result or split change.
  useEffect(() => { fitPage(); }, [result?.comparison_id, split]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    const h = () => fitPage();
    window.addEventListener("plandiff-fit", h);
    return () => window.removeEventListener("plandiff-fit", h);
  }, [fitPage]);

  // Focus the selected change.
  useEffect(() => {
    const c = result?.changes.find((x) => x.id === selectedId);
    if (!c) return;
    const r = c.bounds_revised;
    const pad = Math.max(60, 0.6 * Math.max(r.x1 - r.x0, r.y1 - r.y0));
    animateTo(fitRect({ x0: r.x0 - pad, y0: r.y0 - pad, x1: r.x1 + pad, y1: r.y1 + pad }, paneW, size.h, 24, 6));
  }, [focusToken]); // eslint-disable-line react-hooks/exhaustive-deps

  // Blink timer.
  useEffect(() => {
    if (mode !== "blink") return;
    const id = setInterval(() => setBlinkOn((b) => !b), 600);
    return () => clearInterval(id);
  }, [mode]);

  // Render.
  useEffect(() => {
    const cv = canvasRef.current;
    if (!cv) return;
    const dpr = window.devicePixelRatio || 1;
    cv.width = Math.round(size.w * dpr);
    cv.height = Math.round(size.h * dpr);
    const ctx = cv.getContext("2d");
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    const css = getComputedStyle(document.documentElement);
    ctx.fillStyle = css.getPropertyValue("--canvas-bg").trim() || "#16181d";
    ctx.fillRect(0, 0, size.w, size.h);
    if (!sheet) return;

    const drawSheet = (img: ImageBitmap | undefined, ox: number, alpha = 1) => {
      ctx.save();
      ctx.beginPath();
      ctx.rect(ox, 0, paneW, size.h);
      ctx.clip();
      const x = ox + view.x;
      ctx.shadowColor = "rgba(0,0,0,0.35)";
      ctx.shadowBlur = 18;
      ctx.fillStyle = "#ffffff";
      ctx.fillRect(x, view.y, sheet.w * view.scale, sheet.h * view.scale);
      ctx.shadowBlur = 0;
      if (img) {
        ctx.imageSmoothingEnabled = view.scale < 2;
        ctx.globalAlpha = alpha;
        ctx.drawImage(img, x, view.y, sheet.w * view.scale, sheet.h * view.scale);
        ctx.globalAlpha = 1;
      }
      ctx.restore();
    };

    const drawBoxes = (ox: number) => {
      ctx.save();
      ctx.beginPath();
      ctx.rect(ox, 0, paneW, size.h);
      ctx.clip();
      for (const c of changes) {
        const r: Rect = c.bounds_revised;
        const pad = 4;
        const x = ox + view.x + (r.x0 - pad) * view.scale;
        const y = view.y + (r.y0 - pad) * view.scale;
        const w = (r.x1 - r.x0 + 2 * pad) * view.scale;
        const h = (r.y1 - r.y0 + 2 * pad) * view.scale;
        const sel = c.id === selectedId;
        const color = CATEGORY_COLOR[c.category];
        if (sel) {
          ctx.strokeStyle = "rgba(77,141,255,0.35)";
          ctx.lineWidth = 7;
          ctx.setLineDash([]);
          ctx.strokeRect(x, y, w, h);
        }
        ctx.strokeStyle = color;
        ctx.lineWidth = sel ? 2.25 : 1.5;
        ctx.setLineDash(CATEGORY_DASH[c.category] ?? []);
        ctx.strokeRect(x, y, w, h);
        ctx.setLineDash([]);
        // Category glyph tag (non-colour indicator).
        const tag = CATEGORY_GLYPH[c.category];
        ctx.font = "600 10px 'Inter', 'Segoe UI', system-ui, sans-serif";
        const tw = 14;
        ctx.fillStyle = color;
        ctx.fillRect(x, y - 14, tw, 13);
        ctx.fillStyle = "#0e1013";
        ctx.textAlign = "center";
        ctx.textBaseline = "middle";
        ctx.fillText(tag, x + tw / 2, y - 7);
      }
      ctx.restore();
    };

    const label = (text: string, x: number) => {
      ctx.font = "600 11px 'Inter', 'Segoe UI', system-ui, sans-serif";
      const w = ctx.measureText(text).width + 14;
      ctx.fillStyle = "rgba(14,16,19,0.78)";
      ctx.fillRect(x, 10, w, 20);
      ctx.fillStyle = "#e6e9ef";
      ctx.textAlign = "left";
      ctx.textBaseline = "middle";
      ctx.fillText(text, x + 7, 20);
    };

    switch (mode) {
      case "overlay":
        drawSheet(layers.overlay, 0);
        drawBoxes(0);
        break;
      case "side":
        drawSheet(layers.original, 0);
        drawSheet(layers.revised, paneW);
        drawBoxes(0);
        drawBoxes(paneW);
        ctx.fillStyle = css.getPropertyValue("--border-strong").trim() || "#333";
        ctx.fillRect(paneW - 0.5, 0, 1, size.h);
        label("Original (aligned)", 10);
        label("Revised", paneW + 10);
        break;
      case "swipe": {
        drawSheet(layers.revised, 0);
        const sx = swipe * size.w;
        ctx.save();
        ctx.beginPath();
        ctx.rect(sx, 0, size.w - sx, size.h);
        ctx.clip();
        drawSheet(layers.original, 0);
        ctx.restore();
        drawBoxes(0);
        ctx.fillStyle = "#4d8dff";
        ctx.fillRect(sx - 1, 0, 2, size.h);
        ctx.beginPath();
        ctx.arc(sx, size.h / 2, 9, 0, Math.PI * 2);
        ctx.fill();
        label("Revised", 10);
        label("Original", Math.min(size.w - 90, sx + 10));
        break;
      }
      case "blink":
        drawSheet(blinkOn ? layers.original : layers.revised, 0);
        drawBoxes(0);
        label(blinkOn ? "Original (aligned)" : "Revised", 10);
        break;
      case "original":
        drawSheet(layers.original, 0);
        drawBoxes(0);
        break;
      case "revised":
        drawSheet(layers.revised, 0);
        drawBoxes(0);
        break;
      case "changes":
        drawSheet(layers.revised, 0, 1 - changeOpacity * 0.85);
        drawSheet(layers.changes, 0, 1);
        drawBoxes(0);
        break;
      case "heatmap":
        drawSheet(layers.heatmap, 0);
        drawBoxes(0);
        break;
    }
  }, [size, view, layers, mode, changes, selectedId, swipe, blinkOn, theme, changeOpacity, sheet?.w, sheet?.h, paneW]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => { onStatus({ zoom: view.scale, cursor: null }); }, [view.scale]); // eslint-disable-line react-hooks/exhaustive-deps

  const local = (e: React.PointerEvent | React.WheelEvent) => {
    const r = canvasRef.current!.getBoundingClientRect();
    const x = e.clientX - r.left;
    const y = e.clientY - r.top;
    const ox = split && x > paneW ? paneW : 0;
    return { x, y, px: x - ox, py: y };
  };

  return (
    <div ref={wrapRef} className="viewer" data-testid="viewer">
      <canvas
        ref={canvasRef}
        style={{ width: size.w, height: size.h, cursor: drag.current?.moved ? "grabbing" : mode === "swipe" ? "ew-resize" : "crosshair" }}
        onWheel={(e) => {
          if (!sheet) return;
          const p = local(e);
          const factor = Math.exp(-e.deltaY * (e.ctrlKey ? 0.01 : 0.0015));
          setView((v) => zoomAt(v, { x: p.px, y: p.py }, factor));
        }}
        onPointerDown={(e) => {
          (e.target as HTMLElement).setPointerCapture(e.pointerId);
          const p = local(e);
          const nearSwipe = mode === "swipe" && Math.abs(p.x - swipe * size.w) < 14;
          drag.current = { x: e.clientX, y: e.clientY, vx: view.x, vy: view.y, moved: false, swipe: nearSwipe };
        }}
        onPointerMove={(e) => {
          const p = local(e);
          const s = toSheet(view, { x: p.px, y: p.py });
          onStatus({ zoom: view.scale, cursor: sheet && s.x >= 0 && s.y >= 0 && s.x <= sheet.w && s.y <= sheet.h ? s : null });
          const d = drag.current;
          if (!d) return;
          const dx = e.clientX - d.x;
          const dy = e.clientY - d.y;
          if (Math.abs(dx) + Math.abs(dy) > 3) d.moved = true;
          if (d.swipe) setSwipe(Math.min(0.98, Math.max(0.02, p.x / size.w)));
          else if (d.moved) setView((v) => ({ ...v, x: d.vx + dx, y: d.vy + dy }));
        }}
        onPointerUp={(e) => {
          const d = drag.current;
          drag.current = null;
          if (d && !d.moved && !d.swipe) {
            const p = local(e);
            const s = toSheet(view, { x: p.px, y: p.py });
            const hit = hitTest<ChangeRecord>(changes, s, 6 / view.scale);
            select(hit ? hit.id : null, false);
          }
        }}
        onDoubleClick={() => fitPage()}
      />
      {!result && <EmptyState />}
    </div>
  );
}

function EmptyState() {
  const phase = useStore((s) => s.phase);
  return (
    <div className="empty">
      <div className="empty-mark" aria-hidden />
      <h2>{phase === "running" ? "Comparing revisions…" : "Compare two drawing revisions"}</h2>
      <p>Open or drop the original and the revised sheet (PDF, PNG, JPEG or TIFF), then run the comparison. Files never leave this computer.</p>
    </div>
  );
}
