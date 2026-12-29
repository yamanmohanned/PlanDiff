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
- PDF text goes through `shaping.rs`: bidi (paragraph direction from the first
  strong character), rustybuzz shaping with optional ligatures off (so Latin
  reads back letter for letter), embedded DejaVu Sans subset (Type0,
  Identity-H, ToUnicode). Wrap user text in `iso()` when it sits next to a
  label. Characters missing from the font print as boxes and are counted in a
  note; never drop text silently.
- ToUnicode: marks keep their own character; right-to-left ligatures store
  their characters reversed (extractors reverse right-to-left runs). Check
  with `pdftotext` after changing shaping.
- Column widths are measured with the embedded font; ids are 16 hex digits and
  digits are the widest glyphs, so test with `chg-0000000000000000`.
- Excel: write text with `write_string*` only; never `write_formula` or the
  generic `write` on user or drawing text.
- History = review events + comments from the records (`review_history`),
  oldest first; the TS mirror is `apps/desktop/src/state/history.ts`.

## Checks

- `validate_pdf` compares the full text of every page with the text the
  records produce, then checks rows; keep both.

`cargo test --release -p plandiff-report`; open a produced PDF and XLSX in an
independent reader (LibreOffice headless conversion works in CI images).
