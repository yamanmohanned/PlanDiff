# Licence audit

Snapshot taken from `cargo metadata --locked` and `pnpm licenses list --prod`
on the commit that added this file. Re-run before every release; this is not a
legal opinion.

## Direct dependencies chosen deliberately

| Component | Version | Licence | Why |
|---|---|---|---|
| hayro (+ hayro-*) | 0.10 | Apache-2.0 OR MIT | Pure-Rust PDF rasteriser, `forbid(unsafe_code)`, ~10M downloads; avoids AGPL MuPDF and native PDFium packaging |
| image | 0.25 | MIT OR Apache-2.0 | PNG/JPEG/TIFF decoding with allocation limits |
| rustfft | 6.4 | MIT OR Apache-2.0 | FFT for Fourier-Mellin and phase correlation |
| rayon | 1.12 | MIT OR Apache-2.0 | Data-parallel distance transforms, morphology, warping |
| tiny-skia | 0.11 | BSD-3-Clause | Anti-aliased rasteriser for synthetic fixtures only |
| sha2, hex | 0.10 / 0.4 | MIT OR Apache-2.0 | Content hashes and stable ids |
| serde, serde_json, thiserror, clap | 1 / 1 / 2 / 4 | MIT OR Apache-2.0 | Serialisation, errors, CLI |
| rand, rand_chacha | 0.8 / 0.3 | MIT OR Apache-2.0 | Seeded fixtures (not used in the shipped engine) |
| rusqlite (bundles SQLite 3.55.0 via libsqlite3-sys) | 0.44 / 0.41 | MIT; SQLite itself is public domain | Project file (M8); bundled so no system SQLite is needed on Windows |
| pdf-writer | 0.16 | MIT OR Apache-2.0 | PDF report writer (typst project); standard fonts only, no native code |
| rust_xlsxwriter | 0.107 | MIT OR Apache-2.0 | Excel report writer |
| calamine | 0.41 | MIT | Reads Excel reports back for validation |
| rustybuzz | 0.20 | MIT | OpenType shaping (Arabic joining, marks, ligatures) for PDF report text |
| unicode-bidi | 0.3 | MIT OR Apache-2.0 | Unicode Bidirectional Algorithm (right-to-left order) for PDF report text |
| subsetter | 0.2 | MIT OR Apache-2.0 | Font subsetting so reports embed only the glyphs they use (typst project) |
| DejaVu Sans, DejaVu Sans Bold (fonts) | 2.37 | Bitstream Vera licence; DejaVu changes public domain | Embedded in PDF reports; copied from Debian `fonts-dejavu-core` 2.37-8, SHA-256 in `crates/report-engine/fonts/README.md`; licence text in `fonts/LICENSE-DejaVu.txt`. Permits embedding and redistribution; the names "Bitstream" and "Vera" must not be used for modified fonts (subsets keep the DejaVu name, which is allowed) |
| tauri, tauri-build, tauri-plugin-dialog | 2.x | Apache-2.0 OR MIT | Desktop shell |
| react, react-dom, zustand | 19.3 / 5.1 | MIT | UI |
| @tauri-apps/api, plugin-dialog | 2.x | Apache-2.0 OR MIT | IPC bindings |

## Whole Rust dependency tree (536 registry crates incl. build tools, after Arabic PDF text)

Permissive except the following, which need attention:

| Crate | Licence | Pulled in by | Assessment |
|---|---|---|---|
| cssparser, cssparser-macros, selectors, dtoa-short | MPL-2.0 | Tauri build tooling / HTML parsing (kuchikiki) | File-level copyleft; acceptable when unmodified and source offer for those files is honoured; verify whether they end up in the shipped binary |
| option-ext | MPL-2.0 | `dirs` (via Tauri) | Same as above |
| r-efi | MIT OR Apache-2.0 OR LGPL-2.1+ | `getrandom` (UEFI targets only) | Choose MIT; not compiled for Windows/Linux desktop |

No GPL/AGPL dependency. Third-party notices must be generated for the
installer (pending: `cargo about` or equivalent, `pnpm licenses`).

## Not adopted

MuPDF (AGPL), Poppler (GPL), OpenCV (Apache-2.0, but heavy native packaging;
deferred until a feature needs it), ONNX models (none needed yet).
