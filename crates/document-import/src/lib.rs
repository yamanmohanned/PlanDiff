//! Document import.
//!
//! Security posture (see `docs/SECURITY_MODEL.md`):
//! * the format is detected from magic bytes, never from the file extension;
//! * file size, page count and raster pixel counts are bounded before decoding;
//! * decoders run behind `catch_unwind` so a malformed file yields an error, not a crash;
//! * PDF content is only rasterized: scripts, actions, links and embedded files are ignored.

mod pdf;
mod raster;

use plandiff_contracts::{sha256_hex, PageContentKind, SourceFormat, SourceRef};
use plandiff_image::Gray;
use serde::{Deserialize, Serialize};
use std::path::Path;

pub use pdf::{inspect_pdf, PdfPageInfo};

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
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
