# System architecture

```
 apps/desktop (Tauri 2)          crates/plandiff-cli
   React + TS UI  <── IPC ──>   Rust commands ──┐          │
   canvas viewer                                 ▼          ▼
                                     crates/application-core (pipeline, cancel, reports)
                    ┌───────────────┬────────────┼─────────────────┐
             document-import   registration-engine   raster-diff   contracts
                    └──────── image-processing ───────┘
 Test-only: synthetic-revisions (fixtures + ground truth), evaluation (metrics)
```

## Principles

- **One authoritative record.** `ChangeRecord`s produced by the engine are the
  only source for the UI and every export. Review decisions mutate those
  records in the Rust state; the UI displays the returned copy.
- **Deterministic baseline first.** Registration and comparison are classical
  and deterministic; ML is optional and must earn its place on benchmarks (M6).
- **Local-first and sandboxed.** The UI cannot read files. It sends paths chosen
  in native dialogs or dropped on the window; Rust reads them with limits.
- **Off the UI thread.** Comparisons run in `spawn_blocking`, emit stage events,
  and honour a cancel token between stages. Nothing is stored until a run
  completes, so cancellation leaves no partial state.
- **Pixel-index convention.** All engines use integer pixel indices as sample
  positions; transforms map original indices to revised indices.

## Data flow for one sheet pair

1. `document-import`: detect format by magic bytes, enforce limits, render PDF
   pages with hayro at `render_dpi`, decode rasters, resample rasters with a
   declared DPI to `render_dpi`, hash the source bytes.
2. `registration-engine`: ink and edge extraction; identity fast path;
   Fourier-Mellin + priors on a 512 canvas; point-to-line ICP on a 4x/2x/1x
   pyramid; least-flexible model selection; residual/inlier/coverage metrics
   and quality verdict.
3. `raster-diff`: warp original into the revised frame; ink masks; exact
   distance transforms; tolerance and significance tests; speck removal;
   grouping; classification (added, removed, modified, moved candidate);
   coverage statistics; evidence layers.
4. `application-core`: assemble `ComparisonResult`, add sheet-mismatch and
   coverage warnings, mark non-authoritative results.

## Planned subsystems

DXF import and OCR. Implemented
since this list was written: `vector-diff`, `text-diff`, `change-fusion` (M5),
`sheet-matching` (`plandiff-sheets`: fingerprints each page by sheet number,
words, paper size and a coarse ink map with the set's shared parts removed,
then pairs the sets with an optimal assignment; see `TEST_STRATEGY.md`
scenario 11),
`project-format` and `report-engine` (M8, see `PROJECT_FORMAT.md`). Each will consume and produce `contracts` types.
