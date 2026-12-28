use crate::{ImportError, ImportLimits, PageInfo};
use plandiff_contracts::{PageContentKind, SourceFormat};
use plandiff_image::Gray;
use std::io::Cursor;

fn image_format(f: SourceFormat) -> image::ImageFormat {
    match f {
        SourceFormat::Png => image::ImageFormat::Png,
        SourceFormat::Jpeg => image::ImageFormat::Jpeg,
        SourceFormat::Tiff => image::ImageFormat::Tiff,
        SourceFormat::Pdf => unreachable!("PDF is not a raster format"),
    }
}

fn reader<'a>(bytes: &'a [u8], format: SourceFormat, limits: &ImportLimits) -> image::ImageReader<Cursor<&'a [u8]>> {
    let mut r = image::ImageReader::with_format(Cursor::new(bytes), image_format(format));
    let mut l = image::Limits::default();
    l.max_image_width = Some(limits.max_dimension);
    l.max_image_height = Some(limits.max_dimension);
    l.max_alloc = Some(limits.max_pixels * 4);
    r.limits(l);
    r
}

pub(crate) fn inspect_raster(bytes: &[u8], format: SourceFormat, limits: &ImportLimits) -> Result<PageInfo, ImportError> {
    let (w, h) = reader(bytes, format, limits)
        .into_dimensions()
        .map_err(|e| ImportError::Malformed(e.to_string()))?;
    check_pixels(w as u64, h as u64, limits)?;
    Ok(PageInfo {
        index: 0,
        width: w as f64,
        height: h as f64,
        unit: "px".into(),
        rotation_deg: 0,
        content_kind: PageContentKind::Raster,
        dpi: declared_dpi(bytes, format),
        path_operations: 0,
        text_operations: 0,
        xobject_operations: 0,
    })
}

pub(crate) fn check_pixels(w: u64, h: u64, limits: &ImportLimits) -> Result<(), ImportError> {
    if w == 0 || h == 0 || w * h > limits.max_pixels || w > limits.max_dimension as u64 || h > limits.max_dimension as u64 {
        return Err(ImportError::RasterTooLarge { width: w, height: h });
    }
    Ok(())
}

pub(crate) fn decode_raster(bytes: &[u8], format: SourceFormat, limits: &ImportLimits) -> Result<(Gray, Option<f64>), ImportError> {
    let info = inspect_raster(bytes, format, limits)?;
    let img = reader(bytes, format, limits)
        .decode()
        .map_err(|e| ImportError::Malformed(e.to_string()))?;
    Ok((Gray::from_dynamic(&img), info.dpi))
}

/// Resolution declared in the file header (PNG pHYs or JFIF density), if any.
pub(crate) fn declared_dpi(bytes: &[u8], format: SourceFormat) -> Option<f64> {
    match format {
        SourceFormat::Png => png_phys_dpi(bytes),
        SourceFormat::Jpeg => jfif_dpi(bytes),
        _ => None,
    }
}

fn png_phys_dpi(bytes: &[u8]) -> Option<f64> {
    let mut i = 8usize;
    while i + 8 <= bytes.len() {
        let len = u32::from_be_bytes(bytes[i..i + 4].try_into().ok()?) as usize;
        let kind = &bytes[i + 4..i + 8];
        if kind == b"pHYs" && i + 8 + 9 <= bytes.len() {
            let d = &bytes[i + 8..i + 17];
            let ppux = u32::from_be_bytes(d[0..4].try_into().ok()?) as f64;
            if d[8] == 1 && ppux > 0.0 {
                return Some(ppux * 0.0254);
            }
            return None;
        }
        if kind == b"IDAT" || kind == b"IEND" {
            return None;
        }
        i = i.checked_add(12)?.checked_add(len)?;
    }
    None
}

fn jfif_dpi(bytes: &[u8]) -> Option<f64> {
    // SOI, then APP0 "JFIF\0" with units at offset 11 and density at 12..14.
    if bytes.len() < 20 || bytes[2] != 0xFF || bytes[3] != 0xE0 || &bytes[6..11] != b"JFIF\0" {
        return None;
    }
    let units = bytes[13];
    let x = u16::from_be_bytes([bytes[14], bytes[15]]) as f64;
    match units {
        1 if x > 0.0 => Some(x),
        2 if x > 0.0 => Some(x * 2.54),
        _ => None,
    }
}
