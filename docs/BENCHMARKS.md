# Benchmarks

All numbers below were measured on 2026-12-28 in a cloud Linux container
(4 vCPU Intel Xeon @ 2.80 GHz, 15 GB RAM), release build, engine code of the
commit that added this file. They are **synthetic** results; real-world
validation has not been done (see `KNOWN_LIMITATIONS.md`).

## Real plan, owner-supplied (2026-12-29, Linux container, release build)

One real floor plan: a 500 x 500 px coloured JPEG of an Arabic villa (72 DPI
metadata, light grey and pink room fills, thick walls, Arabic labels), sent by
the owner from a public web page. Not in the repository. Revised copies made
with `tests/realworld/make_revisions.py`: five edits (a new wall, a fixture
area erased, a dimension label pasted over, a patch moved 12 px, a wall segment
over a door opening), plus presentation changes (rotation, shift, 1.3x
rescale, JPEG re-save). Scored with `tests/realworld/score.py`.

| Case | Before (feature/sheet-matching) | After |
|---|---|---|
| Same plan, rotated 0.6 deg, shifted, JPEG 85 | 16 false changes | 0 |
| Same plan, rotated -0.4 deg, 1.3x larger, JPEG 85 | 28 false changes | 0 |
| Edited, re-saved only | 5/5 edits found, 3 false | 5/5, 0 false |
| Edited, rotated and shifted | 5/5 found, 15 false | 5/5, 0 false |
| Edited, rotated and 1.3x larger | 5/5 found, 27 false | 5/5, 0 false |

Registration was reliable in every case (residual 0.00 / 1.00 px). Each
comparison took 0.2 to 0.6 s. Synthetic guard for the same situation
(`low_resolution_coloured_plans_keep_false_changes_rare`, six pairs): 208 false
changes and 20/20 edits found before, 5 false and 13/20 after (missed: single
digits and revision letters about 5 px tall at 72 DPI). The dev and holdout
benchmark tables are unchanged in precision and recall (one scenario reports
one more prediction from a split region).

## Sheet matching (2026-12-29, Linux container, release build)

Synthetic set pairs (`benchmark_random_sets`, seeds 1,000,001+, not used by
the tests): 20 set pairs of 10 sheets; the revised set revises every sheet
(3 changes each), drops one sheet, adds one and is reordered.

| Text | Pairs right | Wrong | Missed | Marked "check" | Removed/added left unmatched | Time |
|---|---|---|---|---|---|---|
| Native PDF text (sheet numbers) | 180 / 180 | 0 | 0 | 0 | 40 / 40 | 400 pages in 2.0 s |
| Outlined text (appearance only) | 180 / 180 | 0 | 0 | 0 | 40 / 40 | 400 pages in 2.0 s |

CLI on a 50-sheet set pair (`plandiff synth-set --sheets 50`): 49 / 49 pairs
right, removed and added sheets unmatched, 1.1 s for 100 pages, with and
without native text. These synthetic sheets differ more from each other than
many real sets do; see `KNOWN_LIMITATIONS.md`.

## Workspace tools re-run (2026-12-29, Linux container, release build)

Re-running a comparison from embedded drawings with changed settings
(`/tmp/rerunbench`, `compare_bytes` + `rerun_settings`):

| Pair | Default | One ignore area | Manual alignment (two pairs) |
|---|---|---|---|
| A1 vector PDF, 4966 x 3507 px | 5.0 s, 6 changes | 4.5 s, 5 changes (none inside the area) | 3.9 s, 6 changes |
| Demo A3 vector PDF, 1753 x 1240 px | 0.74 s, 7 changes | 0.77 s, 6 changes | 0.40 s, 7 changes |

Manual alignment skips automatic registration, hence the shorter time.

## PDF reports with embedded font and shaping (2026-12-29)

Same harness as M8 reports; single runs, release build.

| Comparison | Changes | PDF write | PDF size | PDF validate (full text + rows) |
|---|---|---|---|---|
| A1 vector PDF pair, with sheet image | 6 | 255 ms | 146 KB | 19 ms |
| Demo pair, Arabic comments, with sheet image | 7 | 33 ms | 116 KB | 19 ms |

The size increase over the Helvetica version (80 KB and 49 KB) is the two
embedded font subsets.

## M8 reports (2026-12-28, Linux container, release build)

Single runs of a throwaway harness (not in the repo); each report is validated
after it is written, as the app does.

| Comparison | Changes | PDF write | PDF size | PDF validate | Excel write | Excel size | Excel validate |
|---|---|---|---|---|---|---|---|
| A1 vector PDF pair, with sheet image | 6 | 303 ms | 80 KB | 6 ms | 3 ms | 8 KB | 0.5 ms |
| Demo pair (A3), with sheet image | 7 | 24 ms | 49 KB | 5 ms | 1 ms | 8 KB | 0.3 ms |

Most of the A1 PDF time is resizing the overlay image to 2400 px and
compressing it. The 240-change pagination test (8+ pages) validates in the
test suite.

## M8 project persistence (2026-12-28, Linux container, release build)

Measured by a throwaway harness (not in the repo) calling `plandiff_project::save`
and `open` five times each; median reported. `open` includes every integrity
check (SQLite `integrity_check`, SHA-256 of every document and comparison).

| Project | Comparisons | Changes | Embedded | File | Save | Open + verify |
|---|---|---|---|---|---|---|
| A1 vector PDF pair (M5 benchmark files) | 1 | 6 | 0.1 MB | 0.1 MB | 3 ms | under 1 ms |
| 20 A3 vector PDF pairs | 20 | 122 | 0.8 MB | 1.0 MB | 10 ms | 2 ms |
| 2 x 60 MB embedded documents | 1 | 6 | 120.0 MB | 120.1 MB | 859 ms | 364 ms |

Reopening a comparison in the app also rebuilds its evidence images from the
embedded documents: 4.5 s for the A1 pair (the comparison itself took 4.8 s in
the same run). Rebuilt records were identical to the saved ones.

## M5 (vector, text, fusion): holdout split, reported numbers

Measured 2026-12-28 (evening) on the same container, engine with vector/text
comparison and fusion. Command:
`cargo run --release -p plandiff-cli -- eval --split holdout --pairs 20 --threads 4`
(raw: `tests/benchmarks/2026-12-28-m5-holdout.json`). **Holdout seeds now start
at 1,000,001** (see `DECISIONS.md`), so these pairs differ from the M4 holdout
pairs below and the two tables are not directly comparable row by row.

| Scenario | Data | Pairs | Truth | Pred | Precision | Recall | F1 | FP | Moves flagged | Exact text | Median loc. err (px) | Median reg. err (px) | Max reg. err (px) | Reliable | Flagged | Mean time (ms) |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| identical (self-compare) | Synthetic | 20 | 0 | 0 | 100.0% | n/a | n/a | 0 | - | - | n/a | 0.00 | 0.00 | 100% | 0% | 875 |
| clean changes | Synthetic | 20 | 100 | 111 | 100.0% | 99.0% | 99.5% | 0 | 10/11 | - | 4.3 | 0.00 | 0.00 | 100% | 0% | 1540 |
| DPI 150 vs 200 only | Synthetic | 20 | 0 | 0 | 100.0% | n/a | n/a | 0 | - | - | n/a | 0.18 | 0.26 | 100% | 0% | 2075 |
| rotation + shift only | Synthetic | 20 | 0 | 0 | 100.0% | n/a | n/a | 0 | - | - | n/a | 0.03 | 0.06 | 100% | 65% | 1501 |
| line weight x1.4 only | Synthetic | 20 | 0 | 0 | 100.0% | n/a | n/a | 0 | - | - | n/a | 0.00 | 0.00 | 100% | 0% | 1554 |
| changes + rotation/shift/DPI | Synthetic | 20 | 100 | 106 | 99.1% | 96.0% | 97.5% | 1 | 8/9 | - | 2.2 | 0.08 | 0.14 | 100% | 55% | 2389 |
| changes + 90 deg turn | Synthetic | 20 | 100 | 109 | 100.0% | 97.0% | 98.5% | 0 | 20/20 | - | 3.4 | 0.00 | 0.00 | 100% | 0% | 1803 |
| changes + 25% crop | Synthetic | 20 | 89 | 98 | 100.0% | 97.8% | 98.9% | 0 | 12/12 | - | 2.0 | 0.00 | 0.00 | 100% | 100% | 1408 |
| changes + simulated scan | Degraded | 20 | 100 | 107 | 100.0% | 98.0% | 99.0% | 0 | 16/16 | - | 9.3 | 0.03 | 0.37 | 100% | 100% | 1650 |
| changes, vector PDF (stroked text) | CleanVectorPdf | 20 | 100 | 106 | 100.0% | 100.0% | 100.0% | 0 | 13/14 | - | 0.6 | 0.00 | 0.00 | 100% | 0% | 2114 |
| changes, vector PDF (native text) | CleanVectorPdf | 20 | 100 | 106 | 100.0% | 100.0% | 100.0% | 0 | 15/15 | 46/46 | 3.8 | 0.00 | 0.00 | 100% | 0% | 1844 |
| same geometry, rewritten PDF | CleanVectorPdf | 20 | 0 | 0 | 100.0% | n/a | n/a | 0 | - | - | n/a | 0.00 | 0.00 | 100% | 0% | 1188 |
| unrelated content | Synthetic | 20 | 0 | 1758 | 0.0% | n/a | n/a | 1758 | - | - | n/a | n/a | n/a | 0% | 100% | 1479 |

- **Vector PDFs:** recall 100% with stroked text and with native text, 0 false
  changes; every one of the 46 text edits was reported with the exact new value
  ("Exact text"). The same geometry written differently (reversed, split,
  rectangles as lines) produced 0 changes on 20 pairs.
- **Raster-only inputs (PNG pairs, simulated scans):** precision 99.1 to 100%,
  recall 96.0 to 99.0%. All 12 misses were inspected: every one is a
  single-digit dimension edit (8 -> 6 or 8 -> 9 in ~2 mm text), the known
  raster limitation; vector/text analysis removes it for PDFs.
- Registration is unchanged from M4: worst median error 0.18 px, worst single
  pair 0.37 px.

Dev split for M5 (`--split dev --pairs 10`, used for tuning; raw:
`tests/benchmarks/2026-12-28-m5-dev.json`):

| Scenario | Data | Pairs | Truth | Pred | Precision | Recall | F1 | FP | Moves flagged | Exact text | Median loc. err (px) | Median reg. err (px) | Max reg. err (px) | Reliable | Flagged | Mean time (ms) |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| identical (self-compare) | Synthetic | 10 | 0 | 0 | 100.0% | n/a | n/a | 0 | - | - | n/a | 0.00 | 0.00 | 100% | 0% | 786 |
| clean changes | Synthetic | 10 | 50 | 54 | 100.0% | 98.0% | 99.0% | 0 | 7/7 | - | 2.8 | 0.00 | 0.00 | 100% | 0% | 1503 |
| DPI 150 vs 200 only | Synthetic | 10 | 0 | 0 | 100.0% | n/a | n/a | 0 | - | - | n/a | 0.17 | 0.27 | 100% | 0% | 1991 |
| rotation + shift only | Synthetic | 10 | 0 | 0 | 100.0% | n/a | n/a | 0 | - | - | n/a | 0.02 | 0.05 | 100% | 80% | 1471 |
| line weight x1.4 only | Synthetic | 10 | 0 | 0 | 100.0% | n/a | n/a | 0 | - | - | n/a | 0.00 | 0.00 | 100% | 0% | 1579 |
| changes + rotation/shift/DPI | Synthetic | 10 | 50 | 54 | 100.0% | 100.0% | 100.0% | 0 | 2/4 | - | 1.9 | 0.08 | 0.12 | 100% | 70% | 2362 |
| changes + 90 deg turn | Synthetic | 10 | 50 | 52 | 100.0% | 92.0% | 95.8% | 0 | 6/7 | - | 3.0 | 0.00 | 0.00 | 100% | 0% | 1780 |
| changes + 25% crop | Synthetic | 10 | 45 | 50 | 100.0% | 100.0% | 100.0% | 0 | 6/7 | - | 1.0 | 0.00 | 0.00 | 100% | 100% | 1431 |
| changes + simulated scan | Degraded | 10 | 50 | 57 | 100.0% | 100.0% | 100.0% | 0 | 10/10 | - | 2.7 | 0.03 | 0.07 | 100% | 100% | 1696 |
| changes, vector PDF (stroked text) | CleanVectorPdf | 10 | 50 | 51 | 100.0% | 100.0% | 100.0% | 0 | 6/7 | - | 0.5 | 0.00 | 0.00 | 100% | 0% | 2216 |
| changes, vector PDF (native text) | CleanVectorPdf | 10 | 50 | 54 | 100.0% | 100.0% | 100.0% | 0 | 8/9 | 22/22 | 3.8 | 0.00 | 0.00 | 100% | 0% | 1974 |
| same geometry, rewritten PDF | CleanVectorPdf | 10 | 0 | 0 | 100.0% | n/a | n/a | 0 | - | - | n/a | 0.00 | 0.00 | 100% | 0% | 1186 |
| unrelated content | Synthetic | 10 | 0 | 959 | 0.0% | n/a | n/a | 959 | - | - | n/a | n/a | n/a | 0% | 100% | 1499 |

Dev sweep of raster significance (not adopted): 2.2 px gave no recall gain;
2.0 px produced 239 false changes on DPI-only pairs.

A1 vector PDF pair (4967 x 3508 px at 150 DPI, `plandiff synth --seed 30001
--width 4967 --height 3508`), 3 runs: import 0.25 to 0.27 s, registration
1.5 to 1.7 s, raster comparison 1.6 to 1.8 s, vector + text + fusion 1.2 to 1.4 s,
total 4.8 to 5.1 s; peak RSS 866 MB. All 6 truth changes found by both vector
and raster evidence.

## M4 (raster only): holdout split, seeds 10001+ (superseded)



Command: `cargo run --release -p plandiff-cli -- eval --split holdout --pairs 20 --threads 4`
(raw output: `tests/benchmarks/2026-12-28-holdout.json`). Seeds 10001 and up;
never used for tuning. A4-landscape sheets at 150 DPI (1754 x 1240 px), 5 design
changes per changed pair (walls added/removed/moved, furniture added/removed,
dimension values, room labels, revision letter).

| Scenario | Data | Pairs | Truth | Pred | Precision | Recall | F1 | FP | Moves flagged | Median loc. err (px) | Median reg. err (px) | Max reg. err (px) | Reliable | Flagged | Mean time (ms) |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| identical (self-compare) | Synthetic | 20 | 0 | 0 | 100.0% | n/a | n/a | 0 | - | n/a | 0.00 | 0.00 | 100% | 0% | 1152 |
| clean changes | Synthetic | 20 | 100 | 106 | 100.0% | 97.0% | 98.5% | 0 | 12/12 | 9.2 | 0.00 | 0.00 | 100% | 0% | 2644 |
| DPI 150 vs 200 only | Synthetic | 20 | 0 | 0 | 100.0% | n/a | n/a | 0 | - | n/a | 0.19 | 0.29 | 100% | 0% | 3291 |
| rotation + shift only | Synthetic | 20 | 0 | 0 | 100.0% | n/a | n/a | 0 | - | n/a | 0.03 | 0.07 | 100% | 65% | 2412 |
| line weight x1.4 only | Synthetic | 20 | 0 | 0 | 100.0% | n/a | n/a | 0 | - | n/a | 0.00 | 0.00 | 100% | 0% | 2618 |
| changes + rotation/shift/DPI | Synthetic | 20 | 100 | 109 | 99.1% | 97.0% | 98.0% | 1 | 11/13 | 0.7 | 0.08 | 0.22 | 100% | 55% | 3339 |
| changes + 90 deg turn | Synthetic | 20 | 100 | 106 | 100.0% | 97.0% | 98.5% | 0 | 16/16 | 3.5 | 0.00 | 0.00 | 100% | 0% | 2589 |
| changes + 25% crop | Synthetic | 20 | 89 | 98 | 100.0% | 100.0% | 100.0% | 0 | 11/11 | 0.7 | 0.00 | 0.00 | 100% | 100% | 2121 |
| changes + simulated scan | Degraded | 20 | 100 | 107 | 100.0% | 93.0% | 96.4% | 0 | 20/20 | 10.6 | 0.03 | 0.37 | 100% | 100% | 2622 |
| changes, vector PDF import | CleanVectorPdf | 20 | 100 | 109 | 100.0% | 97.0% | 98.5% | 0 | 18/19 | 3.8 | 0.00 | 0.00 | 100% | 0% | 2700 |
| unrelated content | Synthetic | 20 | 0 | 1785 | 0.0% | n/a | n/a | 1785 | - | n/a | n/a | n/a | 0% | 100% | 2440 |


### Against the M4 targets

| Target (clean, defined fixtures) | Result |
|---|---|
| Precision >= 95% | Met on every scenario with changes (99.1% to 100%) |
| Recall >= 95% | Met on clean (97.0%), transformed (97.0%), 90 deg turn (97.0%), crop (100%), vector PDF (97.0%) |
| Median registration residual <= 1.5 px at 150 DPI | Met: worst scenario median error 0.19 px, worst single pair 0.37 px (against exact truth) |
| Zero false changes on presentation-only pairs | Met: 0 reported changes on 80 identical/DPI/rotation/line-weight pairs |
| Degraded (simulated scan) | Reported separately: precision 100%, recall **93.0%** (below 95%) |

**All 19 missed changes in the holdout run were inspected and every one is a
single-digit edit of a dimension string** (8 -> 6, 8 -> 9, 8 -> 5 in 2 mm text),
where the new glyph's strokes stay within ~2.6 px of the old one at 150 DPI. The
generator happens to write dimension values that all contain an 8 at that
position, which makes this case more frequent than in real drawings. The single false positive is a 2 px wide
sliver along a line in a rotated + rescaled pair. See `KNOWN_LIMITATIONS.md`.

"Unrelated content" pairs (a drawing against a non-drawing raster) are all
flagged Unreliable and non-authoritative; their detections are not counted as
results. "Flagged" counts pairs with any warning (coverage below 90%, content
outside the common area, alignment quality).

"Moves flagged" counts moved walls whose detection includes a Moved (candidate)
record.

## M4 development split

Command: `... eval --split dev --pairs 10` (seeds 1 and up, used for tuning).

| Scenario | Data | Pairs | Truth | Pred | Precision | Recall | F1 | FP | Moves flagged | Median loc. err (px) | Median reg. err (px) | Max reg. err (px) | Reliable | Flagged | Mean time (ms) |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| identical (self-compare) | Synthetic | 10 | 0 | 0 | 100.0% | n/a | n/a | 0 | - | n/a | 0.00 | 0.00 | 100% | 0% | 1162 |
| clean changes | Synthetic | 10 | 50 | 54 | 100.0% | 98.0% | 99.0% | 0 | 7/7 | 2.8 | 0.00 | 0.00 | 100% | 0% | 2508 |
| DPI 150 vs 200 only | Synthetic | 10 | 0 | 0 | 100.0% | n/a | n/a | 0 | - | n/a | 0.17 | 0.27 | 100% | 0% | 3163 |
| rotation + shift only | Synthetic | 10 | 0 | 0 | 100.0% | n/a | n/a | 0 | - | n/a | 0.02 | 0.05 | 100% | 80% | 2505 |
| line weight x1.4 only | Synthetic | 10 | 0 | 0 | 100.0% | n/a | n/a | 0 | - | n/a | 0.00 | 0.00 | 100% | 0% | 2672 |
| changes + rotation/shift/DPI | Synthetic | 10 | 50 | 54 | 100.0% | 100.0% | 100.0% | 0 | 2/4 | 1.9 | 0.08 | 0.12 | 100% | 70% | 3844 |
| changes + 90 deg turn | Synthetic | 10 | 50 | 52 | 100.0% | 92.0% | 95.8% | 0 | 6/7 | 3.0 | 0.00 | 0.00 | 100% | 0% | 2961 |
| changes + 25% crop | Synthetic | 10 | 45 | 50 | 100.0% | 100.0% | 100.0% | 0 | 6/7 | 1.0 | 0.00 | 0.00 | 100% | 100% | 2359 |
| changes + simulated scan | Degraded | 10 | 50 | 57 | 100.0% | 100.0% | 100.0% | 0 | 10/10 | 2.7 | 0.03 | 0.07 | 100% | 100% | 2689 |
| changes, vector PDF import | CleanVectorPdf | 10 | 50 | 55 | 100.0% | 100.0% | 100.0% | 0 | 7/7 | 3.0 | 0.00 | 0.00 | 100% | 0% | 2706 |
| unrelated content | Synthetic | 10 | 0 | 889 | 0.0% | n/a | n/a | 889 | - | n/a | n/a | n/a | 0% | 100% | 2584 |


## M4 performance

Mean time per pair in the tables is wall time with 4 pairs running concurrently
on 4 vCPU (so each pair also competes for the rayon pool); it is not a
single-run latency.

Single runs, A1 sheet at 150 DPI (4967 x 3508 px, 17.4 MP), CLI
`plandiff compare original.pdf revised.pdf` on vector PDFs from
`plandiff synth --seed 30001 --width 4967 --height 3508`:

| Build | Import (2 PDFs) | Registration | Comparison | Total | Peak RSS |
|---|---|---|---|---|---|
| Before parallel primitives (commit 6ebbc2a) | 0.55 s | 10.5 s | 14.3 s | 25.4 s | not measured |
| After (this commit), 3 runs | 0.39 to 0.40 s | 2.37 to 2.72 s | 2.59 to 2.89 s | 5.45 to 6.02 s | 803 MB |

A1 raster pair with presentation change (revised at 200 DPI, 6623 x 4677 px,
rotated 1.3 deg, shifted): registration 2.7 to 2.8 s, comparison 3.8 to 3.9 s,
total 6.6 to 6.7 s; 6 of 6 truth changes detected, 8 records reported.

Primitive timings on the A1 raster, before -> after: ink mask 497 -> 166 ms,
3x3 erosion 630 -> 51 ms, exact distance transform 1666 -> 309 ms, disk dilation
1504 -> 290 ms, warp 416 -> 112 ms.

Not yet measured: A0 sheets, 300 DPI, multi-page sets, p95 latency, viewport
frame rate. There is no documented reference machine yet; the container above is
not one.
