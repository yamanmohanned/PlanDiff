---
name: sheet-matching
description: Use when changing how PlanDiff pairs the sheets of two drawing sets (crates/sheet-matching), the set fixtures, or the Drawing sets panel.
---

# Sheet matching

## Rules

- Never pair silently below `ACCEPT`; weak, contested and appearance-only
  pairs carry `needs_review` and a plain reason.
- Remove what a set's sheets share (per-set median ink) before comparing
  appearance; one set's frame must not make all its sheets look alike.
- Different sheet numbers rule a pair out in both passes.
- Pair over the whole set (assignment), not page by page.
- New heuristics need a test in `tests.rs` and a run of
  `cargo test --release -p plandiff-sheets benchmark -- --ignored --nocapture`;
  record the numbers in `docs/BENCHMARKS.md`.
- Synthetic sheets differ more than real ones; do not tune thresholds to them
  alone. Look-alike sheets (typical floors) are the hard case.
