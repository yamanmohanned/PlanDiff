# Domain knowledge (working notes)

Applied in fixtures, tolerances and UI wording. Not an engineering authority.

- **Sheets and revisions.** A drawing (sheet) is identified by a drawing number
  (e.g. A-101) and revision code (P01, C02, or letters A, B, C). Title blocks
  carry project, sheet number, scale, revision and date. Revision clouds and a
  revision table/triangle mark changed areas; they are often incomplete, which
  is why automated comparison is valuable.
- **Typical revision changes.** Moved or added partitions, changed openings
  (doors/windows), changed dimensions and levels, room renaming, added notes,
  changed specifications, added equipment symbols, updated grids.
- **Presentation-only differences** that must not be reported: export DPI,
  page rotation (portrait/landscape), shifts from different plot origins, line
  weight/plot style changes, anti-aliasing, scan noise, paper tone, JPEG
  artefacts, cropping.
- **Line conventions.** Exterior walls are drawn heavier than partitions;
  dimension, grid and hatch lines are thin (0.13 to 0.25 mm). A thin-line change
  can be meaningful (e.g. a moved grid line), so tolerance must stay below the
  stroke spacing of annotation.
- **Scale.** At 1:100, 1 mm on paper is 100 mm in reality; at 150 DPI one pixel is
  0.17 mm on paper, i.e. 17 mm on site at 1:100. The default tolerance of
  1.5 px (0.25 mm on paper) is therefore below typical construction tolerances
  on plans but above plotting noise.
- **Dimensions.** A changed dimension *string* is not proof of a changed
  geometry, and vice versa. PlanDiff reports the visual change; it never claims
  that a written dimension is geometrically correct.
- **Review workflow.** Revisions arrive via transmittals, are logged in a
  drawing register, reviewed (often with comments / RFIs), and changes are
  accepted, rejected or clarified. PlanDiff mirrors this with review states
  Pending, Confirmed, Dismissed, Requires clarification and Resolved.
- **Structural and MEP sheets** use grids, column marks, beam tags, electrical
  and plumbing symbols. Current detection is discipline-agnostic (raster);
  discipline-aware semantics are a later, optional milestone (M6).
