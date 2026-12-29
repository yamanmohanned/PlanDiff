//! Excel workbook report: Summary, Changes and Review history sheets.
//! Text is always written as text cells (never formulas), so drawing text
//! and comments cannot run as spreadsheet formulas.

use crate::{format_utc, report_records, review_history, status_label, HistoryAction, ReportContext, STATUSES};
use calamine::{open_workbook_from_rs, Data, Reader, Xlsx};
use plandiff_contracts::{ComparisonResult, DetectionMethod, RecordOrigin, ENGINE_VERSION};
use rust_xlsxwriter::{Format, Workbook, Worksheet, XlsxError};
use std::io::Cursor;

pub const CHANGE_COLUMNS: [&str; 22] = [
    "Number",
    "ID",
    "Category",
    "Review status",
    "Origin",
    "Confidence",
    "Revised x0",
    "Revised y0",
    "Revised x1",
    "Revised y1",
    "Original x0",
    "Original y0",
    "Original x1",
    "Original y1",
    "Text before",
    "Text after",
    "Evidence",
    "Added px",
    "Removed px",
    "Mean separation px",
    "Notes",
    "Comments",
];

pub const HISTORY_COLUMNS: [&str; 7] = ["When (UTC)", "Reviewer", "Number", "Change ID", "From", "To", "Comment"];

fn method(m: DetectionMethod) -> &'static str {
    match m {
        DetectionMethod::Raster => "Rendered image",
        DetectionMethod::Vector => "Vector geometry",
        DetectionMethod::Text => "PDF text",
        DetectionMethod::Manual => "Manual",
    }
}

fn header(ws: &mut Worksheet, cols: &[&str], bold: &Format) -> Result<(), XlsxError> {
    for (i, h) in cols.iter().enumerate() {
        ws.write_string_with_format(0, i as u16, *h, bold)?;
    }
    ws.set_freeze_panes(1, 0)?;
    Ok(())
}

pub fn to_xlsx(result: &ComparisonResult, ctx: &ReportContext) -> Result<Vec<u8>, String> {
    build(result, ctx).map_err(|e| e.to_string())
}

fn build(result: &ComparisonResult, ctx: &ReportContext) -> Result<Vec<u8>, XlsxError> {
    let records = report_records(result, ctx);
    let history = review_history(result, ctx);
    let bold = Format::new().set_bold();
    let wrap = Format::new().set_text_wrap();
    let mut wb = Workbook::new();

    let ws = wb.add_worksheet().set_name("Summary")?;
    let project = if ctx.project_name.trim().is_empty() { "Untitled project" } else { ctx.project_name.trim() };
    let mut rows: Vec<(String, String)> = vec![
        ("Report".into(), "PlanDiff comparison report".into()),
        ("Project".into(), project.into()),
        ("Original".into(), format!("{} (page {})", result.original.file_name, result.original.page_index + 1)),
        ("Original SHA-256".into(), result.original.sha256.clone()),
        ("Revised".into(), format!("{} (page {})", result.revised.file_name, result.revised.page_index + 1)),
        ("Revised SHA-256".into(), result.revised.sha256.clone()),
        ("Generated".into(), format_utc(ctx.generated_at_ms)),
        ("Prepared by".into(), if ctx.author.trim().is_empty() { "not stated".into() } else { ctx.author.trim().into() }),
        ("Compared with engine".into(), result.engine_version.clone()),
        ("Report written by engine".into(), ENGINE_VERSION.into()),
        ("Alignment".into(), format!("{:?}", result.registration.quality)),
        ("Alignment method".into(), if result.settings.manual_transform.is_some() { "Set by the reviewer from picked points".into() } else { "Automatic".into() }),
        ("Ignore areas".into(), result.settings.ignore_regions.len().to_string()),
        ("PDF layers".into(), crate::layer_summary(result)),
        ("Authoritative".into(), if result.authoritative { "Yes".into() } else { "No: alignment is unreliable".into() }),
        ("Dismissed changes".into(), if ctx.include_dismissed { "Included".into() } else { "Left out".into() }),
    ];
    for s in STATUSES {
        rows.push((format!("Status: {}", status_label(s)), records.iter().filter(|(_, c)| c.review_status == s).count().to_string()));
    }
    rows.push(("Note".into(), "Automated comparison supports professional review; it does not replace engineering verification.".into()));
    for (i, (k, v)) in rows.iter().enumerate() {
        ws.write_string_with_format(i as u32, 0, k, &bold)?;
        ws.write_string(i as u32, 1, v)?;
    }
    let n = rows.len() as u32;
    ws.write_string_with_format(n, 0, "Changes listed", &bold)?;
    ws.write_number(n, 1, records.len() as f64)?;
    ws.write_string_with_format(n + 1, 0, "Changes in comparison", &bold)?;
    ws.write_number(n + 1, 1, result.changes.len() as f64)?;
    ws.set_column_width(0, 26)?;
    ws.set_column_width(1, 90)?;

    let ws = wb.add_worksheet().set_name("Changes")?;
    header(ws, &CHANGE_COLUMNS, &bold)?;
    for (r, (num, c)) in records.iter().enumerate() {
        let r = r as u32 + 1;
        let b = c.bounds_revised;
        let o = c.bounds_original;
        ws.write_number(r, 0, *num as f64)?;
        ws.write_string(r, 1, &c.id)?;
        ws.write_string(r, 2, c.category.label())?;
        ws.write_string(r, 3, status_label(c.review_status))?;
        ws.write_string(r, 4, if c.origin == RecordOrigin::Machine { "Machine detection" } else { "Reviewer" })?;
        ws.write_number(r, 5, c.confidence)?;
        for (i, v) in [b.x0, b.y0, b.x1, b.y1, o.x0, o.y0, o.x1, o.y1].iter().enumerate() {
            ws.write_number(r, 6 + i as u16, *v)?;
        }
        if let Some(t) = &c.text {
            if let Some(s) = &t.before {
                ws.write_string(r, 14, s)?;
            }
            if let Some(s) = &t.after {
                ws.write_string(r, 15, s)?;
            }
        }
        let evidence: Vec<&str> = if c.evidence_methods.is_empty() { vec![method(c.method)] } else { c.evidence_methods.iter().map(|m| method(*m)).collect() };
        ws.write_string(r, 16, evidence.join(", "))?;
        ws.write_number(r, 17, c.measurements.added_pixels as f64)?;
        ws.write_number(r, 18, c.measurements.removed_pixels as f64)?;
        ws.write_number(r, 19, c.measurements.mean_separation_px)?;
        ws.write_string_with_format(r, 20, c.uncertainty_notes.join(" | "), &wrap)?;
        let comments: Vec<String> = c.comments.iter().map(|m| format!("{}: {}", m.author, m.text)).collect();
        ws.write_string_with_format(r, 21, comments.join(" | "), &wrap)?;
    }
    for (i, w) in [8, 22, 22, 22, 18, 11].iter().enumerate() {
        ws.set_column_width(i as u16, *w)?;
    }
    ws.set_column_width(20, 60)?;
    ws.set_column_width(21, 60)?;
    if !records.is_empty() {
        ws.autofilter(0, 0, records.len() as u32, CHANGE_COLUMNS.len() as u16 - 1)?;
    }

    let ws = wb.add_worksheet().set_name("Review history")?;
    header(ws, &HISTORY_COLUMNS, &bold)?;
    for (r, h) in history.iter().enumerate() {
        let r = r as u32 + 1;
        ws.write_string(r, 0, format_utc(h.at_ms))?;
        ws.write_string(r, 1, &h.author)?;
        ws.write_number(r, 2, h.number as f64)?;
        ws.write_string(r, 3, &h.change_id)?;
        match &h.action {
            HistoryAction::Status { from, to } => {
                ws.write_string(r, 4, status_label(*from))?;
                ws.write_string(r, 5, status_label(*to))?;
            }
            HistoryAction::Comment(t) => {
                ws.write_string_with_format(r, 6, t, &wrap)?;
            }
        }
    }
    for (i, w) in [20, 20, 8, 22, 22, 22, 70].iter().enumerate() {
        ws.set_column_width(i as u16, *w)?;
    }
    wb.save_to_buffer()
}

fn cell_str(d: Option<&Data>) -> String {
    match d {
        Some(Data::String(s)) => s.clone(),
        Some(Data::Empty) | None => String::new(),
        Some(other) => other.to_string(),
    }
}

fn cell_num(d: Option<&Data>) -> Option<f64> {
    match d {
        Some(Data::Float(f)) => Some(*f),
        Some(Data::Int(i)) => Some(*i as f64),
        _ => None,
    }
}

/// Read an Excel report back and check it against the authoritative records:
/// one Changes row per listed record, in order, with identical id, number,
/// category, status, coordinates and exact text; one history row per review
/// event and comment; the summary count matches.
pub fn validate_xlsx(result: &ComparisonResult, ctx: &ReportContext, bytes: &[u8]) -> Result<(), String> {
    let mut wb: Xlsx<_> = open_workbook_from_rs(Cursor::new(bytes)).map_err(|e| format!("the Excel report cannot be read: {e}"))?;
    let records = report_records(result, ctx);
    let history = review_history(result, ctx);

    let summary = wb.worksheet_range("Summary").map_err(|e| e.to_string())?;
    let listed = summary
        .rows()
        .find(|r| cell_str(r.first()) == "Changes listed")
        .and_then(|r| cell_num(r.get(1)))
        .ok_or("the Excel summary has no change count")?;
    if listed as usize != records.len() {
        return Err(format!("the Excel summary says {listed} changes; the records have {}", records.len()));
    }

    let changes = wb.worksheet_range("Changes").map_err(|e| e.to_string())?;
    let mut rows = changes.rows();
    let head: Vec<String> = rows.next().map(|r| r.iter().map(|c| cell_str(Some(c))).collect()).unwrap_or_default();
    if head != CHANGE_COLUMNS {
        return Err("the Excel Changes sheet does not have the report columns".into());
    }
    let body: Vec<&[Data]> = rows.collect();
    if body.len() != records.len() {
        return Err(format!("the Excel Changes sheet has {} rows; the records have {}", body.len(), records.len()));
    }
    for (row, (num, c)) in body.iter().zip(&records) {
        let b = c.bounds_revised;
        let o = c.bounds_original;
        let text = |i: usize| cell_str(row.get(i));
        let same_num = |i: usize, v: f64| cell_num(row.get(i)).map(|x| x == v).unwrap_or(false);
        let ok = same_num(0, *num as f64)
            && text(1) == c.id
            && text(2) == c.category.label()
            && text(3) == status_label(c.review_status)
            && same_num(5, c.confidence)
            && [b.x0, b.y0, b.x1, b.y1, o.x0, o.y0, o.x1, o.y1].iter().enumerate().all(|(i, v)| same_num(6 + i, *v))
            && text(14) == c.text.as_ref().and_then(|t| t.before.clone()).unwrap_or_default()
            && text(15) == c.text.as_ref().and_then(|t| t.after.clone()).unwrap_or_default()
            && text(21) == c.comments.iter().map(|m| format!("{}: {}", m.author, m.text)).collect::<Vec<_>>().join(" | ");
        if !ok {
            return Err(format!("the Excel row for change {} does not match its record", c.id));
        }
    }

    let hist = wb.worksheet_range("Review history").map_err(|e| e.to_string())?;
    let body: Vec<&[Data]> = hist.rows().skip(1).collect();
    if body.len() != history.len() {
        return Err(format!("the Excel history has {} rows; the records have {} events and comments", body.len(), history.len()));
    }
    for (row, h) in body.iter().zip(&history) {
        let text = |i: usize| cell_str(row.get(i));
        let action_ok = match &h.action {
            HistoryAction::Status { from, to } => text(4) == status_label(*from) && text(5) == status_label(*to),
            HistoryAction::Comment(t) => text(6) == *t,
        };
        if text(1) != h.author || text(3) != h.change_id || !action_ok {
            return Err(format!("the Excel history row for change {} does not match", h.change_id));
        }
    }
    Ok(())
}
