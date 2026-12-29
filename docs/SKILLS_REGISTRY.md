# Skills registry

## Repository-local skills (authored here)

| Skill | Path | Version | Licence | Status | Verification evidence |
|---|---|---|---|---|---|
| drawing-revision-review | `.claude/skills/drawing-revision-review/SKILL.md` | 0.1 | Proprietary | Active | Shaped fixtures (presentation vs design edits) and the "unrelated sheet" warning; eval shows 0 FP on presentation-only scenarios |
| drawing-registration | `.claude/skills/drawing-registration/SKILL.md` | 0.1 | Proprietary | Active | Captures the point-to-line ICP and pixel-index fixes that took quarter-turn reliability from 67% to 100% (dev) |
| raster-change-detection | `.claude/skills/raster-change-detection/SKILL.md` | 0.1 | Proprietary | Active | Captures tolerance/significance tuning; mandatory scenario tests pass |
| vector-text-comparison | `.claude/skills/vector-text-comparison/SKILL.md` | 0.1 | Proprietary | Active | Captures the coincident-segment width rule and painting-order lesson that took the rewritten-PDF scenario from 45 false changes to 0 (dev) |
| project-persistence | `.claude/skills/project-persistence/SKILL.md` | 0.1 | Proprietary | Active | Captures the float round-trip finding and the save/verify/rename order; 15 persistence tests including injected failures |
| report-engineering | `.claude/skills/report-engineering/SKILL.md` | 0.1 | Proprietary | Active | Captures the read-back validation design and the column-width finding (wrapped category labels broke row validation until columns were sized to fit every label) and the Arabic text-map fix found with poppler; 20 report tests |
| workspace-tools | `.claude/skills/workspace-tools/SKILL.md` | 0.1 | Proprietary | Active | Captures the coordinate convention for picked alignment points (aligned view mapped back through the current alignment) and the re-run placement rule that keeps review decisions; 5 engine tests and 14 viewer tests |
| sheet-matching | `.claude/skills/sheet-matching/SKILL.md` | 0.1 | Proprietary | Active | Captures the finding that shared frames made unrelated sheets score up to 0.6 until per-set shared ink was removed, and that a revised set with another margin needs per-set (not joint) removal; 8 tests and a 400-page benchmark |
| tauri-desktop-security | `.claude/skills/tauri-desktop-security/SKILL.md` | 0.1 | Proprietary | Active | Capabilities limited to core + open/save dialogs; CSP; atomic export |

## Environment inventory (inspected, not installed into the repo)

The session environment offered general-purpose skills (e.g. Tauri testing,
frontend design, engineering code review, PDF tooling). None were installed
into this repository and none were loaded during this session, so none are
claimed as used. No external skills were downloaded.

## Gaps (to author when the work starts)

Vector PDF/DXF geometry comparison, OCR and text diff, Windows packaging and signing, licensing, visual regression testing.
