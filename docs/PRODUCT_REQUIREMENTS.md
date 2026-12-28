# Product requirements

PlanDiff helps engineering professionals find, understand, review and document
changes between revisions of a drawing. Scope is strictly drawing revision
comparison and review: no CAD authoring, BIM, project management or analysis.

## Users and jobs

| User | Job to be done |
|---|---|
| Architect / design lead | See what changed between issued revisions before re-issuing or approving |
| Engineer (structural, MEP) | Check that a revised architectural sheet does not affect their design |
| Contractor / site engineer | Confirm what changed on a newly received revision before building from it |
| CAD technician / document controller | Verify that revision clouds and the revision register cover every change |
| Consultant / reviewer | Produce a traceable list of changes with comments for RFIs or change orders |

## Market observations (public documentation only)

- Bluebeam Revu offers *Compare Documents* (differences marked as clouds in a new
  `_Diff` PDF, listed in the markups list; page, auto or 3-point manual alignment;
  region selection; works on scanned PDFs) and *Overlay Pages* (layers in
  distinct colours). Source: Bluebeam support article "Compare original PDFs
  with their revisions".
- AutoCAD DWG Compare colours objects unique to each drawing, groups nearby
  differences into change sets with revision clouds, and navigates change sets
  with next/previous. It works on DWG objects and lists unsupported object
  types (images, point clouds, underlays, etc.). Source: Autodesk help,
  "To Work With Comparing Drawings" and "DWG Compare Limitations".
- Draftable and construction platforms (e.g. Procore Drawings compare) offer
  PDF/drawing comparison; we did not verify their algorithms.

Opportunities we target: explicit registration quality with residuals instead
of silent auto-align; reliability verdicts that stop untrustworthy results from
looking authoritative; tolerance that suppresses presentation-only noise while
keeping thin-line changes; move candidates instead of add/remove pairs; a
review workflow whose exports are traceable to evidence; local-only processing.

## Functional requirements (by milestone)

| ID | Requirement | Milestone | State |
|---|---|---|---|
| FR-1 | Import PDF (vector/scanned/mixed), PNG, JPEG, TIFF; page selection | M2 | Done (DXF, SVG pending) |
| FR-2 | Content-hash every source; never modify sources | M2 | Done |
| FR-3 | Automatic similarity registration with residuals and quality verdict | M3 | Done |
| FR-4 | Manual alignment from control points | M3 | Engine + CLI done; UI pending |
| FR-5 | Raster comparison robust to DPI, rotation, shift, line weight, noise | M4 | Done (see BENCHMARKS) |
| FR-6 | Coverage-aware: outside common area is never "removed" | M4 | Done |
| FR-7 | Overlay, side-by-side, swipe, blink, original, revised, changes, heatmap | M4/M7 | Done (magnifier pending) |
| FR-8 | Change list, filters, search, keyboard navigation, focus on click | M4/M7 | Done |
| FR-9 | Review states, comments, reviewer name, history | M8 | In-memory only (persistence pending) |
| FR-10 | JSON and CSV export from authoritative records | M8 | Done; PDF/XLSX pending |
| FR-11 | Vector, text and dimension comparison; change fusion | M5 | Done for vector PDFs (DXF, OCR pending) |
| FR-12 | Drawing sets: sheet matching, added/removed/reordered sheets | M5+ | Not started |
| FR-13 | Project format with autosave, recovery, migrations | M8 | Not started |
| FR-14 | Licensing (trial/professional/studio), Windows installer | M10 | Not started |

## Non-functional requirements

- Local-first: no uploads, no telemetry, no cloud inference.
- Responsiveness: comparison runs off the UI thread with progress and cancel.
- Honesty: uncertainty is explicit; confidence is labelled heuristic; unreliable
  alignment produces non-authoritative results with a warning.
- Accessibility: every category has a glyph and dash pattern, not only colour;
  keyboard navigation for review.
