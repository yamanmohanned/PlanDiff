//! Document import.
//!
//! Security posture (see `docs/SECURITY_MODEL.md`):
//! * the format is detected from magic bytes, never from the file extension;
//! * file size, page count and raster pixel counts are bounded before decoding;
//! * decoders run behind `catch_unwind` so a malformed file yields an error, not a crash;
//! * PDF content is only rasterized: scripts, actions, links and embedded files are ignored.

mod layers;
mod pdf;
mod pdf_content;
mod raster;

use plandiff_contracts::{sha256_hex, PageContentKind, SourceFormat, SourceRef};
use plandiff_image::Gray;
use serde::{Deserialize, Serialize};
use std::path::Path;

pub use layers::{LayerChoice, PdfLayer, MAX_LAYERS};
pub use pdf::{inspect_pdf, PdfPageInfo};
pub use pdf_content::{extract_page_content, PageContent, Segment, TextGlyph};

/// Hard limits applied before any decoding work.
#[derive(Debug, Clone, Copy)]
pub struct ImportLimits {
    pub max_file_bytes: u64,
    pub max_pages: usize,
    /// Upper bound on width*height of any decoded or rendered raster.
    pub max_pixels: u64,
    pub max_dimension: u32,
}

impl Default for ImportLimits {
    fn default() -> Self {
        Self {
            max_file_bytes: 512 * 1024 * 1024,
            max_pages: 2000,
            // A0 at 300 DPI is ~9933 x 14043 = 139.5 MP.
            max_pixels: 160_000_000,
            max_dimension: 32_000,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("could not read file: {0}")]
    Io(#[from] std::io::Error),
    #[error("unsupported or unrecognised file format")]
    UnsupportedFormat,
    #[error("file is {size} bytes, above the {limit}-byte import limit")]
    TooLarge { size: u64, limit: u64 },
    #[error("page {requested} does not exist (document has {count} pages)")]
    PageOutOfRange { requested: u32, count: u32 },
    #[error("raster of {width}x{height} exceeds the configured pixel limit")]
    RasterTooLarge { width: u64, height: u64 },
    #[error("the file is damaged or malformed: {0}")]
    Malformed(String),
    #[error("encrypted PDFs that require a password are not supported")]
    Encrypted,
}

/// Lightweight description of a document, produced without rasterizing pages.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocumentInfo {
    pub file_name: String,
    pub sha256: String,
    pub format: SourceFormat,
    pub byte_size: u64,
    pub pages: Vec<PageInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PageInfo {
    pub index: u32,
    /// Physical page size in PDF points (1/72 in) for PDFs, pixels for rasters.
    pub width: f64,
    pub height: f64,
    pub unit: String,
    pub rotation_deg: u32,
    pub content_kind: PageContentKind,
    pub dpi: Option<f64>,
    pub path_operations: u32,
    pub text_operations: u32,
    pub xobject_operations: u32,
}

/// A page rasterized for comparison, with its immutable source identity.
#[derive(Debug, Clone)]
pub struct ImportedPage {
    pub source: SourceRef,
    pub raster: Gray,
    /// How much the raster was enlarged from the file's own pixels (1.0 when
    /// it was not, and for PDF pages, which are rendered at the requested DPI).
    /// A 72 DPI image read at 150 DPI is enlarged about 2.08 times.
    pub enlargement: f64,
}

pub fn detect_format(bytes: &[u8]) -> Option<SourceFormat> {
    if bytes.len() >= 5 && (&bytes[..5] == b"%PDF-" || find_pdf_header(bytes)) {
        return Some(SourceFormat::Pdf);
    }
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Some(SourceFormat::Png);
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some(SourceFormat::Jpeg);
    }
    if bytes.starts_with(b"II*\0") || bytes.starts_with(b"MM\0*") {
        return Some(SourceFormat::Tiff);
    }
    None
}

/// PDF readers accept a header within the first 1024 bytes.
fn find_pdf_header(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(1024)];
    head.windows(5).any(|w| w == b"%PDF-")
}

fn file_name_of(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "document".into())
}

fn read_bounded(path: &Path, limits: &ImportLimits) -> Result<Vec<u8>, ImportError> {
    let size = std::fs::metadata(path)?.len();
    if size > limits.max_file_bytes {
        return Err(ImportError::TooLarge {
            size,
            limit: limits.max_file_bytes,
        });
    }
    Ok(std::fs::read(path)?)
}

/// A small PDF with "WALLS", "FURNITURE" and "NOTES" layers, the furniture
/// moved right by `furniture_shift` points (for tests in other crates).
#[doc(hidden)]
pub fn layers_test_pdf(furniture_shift: f32) -> Vec<u8> {
    layers::layered_test_pdf(false, furniture_shift)
}

/// The layers a PDF declares (empty for other formats and PDFs without layers).
pub fn list_layers(bytes: &[u8]) -> Result<Vec<PdfLayer>, ImportError> {
    if detect_format(bytes) != Some(SourceFormat::Pdf) {
        return Ok(Vec::new());
    }
    guarded(|| layers::list_layers(bytes))
}

/// Bytes to render with layer choices applied (unchanged for other formats,
/// for no choices, or when the choices match the file's defaults).
pub fn apply_layer_choices<'a>(bytes: &'a [u8], choices: &[LayerChoice]) -> Result<std::borrow::Cow<'a, [u8]>, ImportError> {
    if choices.is_empty() || detect_format(bytes) != Some(SourceFormat::Pdf) {
        return Ok(std::borrow::Cow::Borrowed(bytes));
    }
    guarded(|| layers::apply_layer_choices(bytes, choices))
}

/// Run a decoder, turning panics inside third-party parsers into `Malformed`.
pub(crate) fn guarded<T>(f: impl FnOnce() -> Result<T, ImportError>) -> Result<T, ImportError> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(r) => r,
        Err(_) => Err(ImportError::Malformed("decoder failed on this file".into())),
    }
}

pub fn inspect_file(path: &Path, limits: &ImportLimits) -> Result<DocumentInfo, ImportError> {
    let bytes = read_bounded(path, limits)?;
    inspect_bytes(&bytes, &file_name_of(path), limits)
}

pub fn inspect_bytes(bytes: &[u8], file_name: &str, limits: &ImportLimits) -> Result<DocumentInfo, ImportError> {
    let format = detect_format(bytes).ok_or(ImportError::UnsupportedFormat)?;
    let pages = match format {
        SourceFormat::Pdf => guarded(|| pdf::inspect_pdf(bytes, limits))?,
        _ => vec![guarded(|| raster::inspect_raster(bytes, format, limits))?],
    };
    Ok(DocumentInfo {
        file_name: file_name.to_string(),
        sha256: sha256_hex(bytes),
        format,
        byte_size: bytes.len() as u64,
        pages,
    })
}

/// Import one page as a greyscale raster at `dpi` (vector sources) or at its
/// native resolution resampled to `dpi` when the raster declares its DPI.
/// Read a file with the import size limit (used when native content is extracted
/// after rasterization).
pub fn read_source(path: &Path, limits: &ImportLimits) -> Result<Vec<u8>, ImportError> {
    read_bounded(path, limits)
}

pub fn import_page(path: &Path, page_index: u32, dpi: f64, limits: &ImportLimits) -> Result<ImportedPage, ImportError> {
    let bytes = read_bounded(path, limits)?;
    import_page_bytes(&bytes, &file_name_of(path), page_index, dpi, limits)
}

pub fn import_page_bytes(
    bytes: &[u8],
    file_name: &str,
    page_index: u32,
    dpi: f64,
    limits: &ImportLimits,
) -> Result<ImportedPage, ImportError> {
    let format = detect_format(bytes).ok_or(ImportError::UnsupportedFormat)?;
    let sha256 = sha256_hex(bytes);
    let mut enlargement = 1.0;
    let (raster, page_count, content_kind, out_dpi) = match format {
        SourceFormat::Pdf => {
            let (g, count, kind) = guarded(|| pdf::render_page(bytes, page_index, dpi, limits))?;
            (g, count, kind, Some(dpi))
        }
        _ => {
            if page_index != 0 {
                return Err(ImportError::PageOutOfRange { requested: page_index, count: 1 });
            }
            let (g, native_dpi) = guarded(|| raster::decode_raster(bytes, format, limits))?;
            match native_dpi {
                Some(n) if n > 10.0 && (n - dpi).abs() / dpi > 0.01 => {
                    enlargement = (dpi / n).max(1.0);
                    let scaled = g.resample(dpi / n);
                    (scaled, 1, PageContentKind::Raster, Some(dpi))
                }
                Some(n) if n > 10.0 => (g, 1, PageContentKind::Raster, Some(n)),
                _ => (g, 1, PageContentKind::Raster, None),
            }
        }
    };
    Ok(ImportedPage {
        source: SourceRef {
            file_name: file_name.to_string(),
            sha256,
            format,
            page_index,
            page_count,
            width_px: raster.w as u32,
            height_px: raster.h as u32,
            dpi: out_dpi,
            content_kind,
        },
        raster,
        enlargement,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_native_text_and_lines() {
        let content = "2 w 100 600 m 200 600 l S BT /F1 12 Tf 100 700 Td (L-1.50) Tj ET";
        let objs = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>".to_string(),
            format!("<< /Length {} >>\nstream\n{}\nendstream", content.len() + 1, content),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_string(),
        ];
        let mut pdf = b"%PDF-1.7\n".to_vec();
        let mut offs = vec![];
        for (i, o) in objs.iter().enumerate() {
            offs.push(pdf.len());
            pdf.extend(format!("{} 0 obj\n{}\nendobj\n", i + 1, o).as_bytes());
        }
        let x = pdf.len();
        pdf.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
        for o in offs {
            pdf.extend(format!("{o:010} 00000 n \n").as_bytes());
        }
        pdf.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n", objs.len() + 1, x).as_bytes());
        let c = extract_page_content(&pdf, 0, 144.0, &ImportLimits::default()).unwrap();
        let text: String = c.glyphs.iter().map(|g| g.text.as_str()).collect();
        assert_eq!(text, "L-1.50");
        let s = c.segments[0];
        // 144 DPI = 2 px per point; y flipped (792 - 600) * 2 = 384.
        assert!((s.a.x - 200.0).abs() < 1e-6 && (s.a.y - 384.0).abs() < 1e-6 && (s.b.x - 400.0).abs() < 1e-6);
        assert!((s.width - 4.0).abs() < 1e-4);
        let g = &c.glyphs[0];
        assert!(g.bbox.y0 < 2.0 * (792.0 - 700.0) && g.bbox.y1 > 2.0 * (792.0 - 700.0) - 1.0, "{g:?}");
        assert!((g.size - 24.0).abs() < 1e-6);
    }

    #[test]
    fn rejects_unknown_bytes() {
        let e = inspect_bytes(b"hello world, not a drawing", "x.pdf", &ImportLimits::default());
        assert!(matches!(e, Err(ImportError::UnsupportedFormat)));
    }

    #[test]
    fn truncated_png_fails_safely() {
        let mut png = Vec::new();
        let img = image::GrayImage::from_pixel(64, 64, image::Luma([200]));
        image::DynamicImage::ImageLuma8(img)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        png.truncate(png.len() / 2);
        let r = import_page_bytes(&png, "t.png", 0, 150.0, &ImportLimits::default());
        assert!(matches!(r, Err(ImportError::Malformed(_))), "{r:?}");
    }

    #[test]
    fn garbage_pdf_fails_safely() {
        let mut bytes = b"%PDF-1.7\n".to_vec();
        bytes.extend((0..4096u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8));
        let r = import_page_bytes(&bytes, "g.pdf", 0, 150.0, &ImportLimits::default());
        assert!(matches!(r, Err(ImportError::Malformed(_)) | Err(ImportError::Encrypted)), "{r:?}");
    }

    #[test]
    fn png_roundtrip_with_dpi() {
        let img = image::GrayImage::from_fn(40, 30, |x, _| image::Luma([if x == 10 { 0 } else { 255 }]));
        let mut png = Vec::new();
        image::DynamicImage::ImageLuma8(img)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let p = import_page_bytes(&png, "a.png", 0, 150.0, &ImportLimits::default()).unwrap();
        assert_eq!((p.raster.w, p.raster.h), (40, 30));
        assert_eq!(p.raster.get(10, 5), 0);
        assert_eq!(p.source.format, SourceFormat::Png);
        assert!(matches!(
            import_page_bytes(&png, "a.png", 1, 150.0, &ImportLimits::default()),
            Err(ImportError::PageOutOfRange { .. })
        ));
    }
}
