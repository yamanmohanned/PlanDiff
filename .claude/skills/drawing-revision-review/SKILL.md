---
name: drawing-revision-review
description: Use when deciding what counts as a meaningful change between drawing revisions, designing fixtures, wording UI/report text about changes, or reviewing classification rules.
---

# Drawing revision review

## Purpose and activation
Use when a task touches *what* PlanDiff should report: change categories,
fixtures, review states, report wording, or suppression of presentation noise.

## Procedure
1. Separate **design changes** (geometry, openings, dimensions, labels, notes,
   symbols, revision letter) from **presentation changes** (DPI, page rotation,
   plot origin shift, line weight, anti-aliasing, scan noise, paper tone,
   cropping). Only design changes become `ChangeRecord`s.
2. When evidence is ambiguous, keep the record and add an uncertainty note;
   never invent a semantic label (e.g. "wall moved") without evidence.
3. Treat content outside the common area of both sheets as *not compared*,
   never as removed.
4. Machine detections start as `Pending`; only a reviewer changes state.
   Confidence is heuristic and must be labelled as such.
5. Wording: "Automated comparison supports professional review; it does not
   replace engineering verification." Never claim code compliance or safety.

## Terminology
Sheet, drawing number, revision (P01/C01/A/B), title block, revision cloud,
revision register, transmittal, RFI, change order, partition vs exterior wall,
grid line and bubble, dimension string, room label.

## References
- Bluebeam Revu support: Compare Documents vs Overlay Pages (public docs).
- Autodesk AutoCAD help: DWG Compare and its limitations (public docs).
- `docs/DOMAIN_KNOWLEDGE.md`.

## Common failure modes
- Reporting line-weight or DPI changes as modifications (use tolerance and
  significance, see `raster-change-detection`).
- Pairing unrelated sheets from the same title-block template: the frame aligns
  and everything inside differs. PlanDiff warns when > 30% of content differs.
- Reporting a moved element as unrelated add + remove without linking them.

## Validation
`cargo run --release -p plandiff-cli -- eval --split dev` must show 0 false
positives on the presentation-only scenarios.

## Example tasks
- Add a synthetic "door swing changed" edit with exact truth box.
- Decide whether a changed revision triangle is a reportable change (yes: it is
  sheet content; reviewers may dismiss it).
