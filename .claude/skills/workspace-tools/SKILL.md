---
name: workspace-tools
description: Use when changing PlanDiff viewer tools (magnifier, measuring, ignore areas, manual alignment) or the re-run path (rerun_settings, Project::add_rerun, rerun_comparison).
---

# Workspace tools

Viewer maths lives in `apps/desktop/src/viewer/tools.ts` as pure functions
with tests in `tools.test.ts`; `Viewer.tsx` only wires pointer events and
drawing. Coordinates are always revised-sheet pixels (the frame of every
layer the viewer shows, including the aligned original).

## Rules

- Tools never edit saved records. Changing ignore areas or the alignment goes
  through `plandiff_core::rerun_settings` and a full re-run from the embedded
  drawings; the settings are part of the comparison id.
- Placement is `Project::add_rerun`: replace only when nobody reviewed or
  commented; otherwise add after. Never carry decisions to new records.
- Alignment points: (aligned-original point as shown, revised point). Map the
  first through `registration.inverse_transform` before fitting, so the manual
  transform stays original -> revised like the automatic one. Keep
  `fitSimilarity` (preview) and `transform_from_control_points` (authoritative)
  in step.
- Ignore areas must reach every analysis (raster, vector, text). The test
  `ignore_regions_suppress_changes_in_every_analysis_and_only_there` guards it.
- Reports must say when areas were ignored or the alignment was set by hand
  (`reviewer_settings`).
- Measuring: paper mm only when the sheet DPI is known; real lengths only with a
  scale the reviewer typed. Never guess a scale from the title block.
