# Project file format (`.plandiff`)

Implemented in `crates/project-format` (`plandiff-project`). Format version 1.

## What a project holds

| Brief item (section 23) | Where it is stored |
|---|---|
| Source documents | `sources`: the exact bytes that were compared, keyed by SHA-256 and re-verified on every open |
| Revision metadata | `SourceRef` inside each result (file name, format, page index and count, raster size, DPI, content kind) and the revision labels on each record |
| Sheet associations | Each comparison names its original and revised document by SHA-256 and page (indexed columns plus the result) |
| Registration transformations | `ComparisonResult.registration` (forward and inverse transform, method, quality, residuals) |
| Comparison settings | `ComparisonResult.settings` |
| Detection evidence | Change records with measurements, `evidence_methods` and verbatim text; evidence rasters are rebuilt from the embedded documents on reopen (not stored) |
| Change records, review history | `ComparisonResult.changes` with status, history events and comments |
| Report settings | `meta.report_settings` (author, include dismissed changes, default format) |
| Engine versions | Per comparison (`engine_version`, `schema_version`) and per project (`created_with_engine`, `saved_with_engine`) |

## Layout

SQLite 3 database (bundled SQLite 3.55.0 via `rusqlite` 0.44), `STRICT` tables:

- `meta(key, value)`: `meta` (JSON `ProjectMeta`), `meta_sha256`, `report_settings` (JSON), `format_version`.
- `sources(sha256 PK, file_name, byte_size, bytes BLOB)`.
- `comparisons(comparison_id PK, position, original_sha256 FK, original_page, revised_sha256 FK, revised_page, schema_version, engine_version, result_json, result_sha256)`.

`PRAGMA application_id = 0x504C4446` ("PLDF") identifies the file;
`PRAGMA user_version` holds the format version.

## Save

1. Check references (every comparison's documents embedded, checksums match, no duplicates).
2. Write a new database to a hidden temporary file in the target directory, in one transaction; `journal_mode = DELETE`.
3. `fsync` the temporary file, then open it again exactly as a user open would (all checks below).
4. Copy the current file to `<name>.bak` (via its own temporary file and rename).
5. Rename the temporary file over the target (atomic replace on Windows and Unix), `fsync` the directory on Unix.

Any failure removes the temporary file and leaves the previous project untouched.
`save_with_hook` injects failures after steps 2, 3 and 4 in tests.

## Open

Read-only connection, `trusted_schema = OFF`, size limit 2 GiB. Checks in order:
SQLite header, `application_id`, format version (newer is refused before
anything else is read), `PRAGMA integrity_check`, metadata digest, each
document's size and SHA-256, each comparison's SHA-256 digest and agreement with
its index columns, result schema (newer refused), references.

If the file fails a check and `<name>.bak` exists and passes, the backup is
opened and the user is told the file was damaged; the damaged file is left in
place. Opening never writes to the file.

## Versioning

- **Format version.** `migrations::read` dispatches on `user_version`. Format 1
  is the first; a future format adds a reader and keeps the old ones, and the
  next save writes the newest format.
- **Result schema.** Results saved with schema 1 (before vector and text
  comparison) are upgraded on load: new fields take their serde defaults,
  review state is untouched, and the user is told to re-run for vector and text
  evidence.
- **Engine version.** A different engine version is reported, never hidden, and
  the stored `engine_version` is kept.

## Desktop behaviour

- Every completed comparison joins the open project with both documents
  embedded; a cancelled one adds nothing.
- Re-running a comparison that already has review work keeps the saved records
  (decisions are never dropped or re-attached by a re-run).
- Reopen rebuilds evidence from the embedded documents with the stored
  settings. The saved records and decisions stay authoritative; if the rebuilt
  detections differ (engine change) the user is told.
- Autosave every 20 s while there are unsaved changes, to
  `<app local data>/recovery/<project id>.plandiff` (same atomic save) plus a
  small JSON entry. The user's own file is never written by autosave.
- On start, recovery entries from a session that ended without saving are
  offered (Recover, Discard, Not now). Saving or "Don't save" removes them.
- Closing, opening another project or starting a new one with unsaved changes
  asks Save / Don't save / Cancel.
