---
name: report-engineering
description: Use when changing PlanDiff report output (crates/report-engine PDF/Excel, application-core CSV/JSON) or the review history, or adding a report format.
---

# Report engineering

Reports are generated from `ComparisonResult.changes` only (never UI state)
and every format has a validator that reads the produced bytes back.

## Rules

- A new format needs `to_X` and `validate_X`, and the desktop `export_report`
  must run the validator and refuse to write on failure.
- Validators must fail on: a missing record, an extra record, a different
  status, moved geometry (Excel exact numbers). Add a negative test for each.
- Numbers are 1-based positions in the full comparison, unchanged when
  dismissed changes are left out (`report_records`).
- PDF: one show-text run per table cell line; a row's cells share a baseline.
  The validator matches the id run, then the row's runs by baseline. Keep the
  category and status columns wide enough for every label on one line
  (`category_and_status_labels_fit_their_pdf_columns`); a wrapped label broke
  validation when first written.
- PDF text is WinAnsi with standard Helvetica. Characters outside it become
  `?` and the report prints a note. Do not silently drop text.
- Excel: write text with `write_string*` only; never `write_formula` or the
  generic `write` on user or drawing text.
- History = review events + comments from the records (`review_history`),
  oldest first; the TS mirror is `apps/desktop/src/state/history.ts`.

## Checks

`cargo test --release -p plandiff-report`; open a produced PDF and XLSX in an
independent reader (LibreOffice headless conversion works in CI images).
