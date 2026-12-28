use crate::{raster::check_pixels, ImportError, ImportLimits, PageInfo};
use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::content::ops::TypedInstruction;
use hayro::hayro_syntax::page::Rotation;
use hayro::hayro_syntax::{LoadPdfError, Pdf};
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{render, PixmapSettings, RenderCache, RenderSettings};
use plandiff_contracts::PageContentKind;
use plandiff_image::Gray;

pub type PdfPageInfo = PageInfo;

fn open(bytes: &[u8]) -> Result<Pdf, ImportError> {
    Pdf::new(bytes.to_vec()).map_err(|e| match e {
        LoadPdfError::Decryption(_) => ImportError::Encrypted,
        other => ImportError::Malformed(format!("PDF could not be parsed ({other})")),
    })
}

/// Structural inspection used to choose a processing path. Counts drawing
/// operators per page; nothing in the content stream is executed.
pub fn inspect_pdf(bytes: &[u8], limits: &ImportLimits) -> Result<Vec<PageInfo>, ImportError> {
    let pdf = open(bytes)?;
    let pages = pdf.pages();
    if pages.len() > limits.max_pages {
        return Err(ImportError::Malformed(format!("{} pages exceeds the page limit", pages.len())));
    }
    if pages.is_empty() {
        return Err(ImportError::Malformed("PDF has no pages".into()));
    }
    Ok(pages.iter().enumerate().map(|(i, p)| page_info(i, p)).collect())
}

fn page_info(index: usize, page: &hayro::hayro_syntax::page::Page<'_>) -> PageInfo {
    let (w, h) = page.render_dimensions();
    let mut paths = 0u32;
    let mut text = 0u32;
    let mut xobjects = 0u32;
    let mut inline_images = 0u32;
    let mut ops = page.typed_operations();
    while let Some(op) = ops.next() {
        match op {
            TypedInstruction::StrokePath(_)
            | TypedInstruction::CloseAndStrokePath(_)
            | TypedInstruction::FillPathNonZero(_)
            | TypedInstruction::FillPathNonZeroCompatibility(_)
            | TypedInstruction::FillPathEvenOdd(_)
            | TypedInstruction::FillAndStrokeNonZero(_)
            | TypedInstruction::FillAndStrokeEvenOdd(_)
            | TypedInstruction::CloseFillAndStrokeNonZero(_)
            | TypedInstruction::CloseFillAndStrokeEvenOdd(_) => paths = paths.saturating_add(1),
            TypedInstruction::ShowText(_)
            | TypedInstruction::ShowTexts(_)
            | TypedInstruction::NextLineAndShowText(_)
            | TypedInstruction::ShowTextWithParameters(_) => text = text.saturating_add(1),
            TypedInstruction::XObject(_) => xobjects = xobjects.saturating_add(1),
            TypedInstruction::InlineImage(_) => inline_images = inline_images.saturating_add(1),
            _ => {}
        }
    }
    // An XObject may be a form (vector) or an image; a page with only XObjects
    // and no paths is most likely a scanned sheet.
    let has_vector = paths > 0 || text > 0;
    let has_raster = inline_images > 0 || (xobjects > 0 && !has_vector);
    let kind = match (has_vector, has_raster || (xobjects > 0 && has_vector && paths < 4)) {
        (true, false) => PageContentKind::Vector,
        (true, true) => PageContentKind::Mixed,
        (false, true) => PageContentKind::Raster,
        (false, false) if xobjects > 0 => PageContentKind::Raster,
        _ => PageContentKind::Empty,
    };
    PageInfo {
        index: index as u32,
        width: w as f64,
        height: h as f64,
        unit: "pt".into(),
        rotation_deg: match page.rotation() {
            Rotation::None => 0,
            Rotation::Horizontal => 90,
            Rotation::Flipped => 180,
            Rotation::FlippedHorizontal => 270,
        },
        content_kind: kind,
        dpi: None,
        path_operations: paths,
        text_operations: text,
        xobject_operations: xobjects.saturating_add(inline_images),
    }
}

pub(crate) fn render_page(
    bytes: &[u8],
    index: u32,
    dpi: f64,
    limits: &ImportLimits,
) -> Result<(Gray, u32, PageContentKind), ImportError> {
    let pdf = open(bytes)?;
    let pages = pdf.pages();
    let count = pages.len() as u32;
    let page = pages
        .get(index as usize)
        .ok_or(ImportError::PageOutOfRange { requested: index, count })?;
    let info = page_info(index as usize, page);
    let scale = (dpi / 72.0) as f32;
    let (w, h) = page.render_dimensions();
    let (pw, ph) = ((w * scale).ceil() as u64, (h * scale).ceil() as u64);
    check_pixels(pw, ph, limits)?;
    if pw > u16::MAX as u64 || ph > u16::MAX as u64 {
        return Err(ImportError::RasterTooLarge { width: pw, height: ph });
    }
    let cache = RenderCache::new();
    let pixmap = render(
        page,
        &cache,
        &InterpreterSettings::default(),
        &RenderSettings::default(),
        &PixmapSettings {
            x_scale: scale,
            y_scale: scale,
            bg_color: WHITE,
        },
    );
    let (pw, ph) = (pixmap.width() as usize, pixmap.height() as usize);
    let rgba = pixmap.data_as_u8_slice();
    let mut g = Gray::new(pw, ph, 255);
    for i in 0..pw * ph {
        let p = &rgba[i * 4..i * 4 + 4];
        // Premultiplied over a white background: composite onto white.
        let a = p[3] as f32 / 255.0;
        let lum = 0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32;
        g.data[i] = (lum + 255.0 * (1.0 - a)).round().clamp(0.0, 255.0) as u8;
    }
    Ok((g, count, info.content_kind))
}
