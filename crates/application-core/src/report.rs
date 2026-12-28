//! Report export. Every format is generated from the same authoritative
//! `ComparisonResult.changes`, never from UI state.

use plandiff_contracts::{ComparisonResult, ReviewStatus};

pub fn to_json(result: &ComparisonResult) -> String {
    serde_json::to_string_pretty(result).expect("result is serializable")
}

fn esc(s: &str) -> String {
    // Neutralise spreadsheet formula injection and quote every field.
    let s = if s.starts_with(['=', '+', '-', '@']) { format!("'{s}") } else { s.to_string() };
    format!("\"{}\"", s.replace('"', "\"\""))
}

fn status(s: ReviewStatus) -> &'static str {
    match s {
        ReviewStatus::Pending => "Pending",
        ReviewStatus::Confirmed => "Confirmed",
        ReviewStatus::Dismissed => "Dismissed",
        ReviewStatus::RequiresClarification => "Requires clarification",
        ReviewStatus::Resolved => "Resolved",
    }
}

pub const CSV_HEADER: &str = "id,sheet,original_revision,revised_revision,category,origin,review_status,confidence,x0,y0,x1,y1,orig_x0,orig_y0,orig_x1,orig_y1,added_px,removed_px,mean_separation_px,displacement_x,displacement_y,related_ids,uncertainty,comments";

pub fn to_csv(result: &ComparisonResult) -> String {
    let mut out = String::from(CSV_HEADER);
    out.push('\n');
    for c in &result.changes {
        let (dx, dy) = c.measurements.displacement_px.map(|p| (format!("{:.1}", p.x), format!("{:.1}", p.y))).unwrap_or_default();
        let row = [
            esc(&c.id),
            esc(&c.sheet_id),
            esc(&c.original_revision),
            esc(&c.revised_revision),
            esc(c.category.label()),
            esc(if c.origin == plandiff_contracts::RecordOrigin::Machine { "Machine detection" } else { "Reviewer" }),
            esc(status(c.review_status)),
            format!("{:.3}", c.confidence),
            format!("{:.0}", c.bounds_revised.x0),
            format!("{:.0}", c.bounds_revised.y0),
            format!("{:.0}", c.bounds_revised.x1),
            format!("{:.0}", c.bounds_revised.y1),
            format!("{:.0}", c.bounds_original.x0),
            format!("{:.0}", c.bounds_original.y0),
            format!("{:.0}", c.bounds_original.x1),
            format!("{:.0}", c.bounds_original.y1),
            c.measurements.added_pixels.to_string(),
            c.measurements.removed_pixels.to_string(),
            format!("{:.2}", c.measurements.mean_separation_px),
            dx,
            dy,
            esc(&c.related_ids.join(" ")),
            esc(&c.uncertainty_notes.join(" | ")),
            esc(&c.comments.iter().map(|m| format!("{}: {}", m.author, m.text)).collect::<Vec<_>>().join(" | ")),
        ];
        out.push_str(&row.join(","));
        out.push('\n');
    }
    out
}

/// Check that an exported CSV lists exactly the authoritative change records.
pub fn validate_csv(result: &ComparisonResult, csv: &str) -> Result<(), String> {
    let mut lines = csv.lines();
    if lines.next() != Some(CSV_HEADER) {
        return Err("CSV header does not match the report schema".into());
    }
    let ids: Vec<String> = lines.map(|l| l.split(',').next().unwrap_or("").trim_matches('"').to_string()).collect();
    if ids.len() != result.changes.len() {
        return Err(format!("CSV has {} rows, result has {} changes", ids.len(), result.changes.len()));
    }
    for (row, c) in ids.iter().zip(&result.changes) {
        if row != &c.id {
            return Err(format!("CSV row {row} does not match change {}", c.id));
        }
    }
    Ok(())
}
