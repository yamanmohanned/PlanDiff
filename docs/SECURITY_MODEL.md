# Security model

Engineering drawings can be confidential. PlanDiff is local-first.

## Controls in place

- **No network.** The engine and app make no network requests; no telemetry.
  CSP restricts the webview to its own assets and IPC
  (`default-src 'self'; connect-src ipc: http://ipc.localhost`).
- **Minimal Tauri capabilities.** `core:default`, `dialog:allow-open`,
  `dialog:allow-save`. No filesystem, shell, HTTP or opener plugins. Files are
  read only by Rust commands, from paths the user chose in a native dialog or
  dropped on the window. `freezePrototype` is enabled.
- **Safe parsing.** Format detected by magic bytes. Limits before decoding:
  512 MB file size, 2000 pages, 160 MP raster, 32000 px per side, PDF render size
  within 65535 px. Decoders run behind `catch_unwind`; damaged files return
  `Malformed`. Tests cover truncated PNG and garbage PDF.
- **Native content extraction.** Geometry and text are read through hayro's
  interpreter with a custom device that only records path segments and glyph
  positions (capped at 4 million segments). Extracted text is compared as data
  and shown verbatim in the UI as plain text (React escapes it; it is never
  interpreted as markup or instructions).
- **No active content.** PDFs are only rasterised by hayro (pure Rust,
  `forbid(unsafe_code)`); JavaScript, actions, links, forms and embedded files
  are never executed or extracted. Encrypted PDFs are rejected.
- **Untrusted text.** Document text and metadata are data, never instructions.
- **Report safety.** CSV fields are quoted and cells starting with `= + - @` are
  prefixed to prevent spreadsheet formula injection. Report paths are chosen by
  the user; writes are atomic (temp file + rename).
- **Logging.** Reports contain file names, never full local paths.

## Pending

Dependency vulnerability scanning in CI (`cargo audit`, `pnpm audit`), SBOM
generation (CycloneDX), fuzzing of import paths (`cargo fuzz`), memory caps for
very large drawing sets, signed updates (Tauri updater with minisign keys held
offline), code signing of Windows binaries. Licensing keys (M10) must never be
embedded in distributed software.
