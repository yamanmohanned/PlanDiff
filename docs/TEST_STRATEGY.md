# Test strategy

## Layers

| Layer | Where | Runs |
|---|---|---|
| Rust unit + property tests | each crate (`proptest` for the distance transform) | `cargo test --release --workspace --exclude plandiff-desktop` |
| Pipeline scenario tests | `crates/application-core/src/tests.rs` | same |
| Project persistence and migration tests | `crates/project-format/src/tests.rs` | same |
| Report generation and validation tests | `crates/report-engine/src/tests.rs` | same |
| UI helper tests | `apps/desktop/src/**/*.test.ts` | `pnpm test` |
| Benchmarks with ground truth | `crates/evaluation`, `plandiff eval` | manual / CI nightly (pending) |
| TypeScript unit tests | `apps/desktop/src/**/*.test.ts` (vitest) | `pnpm test` |
| Native build | `cargo build -p plandiff-desktop` | CI on Linux and Windows |
| UI interaction, visual regression, E2E | pending (WebDriver via tauri-driver) | M7 |

## Mandatory scenarios from the brief

| # | Scenario | Coverage |
|---|---|---|
| 1 | Self-compare yields no changes | `self_comparison_has_no_changes`, eval "identical" |
| 2 | Equivalent vector geometry yields no false changes | `equivalent_vector_geometry_has_no_changes`, `equivalent_serialisations_produce_nothing`, eval "same geometry, rewritten PDF" |
| 3 | Different DPI alone yields no changes | `rotation_translation_and_dpi_only_produce_no_changes`, eval "DPI only" |
| 4 | Rotation/translation corrected without hiding changes | same + `transformed_changes_are_still_detected`, registration unit tests |
| 5 | Added geometry detected | `clean_changes_are_detected_without_false_positives` |
| 6 | Removed geometry detected | same |
| 7 | Moved geometry identified or marked ambiguous | eval "moves flagged" column; MovedCandidate with uncertainty note |
| 8 | Numeric dimension changes preserved | `native_text_dimension_values_are_preserved` (exact before/after), `sign_and_decimal_are_meaningful`, `vector_geometry_catches_single_digit_stroke_edits`, eval "Exact text" column; raster-only inputs keep the single-glyph limitation |
| 9 | Partial overlap is not false removal | `partial_overlap_is_not_reported_as_removal`, eval "25% crop" |
| 10 | Unreliable alignment warns | `unrelated_content_is_not_authoritative`, registration unit test, eval "unrelated" |
| 11 | Reordered drawing sets matched or flagged | `reordered_set_with_sheet_numbers_is_matched`, `reordered_set_without_text_is_matched_by_appearance`, `identical_typical_floors_are_decided_by_sheet_number_or_flagged`, `duplicate_sheet_numbers_are_reported`, `unrelated_sets_are_not_paired`, `rescaled_and_shifted_sheets_still_match`, `different_sheet_numbers_are_warned`; benchmark `benchmark_random_sets` (ignored, run by hand); desktop checked in a real window |
| 12 | Reports match authoritative records | `csv_report_matches_authoritative_records`, `pdf_report_matches_records_with_and_without_sheet_image`, `excel_report_matches_records_exactly`, `validators_reject_reports_that_disagree_with_the_records`, `leaving_out_dismissed_changes_is_validated_both_ways`, `many_changes_paginate_and_still_validate`; the desktop app runs `validate_csv` / `validate_pdf` / `validate_xlsx` on every export and refuses to write a report that fails |
| 13 | Review decisions survive reopening | `round_trip_preserves_geometry_settings_and_review_decisions`, `reopened_project_rebuilds_the_same_evidence_from_embedded_documents`, `schema_1_results_are_upgraded_with_decisions_intact`; desktop checked in a real window (save, crash, recover, reopen) |
| 14 | Cancellation leaves the project consistent | `cancellation_returns_error_and_no_result`, `cancelled_comparison_leaves_the_project_unchanged`, `failed_save_at_any_step_keeps_the_previous_file` (injected failure after each save step) |
| 16 | Ignore areas and manual alignment (workspace tools) | `ignore_regions_suppress_changes_in_every_analysis_and_only_there`, `manual_alignment_from_control_points_matches_automatic_alignment`, `rerun_settings_from_viewer_points_and_areas`, `rerun_replaces_unreviewed_and_keeps_reviewed_comparisons`, `reports_state_manual_alignment_and_ignore_areas`; viewer maths in `src/viewer/tools.test.ts`; desktop checked in a real window |
| 17 | Low-resolution coloured images (real-world finding) | `low_resolution_coloured_plans_keep_false_changes_rare` (six degraded synthetic pairs with fills, 72 DPI, JPEG, rotation); real plan scored with `tests/realworld/score.py` (image not in the repository) |
| 18 | PDF layers on and off | `layers_are_listed_with_names_and_defaults`, `hiding_and_showing_layers_changes_rendering_and_geometry`, `files_with_cross_reference_streams_take_the_update`, `choices_that_change_nothing_return_the_same_bytes` (document-import); `hidden_layers_are_left_out_of_the_comparison` (core); `reports_state_manual_alignment_and_ignore_areas` (reports); `state/layers.test.ts` (desktop); checked in the real window on Linux |
| 15 | Malformed files fail safely | `truncated_png_fails_safely`, `garbage_pdf_fails_safely`, `rejects_unknown_bytes` |

## Metrics

Precision, recall and F1 on change regions (a truth change is detected when a
reported change intersects its box inflated by 6 px; a reported change is true
when it intersects any truth box), false positives on no-change pairs, median
localisation error (centre distance), registration error against the exact
transform (median and max over a 9x9 grid), reliability rate, runtime.

## Rules

Never weaken thresholds to pass. Tune on dev seeds (1+) only; report holdout (1000001+).
