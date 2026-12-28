# Design system (VELQOR)

Implemented as CSS custom properties in `apps/desktop/src/styles.css`.

## Principles

Precision over decoration. Graphite surfaces, one restrained blue accent,
colour reserved for meaning (change categories and status). No blur over
drawing content; the only translucent surface is the floating toast. Motion is
short (120 to 220 ms) and purposeful: viewport focus on a change, control
feedback, progress. `prefers-reduced-motion` slows the spinner.

## Tokens

| Token | Dark | Light | Use |
|---|---|---|---|
| `--bg` | #121418 | #eef0f3 | App background |
| `--surface` / `-2` / `-3` | #181b20 / #1e2229 / #252a32 | #fff / #f5f6f8 / #eceef2 | Panels, controls, pressed |
| `--canvas-bg` | #0f1114 | #d9dde3 | Drawing workspace |
| `--border` / `-strong` | #2a2f38 / #3a414d | #dde1e7 / #c5cbd4 | Hairlines |
| `--text` / `-2` / `-3` | #e6e9ef / #a6adbb / #727a89 | #171a1f / #4a5160 / #7a8291 | Text hierarchy |
| `--accent` | #4d8dff | #2f6fe4 | Selection, primary action |

## Change semantics (colour + glyph + dash)

| Category | Colour | Glyph | Canvas outline |
|---|---|---|---|
| Added | green #16a05c | A | solid |
| Removed | red #d63031 | R | dashed 6/4 |
| Modified | amber #e0a100 | M | dotted 2/3 |
| Moved candidate | blue #3d8bfd | V | dash-dot |
| Unchanged | neutral grey | none | none |

## Typography

UI: Inter / Segoe UI Variable / system UI at 13 px; labels 11 px uppercase with
tracking; numbers and ids in a monospace stack. Panels: 272 px left, 340 px right,
44 px toolbar, 26 px status bar.

## Pending (M7)

Resizable/collapsible panels, icon set, magnifier, measurement tool, high-DPI
review on Windows at 125/150/200% scaling, visual regression baselines.
