# Security model

Engineering drawings can be confidential. PlanDiff is local-first.

## Controls in place

- **No network.** The engine and app make no network requests; no telemetry.
  CSP restricts the webview to its own assets and IPC
  (`default-src 'self'; connect-src ipc: http://ipc.localhost`).
- **Minimal Tauri capabilities.** `core:default`, `dialog:allow-open`,
  `dialog:allow-save`, `core:window:allow-set-title`. No filesystem, shell, HTTP or opener plugins. Files are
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
  prefixed to prevent spreadsheet formula injection. Excel reports write all
  text as text cells (no formulas; a test checks every sheet). PDF reports
  contain no JavaScript, links, forms or embedded files. Report fonts are
  bundled in the binary (checksums recorded), never loaded from the system. Report paths are chosen by
  the user; writes are atomic (temp file + rename).
- **Logging.** Reports contain file names, never full local paths.
- **Project files are untrusted input.** Opened read-only with
  `trusted_schema = OFF` (no schema-defined code runs), a 2 GiB size limit, an
  `application_id` check before anything else, `integrity_check`, SHA-256 on
  every embedded document and comparison, and strict deserialisation. Embedded
  documents go through the same import limits as files on disk. Newer formats
  are refused without writing. SQLite extensions are not loaded.
- **Project writes.** Atomic (temporary file, verification, rename) with a
  `.bak` of the previous save. Recovery files live in the app's local data
  folder and are named only by validated project ids.
- **Project contents.** A project embeds the compared documents and contains
  reviewer names and comments. Sharing a project shares the drawings. Project
  files are not encrypted.

## Pending

Dependency vulnerability scanning in CI (`cargo audit`, `pnpm audit`), SBOM
generation (CycloneDX), fuzzing of import paths (`cargo fuzz`), memory caps for
very large drawing sets, signed updates (Tauri updater with minisign keys held
offline), code signing of Windows binaries. Licensing keys (M10) must never be
embedded in distributed software.
